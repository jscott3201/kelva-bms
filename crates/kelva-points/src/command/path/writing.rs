//! From a request to what came of it: the checks, the commit, the device, the outcome.

use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::trust::Reading;
use kelva_base::clock::{Moment, MonotonicTime};
use kelva_base::id::{ClaimId, PointId};
use kelva_base::store::{ChangeError, StoreError};
use kelva_drivers::contract::{self, CallError, NotSent, WriteBlocked, WriteOrder, WritePlace};

use super::CommandPath;
use crate::collection::device_unit;
use crate::command::check::{check, refused};
use crate::command::claim::{
    Attempt, Claim, ClaimState, Hold, Made, Outcome, Refusal, Refused, Sent,
};
use crate::command::handle::Answer;
use crate::command::held::{Held, refuse, replaced};
use crate::command::ledger::{is_same_request, normal_end, normal_text, to_the_microsecond};
use crate::command::loopback;
use crate::command::request::WriteRequest;
use crate::command::settings::LedgerError;
use crate::command::verdict::{from_device, slot_of, to_device};
use crate::sample::Value;

/// Where a write goes, and what the device is given.
struct Target {
    place: WritePlace,
    slot: u8,
    value: contract::Value,
}

impl CommandPath {
    /// Carries out one request to its end.
    pub(super) async fn write(&mut self, request: WriteRequest) -> Answer {
        // The one answer for this write. The clock may be synchronised while it waits.
        let now = self.boot.clock.read(&self.clock);
        let (known, unreadable) = match self.ledger.by_key(&request.key).await {
            Ok(known) => (known, None),
            Err(LedgerError::Unreadable { sequence, .. }) => (None, Some(sequence)),
            // The same request may have been carried out already.
            Err(LedgerError::Store(error)) => {
                let text = format!("the ledger cannot be read: {error}");
                return Answer::unrecorded(
                    request.point,
                    request.level,
                    storage_failed(&error, text),
                );
            }
        };
        let is_another = match known {
            Some(claim) if is_same_request(&claim, &request) => return claim.into(),
            known => known.is_some(),
        };
        let Some(mut claim) = self.draft(&request, now) else {
            return no_id(&request);
        };
        let why = if let Some(row) = unreadable {
            let text = format!(
                "the key belongs to the claim in row {row} of the ledger, which cannot be read, so nobody \
                 knows whether it is for this request: a new key makes a new one"
            );
            Some(refused(Refusal::EarlierClaimUnreadable, text))
        } else if is_another {
            let text = "the key belongs to another request";
            Some(refused(Refusal::KeyOfAnotherRequest, text))
        } else {
            None
        };
        if let Some(why) = why {
            claim.key = None;
            return self.not_made(claim, None, why).await;
        }
        let allowed = self.spots.get(&request.point);
        let allowed = allowed.and_then(|spot| spot.allowed.as_ref());
        // It is judged by the very place that the order names. Nothing goes out without one.
        let place = self.device.place_of(request.point);
        let device = place.as_ref().ok().map(|place| place.device);
        let on_loopback = device.map_or(Ok(()), |device| {
            loopback::check(request.point, self.device.address_of(device).as_ref())
        });
        let checked = check(
            &request,
            &self.table,
            allowed,
            now.moment.civil(),
            on_loopback,
        );
        let made = match checked {
            Ok(length) => match self.unreadable(request.point) {
                None => {
                    let target = self.target(&request, place).await;
                    target.map(|target| (target, length))
                }
                Some(why) => Err(why),
            },
            Err(why) => Err(why),
        };
        match made {
            Ok((target, length)) => self.make(claim, target, length, now.moment).await,
            Err(why) => self.not_made(claim, None, why).await,
        }
    }

    /// Refuses `request` because the part of the node that asked for it has ended or was given up.
    ///
    /// Nothing is looked up for it, not even its key: whoever asks again finds what an earlier request with the key came
    /// to. The claim is recorded without the key, so the same request can be made through the next handle of the part.
    pub(super) async fn part_has_ended(&mut self, request: &WriteRequest) -> Answer {
        let Some(mut claim) = self.draft(request, self.boot.clock.read(&self.clock)) else {
            return no_id(request);
        };
        claim.key = None;
        let text = "the part of the node that asked for this had ended or was given up before the write began";
        let why = refused(Refusal::PartEnded, text);
        self.not_made(claim, None, why).await
    }

    /// What `request` becomes if nothing speaks against it. `None` when it cannot be given an id.
    fn draft(&self, request: &WriteRequest, now: Reading) -> Option<Claim> {
        let Reading {
            moment: now,
            is_trusted,
            ..
        } = now;
        let mut random = [0; 10];
        getrandom::fill(&mut random).ok()?;
        // A clock that was never set may be before the first time that an id can hold.
        let id = ClaimId::mint(now.civil(), random).or_else(|_| ClaimId::mint(UNIX_EPOCH, random));
        Some(Claim {
            id: id.ok()?,
            key: Some(request.key.clone()),
            writer: request.writer.clone(),
            point: request.point,
            level: request.level,
            value: match &request.value {
                Value::Text(text) => Value::Text(normal_text(text)),
                value => value.clone(),
            },
            unit: request.unit,
            reason: normal_text(&request.reason),
            asked_end: normal_end(request.end),
            made: Made {
                at: to_the_microsecond(now.civil()),
                on_boot_clock: now.monotonic(),
                boot: self.boot.id.clone(),
                clock_was_trusted: is_trusted,
            },
            hold: None,
            replaces: None,
            outcome: Outcome::Unknown,
            state: ClaimState::Pending,
            write: Attempt::none(Sent::No),
            ending: None,
            under_way: None,
            release: Attempt::none(Sent::No),
            release_tries: 0,
            over_at: None,
            is_recorded: true,
        })
    }

    /// Where the write goes, when nothing stands in its way but what the slot may hold. That is `place`, where
    /// the driver has the point. An earlier claim on the point is settled before: its slot is read if it is in
    /// doubt, and released if it is to end.
    async fn target(
        &mut self,
        request: &WriteRequest,
        place: Result<WritePlace, NotSent>,
    ) -> Result<Target, Refused> {
        let point = request.point;
        let slot = self.table.slot(request.level);
        let refusal = |why: NotSent| refusal(&why, slot);
        let place = place.map_err(refusal)?;
        let value = to_device(&request.value).ok_or_else(|| refusal(NotSent::ValueNotHeld))?;
        let value = self.device.as_sent(point, &value).map_err(refusal)?;
        let may_write = self.device.may_write(place.device);
        may_write.map_err(|blocked| refusal(NotSent::Blocked(blocked)))?;

        self.notice_losses(self.clock.now()).await;
        if self.is_unsettled(request) {
            self.decide_releases().await;
            self.visit(point).await;
            // The earlier claim may be over now, and then the slots are where the point is, which can be another place.
            // The path has to hear of that before the order goes out. Heard after it, it shuts the time in which a
            // read tells what the device has made of the value, and the value would stay there without a claim.
            self.notice_losses(self.clock.now()).await;
        }
        // To take its place here would leave its value there, with nobody to release it. It may be one that the
        // node cannot end: the device has another name in the settings now.
        if let Some(hold) = self.hold(point)
            && (hold.slot != slot || hold.place != place.to_string())
        {
            let text = format!(
                "this write goes to slot {slot} at {place}, and the claim on the point is in slot {} at {}: it \
                 has to be released there first",
                hold.slot, hold.place
            );
            return Err(refused(Refusal::PointMoved, text));
        }
        if self.is_unsettled(request) {
            return Err(self.why_unsettled(point));
        }
        Ok(Target { place, slot, value })
    }

    /// Why nothing is written to `point`, if the ledger has a claim that the node cannot read and that may be on
    /// it.
    fn unreadable(&self, point: PointId) -> Option<Refused> {
        let view = self.ledger.view();
        let mut claims = view.unreadable_claims().iter();
        let claim = claims.find(|claim| claim.point.is_none_or(|on| on == point))?;
        let row = claim.row;
        let text = if claim.point.is_some() {
            format!(
                "the claim in row {row} of the ledger cannot be read, so nobody knows what the node left on \
                 the point"
            )
        } else {
            format!(
                "the claim in row {row} of the ledger cannot be read, and not even on which point it is: \
                 nothing is written to any"
            )
        };
        Some(refused(Refusal::EarlierClaimUnreadable, text))
    }

    /// Whether the point has a claim whose slot is in doubt or not released yet, or one of which something may
    /// still land. It would come over what is written now.
    fn is_unsettled(&self, request: &WriteRequest) -> bool {
        let spot = self.spots.get(&request.point);
        let held = spot.and_then(|spot| spot.held.as_ref());
        held.is_some_and(|held| !held.is_in_force() || held.may_change_until().is_some())
    }

    fn why_unsettled(&self, point: PointId) -> Refused {
        let spot = self.spots.get(&point);
        let held = spot.and_then(|spot| spot.held.as_ref());
        let now = self.clock.now().monotonic();
        let seconds = held
            .and_then(Held::may_change_until)
            .and_then(|until| seconds_until(until, now));
        let text = match seconds {
            Some(seconds) => format!(
                "what was sent last for an earlier claim on the point may still be on its way to the device: \
                 try again in {seconds} s"
            ),
            None => "an earlier claim on the point has not ended, and it is not known yet what it left in its \
                     slot: the device has to answer first"
                .to_owned(),
        };
        Refused {
            try_again_in: seconds.map(Duration::from_secs),
            ..refused(Refusal::EarlierClaimOpen, text)
        }
    }

    /// Commits the claim, and only then gives the order to the driver.
    async fn make(
        &mut self,
        mut claim: Claim,
        target: Target,
        length: Duration,
        now: Moment,
    ) -> Answer {
        let point = claim.point;
        let ends = now.monotonic().saturating_add(length);
        let civil_end = claim.made.at.checked_add(length).map(to_the_microsecond);
        claim.hold = Some(Hold {
            slot: target.slot,
            place: target.place.to_string(),
            sent: from_device(&target.value),
            length,
            ends,
            boot: self.boot.id.clone(),
            ends_at: civil_end.filter(|_| claim.made.clock_was_trusted),
        });
        // From the commit on until the outcome is stored, the ledger does not know whether it was sent.
        claim.write.sent = Sent::Unknown;
        let held = self.spots.get(&point).and_then(|spot| spot.held.as_ref());
        let ours = held.map(Held::ours).unwrap_or_default();
        let earlier = held.map(|held| held.claim.clone());
        claim.replaces = earlier.as_ref().map(|earlier| earlier.id);
        let over = earlier.as_ref().map(|earlier| replaced(earlier, &claim));
        let rows = std::iter::once(claim.clone()).chain(over).collect();
        if let Err(error) = self.ledger.commit(rows).await {
            // The disk may have the claim after all. So the ledger is put right as soon as that is possible,
            // and the key is free for the same request.
            claim.key = None;
            claim.write.sent = Sent::No;
            let why = match error {
                ChangeError::NotStored(error) => {
                    let text = format!("the claim could not be stored: {error}");
                    storage_failed(&error, text)
                }
                ChangeError::NotKnown(error) => {
                    let text = format!(
                        "nobody knows whether the claim is stored, so nothing was sent: {error}. \
                         Ask again with the same key"
                    );
                    refused(Refusal::StorageNotKnown, text)
                }
            };
            return self.not_made(claim, earlier, why).await;
        }

        let order = WriteOrder {
            claim: claim.id,
            point,
            place: target.place.clone(),
            value: target.value,
            unit: claim.unit.map(|unit| device_unit(unit.unit)),
            level: Some(target.slot),
            ours,
            deadline: ends,
        };
        let id = claim.id;
        // A release of the earlier claim may wait too. If this write never lands, that one is not to come back.
        if let Some(spot) = self.spots.get_mut(&point) {
            spot.held = Some(Held::new(claim.clone(), earlier, self.boot.id.clone()));
        }
        self.decide_releases().await;
        let result = self.answer(self.device.apply(order)).await;

        let now = self.clock.now();
        let Some(held) = self.take_held(point) else {
            return claim.into();
        };
        let (step, was_read, levels) = match result {
            Ok(report) => {
                let step = held.written(&report, self.in_flight, now);
                // The driver has just read the slots, also when the read after the write got lost.
                (step, true, report.after.ok())
            }
            Err(why) => {
                let refused = refusal(&why, target.slot);
                let levels = why.levels().cloned();
                let step = held.not_written(&why, refused, now);
                (step, levels.is_some(), levels)
            }
        };
        let changed = step.1.iter().find(|changed| changed.id == id);
        let claim = changed.cloned().unwrap_or(claim);
        let read_at = was_read.then_some(target.place);
        self.take(point, step, read_at, levels.as_ref(), now).await;
        self.shown(claim).into()
    }

    /// Refuses a request that nothing was sent for, and records that. `earlier` is the claim on the point
    /// that the ledger may have as over by now.
    async fn not_made(
        &mut self,
        mut claim: Claim,
        earlier: Option<Claim>,
        mut why: Refused,
    ) -> Answer {
        // Nothing was tried to be stored then either.
        if !self.ledger.has_room() {
            return Answer::unrecorded(claim.point, claim.level, why);
        }
        // The wait counts from now, and the table may be put right later. So both are for this answer alone.
        let (wait, altered_table) = (why.try_again_in.take(), why.altered_table.take());
        refuse(&mut claim, why);
        let rows = earlier.into_iter().chain([claim.clone()]).collect();
        self.record(rows).await;
        let mut claim = self.shown(claim);
        if let Outcome::Refused(why) = &mut claim.outcome {
            why.try_again_in = wait;
            why.altered_table = altered_table;
        }
        claim.into()
    }
}

/// Refuses a request that cannot be recorded, because its claim would have no id.
fn no_id(request: &WriteRequest) -> Answer {
    let text = "the operating system gives no random numbers for an id";
    let why = refused(Refusal::StorageFailed, text);
    Answer::unrecorded(request.point, request.level, why)
}

/// Refuses a write for which the store did not do its part.
fn storage_failed(error: &StoreError, text: String) -> Refused {
    let why = match error {
        StoreError::NotOpen(why) => why,
        error => error,
    };
    let altered_table = match why {
        StoreError::OtherShape(table) => Some(*table),
        _ => None,
    };
    let is_busy = *error == StoreError::Busy;
    Refused {
        altered_table,
        try_again_in: is_busy.then_some(Duration::from_secs(1)),
        ..refused(Refusal::StorageFailed, text)
    }
}

/// How many seconds are left until `until`. A part of a second counts as one. `None` when the time has come.
fn seconds_until(until: MonotonicTime, now: MonotonicTime) -> Option<u64> {
    let left = until.checked_duration_since(now)?;
    let seconds = left.as_secs() + u64::from(left.subsec_nanos() > 0);
    (seconds > 0).then_some(seconds)
}

/// The rule that a write broke for which the driver sent nothing.
fn refusal(why: &NotSent, slot: u8) -> Refused {
    let rule = match why {
        NotSent::NotOffered
        | NotSent::NotCollected(_)
        | NotSent::NotCommandable
        | NotSent::SlotEmpty(_)
        | NotSent::Unread(CallError::Refused(_) | CallError::Unreadable) => Refusal::NotCommandable,
        NotSent::Moved => Refusal::PointMoved,
        NotSent::OtherDevice
        | NotSent::Blocked(WriteBlocked::Replaced)
        | NotSent::Unread(CallError::WrongDevice) => Refusal::AnotherDevice,
        NotSent::Blocked(_) | NotSent::Unread(_) | NotSent::LinkFailed(_) => {
            Refusal::DeviceUnreachable
        }
        NotSent::ValueNotHeld => Refusal::ValueNotHeld,
        NotSent::UnitDiffers => Refusal::DeviceUnitDiffers,
        NotSent::SlotTaken(_) => Refusal::HeldByAnotherSystem,
        NotSent::TooLate | NotSent::Outdated => Refusal::TooLate,
    };
    let text = match why {
        NotSent::SlotTaken(levels) => {
            let held = slot_of(levels, slot);
            format!("slot {slot} {held}, and the node has no claim there")
        }
        _ => why.to_string(),
    };
    refused(rule, text)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use kelva_base::clock::SimulatedClock;
    use kelva_base::id::DeviceId;
    use kelva_drivers::contract::{DownReason, Levels, Value as DeviceValue};

    use super::*;
    use crate::command::claim::Slot;

    #[test]
    fn a_time_that_is_left_is_at_least_a_second_and_one_that_has_come_is_none() {
        let now = SimulatedClock::starting_at(UNIX_EPOCH).clock().now();
        let now = now.monotonic().saturating_add(Duration::from_secs(9));
        let in_micros = |micros| now.saturating_add(Duration::from_micros(micros));
        for (micros, seconds) in [(1, 1), (1_000_000, 1), (1_000_001, 2), (6_000_000, 6)] {
            assert_eq!(seconds_until(in_micros(micros), now), Some(seconds));
        }
        assert_eq!(seconds_until(now, now), None);
        assert_eq!(seconds_until(now, in_micros(1)), None);
    }

    /// Nobody can act on a refusal that names the wrong cause.
    #[test]
    fn every_cause_for_which_a_driver_sends_nothing_has_the_rule_that_fits_it() {
        let levels = || Levels {
            in_use: vec![(8, Ok(DeviceValue::Number(55.0)))],
            present: Ok(DeviceValue::Number(55.0)),
            read: SimulatedClock::starting_at(UNIX_EPOCH).clock().now(),
        };
        let device = DeviceId::mint(UNIX_EPOCH, [1; 10]).unwrap();
        let blocked = |why| (NotSent::Blocked(why), Refusal::DeviceUnreachable);
        let cases = [
            (NotSent::NotOffered, Refusal::NotCommandable),
            (NotSent::NotCommandable, Refusal::NotCommandable),
            (NotSent::Moved, Refusal::PointMoved),
            (NotSent::OtherDevice, Refusal::AnotherDevice),
            (
                NotSent::Blocked(WriteBlocked::Replaced),
                Refusal::AnotherDevice,
            ),
            blocked(WriteBlocked::UnknownDevice(device)),
            blocked(WriteBlocked::NotRunning),
            blocked(WriteBlocked::DeviceLost(DownReason::NoAnswer { missed: 3 })),
            blocked(WriteBlocked::NotConfirmed),
            (NotSent::ValueNotHeld, Refusal::ValueNotHeld),
            (
                NotSent::Unread(CallError::WrongDevice),
                Refusal::AnotherDevice,
            ),
            (
                NotSent::Unread(CallError::NoAnswer),
                Refusal::DeviceUnreachable,
            ),
            (
                NotSent::Unread(CallError::TookTooLong),
                Refusal::DeviceUnreachable,
            ),
            (NotSent::UnitDiffers, Refusal::DeviceUnitDiffers),
            (NotSent::SlotTaken(levels()), Refusal::HeldByAnotherSystem),
            (NotSent::TooLate, Refusal::TooLate),
            (NotSent::Outdated, Refusal::TooLate),
            (NotSent::LinkFailed(levels()), Refusal::DeviceUnreachable),
        ];
        for (why, rule) in cases {
            let refused = refusal(&why, 8);
            assert_eq!(refused.rule, rule, "{why:?}");
            assert!(!refused.text.is_empty());
        }
        let held = Slot::Holds(Value::Number(55.0));
        let text = refusal(&NotSent::SlotTaken(levels()), 8).text;
        assert!(text.contains(&held.to_string()), "{text}");
    }
}
