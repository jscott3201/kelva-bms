//! What changes a claim, without a device and without a disk.
#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod any_order;
mod on_its_way;
mod undecided;

use std::slice::from_ref;
use std::time::{SystemTime, UNIX_EPOCH};

use kelva_base::clock::SimulatedClock;
use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::id::{ClaimId, PointId};
use kelva_drivers::contract::{CallError, ProtocolError, ReadProblem, WriteBlocked};

use super::*;
use crate::command::Boot;
use crate::command::claim::{Hold, Made, Refusal};
use crate::command::level::Level;
use crate::command::request::{AskedEnd, PersonName};

const MINUTE: Duration = Duration::from_secs(60);
const SLOT: u8 = 8;
/// How long a write without an answer may still land.
const IN_FLIGHT: Duration = Duration::from_secs(6);

fn start() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

/// The moment this long after the start, on both clocks.
fn after(time: Duration) -> Moment {
    let clock = SimulatedClock::starting_at(start());
    clock.advance(time);
    clock.clock().now()
}

fn boot(id: &str, clock_is_trusted: bool) -> Boot {
    Boot {
        id: BootId::new(id).unwrap(),
        clock: match clock_is_trusted {
            true => SimulatedTrust::trusted().trust(),
            false => SimulatedTrust::untrusted().trust(),
        },
    }
}

/// What a start in `boot` makes of `claim` and the one before it, when its clocks show `now`.
fn resumed(claim: Claim, earlier: Option<Claim>, boot: &Boot, now: Moment) -> Held {
    let clock = SimulatedClock::starting_at(start());
    clock.advance(now.monotonic().since_origin());
    clock.set_civil(now.civil());
    let wait = boot.clock.now().wait;
    let now = boot.clock.read(&clock.clock());
    Held::resumed(claim, earlier, &boot.id, IN_FLIGHT, now, wait)
}

/// The run of the boot clock that every claim here is made in.
fn first_run() -> BootId {
    BootId::new("first").unwrap()
}

/// A claim for 21 that was made ten minutes after the start of the clock and lasts 30 minutes.
fn claim(number: u8) -> Claim {
    let made = after(10 * MINUTE);
    let id = BootId::new("first").unwrap();
    Claim {
        id: ClaimId::mint(UNIX_EPOCH, [number; 10]).unwrap(),
        key: None,
        writer: person(),
        point: PointId::mint(UNIX_EPOCH, [1; 10]).unwrap(),
        level: Level::Operator,
        value: Value::Number(21.0),
        unit: None,
        reason: FieldText::new("it is cold"),
        asked_end: AskedEnd::Default,
        made: Made {
            at: made.civil(),
            on_boot_clock: made.monotonic(),
            boot: id.clone(),
            clock_was_trusted: true,
        },
        hold: Some(Hold {
            slot: SLOT,
            place: "bacnet:1001/2:1/85".to_owned(),
            sent: Value::Number(21.0),
            length: 30 * MINUTE,
            ends: made.monotonic().saturating_add(30 * MINUTE),
            boot: id,
            ends_at: Some(made.civil() + 30 * MINUTE),
        }),
        replaces: None,
        outcome: Outcome::Unknown,
        state: ClaimState::Pending,
        write: Attempt::none(Sent::Unknown),
        ending: None,
        under_way: None,
        release: Attempt::none(Sent::No),
        release_tries: 0,
        over_at: None,
        is_recorded: true,
    }
}

fn person() -> Writer {
    Writer::PersonAsNamed(PersonName::new("Ada").unwrap())
}

/// What is read when these slots hold these numbers, long after every write here. `None` is something that
/// cannot be read.
fn levels(slots: &[(u8, Option<f64>)]) -> Levels {
    levels_at(20 * MINUTE, slots)
}

/// The same, asked for this long after the start.
fn levels_at(asked: Duration, slots: &[(u8, Option<f64>)]) -> Levels {
    let value = |number: Option<f64>| {
        number
            .map(contract::Value::Number)
            .ok_or(ReadProblem::Undecodable)
    };
    Levels {
        in_use: slots
            .iter()
            .map(|(slot, held)| (*slot, value(*held)))
            .collect(),
        present: value(Some(13.0)),
        read: after(asked),
    }
}

fn report(answer: WriteAnswer, after: Result<Levels, CallError>) -> Report {
    Report {
        before: levels(&[]),
        taken: true,
        answer,
        after,
    }
}

/// A claim that was read in its slot with `held`.
fn in_force(number: u8, held: f64) -> Held {
    let seen = levels_at(10 * MINUTE, &[(SLOT, Some(held))]);
    let seen = report(WriteAnswer::Accepted, Ok(seen));
    let (held, changed) =
        Held::new(claim(number), None, first_run()).written(&seen, IN_FLIGHT, after(10 * MINUTE));
    let held = held.unwrap();
    assert_eq!(held.claim.state, ClaimState::Applied);
    assert_eq!(changed, from_ref(&held.claim));
    held
}

fn numbers(values: &[contract::Value]) -> Vec<f64> {
    let number = |value: &contract::Value| match value {
        contract::Value::Number(number) => *number,
        other => panic!("{other:?}"),
    };
    values.iter().map(number).collect()
}

#[test]
fn after_a_restart_the_boot_clock_decides_in_the_same_run_and_the_civil_clock_in_another() {
    let left = |boot: &Boot, now: Moment| {
        let held = resumed(claim(1), None, boot, now);
        assert!(!held.is_in_force());
        match &held.claim.ending {
            Some(ending) => Err(ending.cause),
            None => {
                assert_eq!(held.claim.state, ClaimState::Unconfirmed);
                // Its end belongs to the run that the node is in now.
                let other = BootId::new("other").unwrap();
                assert_eq!(held.claim.time_left(&other, now.monotonic()), None);
                Ok(held.claim.time_left(&boot.id, now.monotonic()).unwrap())
            }
        }
    };
    // The moment at which the clock of another run shows `boot_time`, and the civil clock `civil`.
    let other = |boot_time: Duration, civil: Duration| {
        let clock = SimulatedClock::starting_at(start());
        clock.advance(boot_time);
        clock.set_civil(start() + civil);
        clock.clock().now()
    };
    let same = boot("first", false);
    assert_eq!(left(&same, after(15 * MINUTE)), Ok(25 * MINUTE));
    // A step of the civil clock means nothing in the same run.
    let stepped = other(15 * MINUTE, 1_000_000 * MINUTE);
    assert_eq!(left(&boot("first", true), stepped), Ok(25 * MINUTE));
    assert_eq!(left(&same, after(45 * MINUTE)), Ok(Duration::ZERO));
    assert_eq!(left(&same, after(10 * MINUTE)), Ok(30 * MINUTE));
    // The clock is behind the time when the claim was made, so it is another one after all.
    assert_eq!(left(&same, after(5 * MINUTE)), Err(EndCause::Restarted));

    let trusted = boot("second", true);
    assert_eq!(left(&trusted, other(MINUTE, 30 * MINUTE)), Ok(10 * MINUTE));
    assert_eq!(
        left(&trusted, other(MINUTE, 41 * MINUTE)),
        Ok(Duration::ZERO)
    );
    assert_eq!(left(&trusted, other(MINUTE, 10 * MINUTE)), Ok(30 * MINUTE));
    // A clock that is behind the time when the claim was made tells nothing.
    for civil in [Duration::ZERO, 10 * MINUTE - Duration::from_micros(1)] {
        assert_eq!(
            left(&trusted, other(MINUTE, civil)),
            Err(EndCause::Restarted)
        );
    }
    let untrusted = boot("second", false);
    assert_eq!(
        left(&untrusted, other(MINUTE, 30 * MINUTE)),
        Err(EndCause::Restarted)
    );
    // It was made while the clock was not trusted.
    let mut unknown = claim(1);
    unknown.hold.as_mut().unwrap().ends_at = None;
    let now = other(MINUTE, 30 * MINUTE);
    let held = resumed(unknown, None, &trusted, now);
    assert_eq!(held.claim.ending.unwrap().cause, EndCause::Restarted);
}

/// Whatever the row says: somebody may have changed it, and a clock may have been wrong.
#[test]
fn after_a_restart_no_claim_has_more_time_left_than_it_was_given() {
    let mut longer = claim(1);
    let hold = longer.hold.as_mut().unwrap();
    hold.ends = hold.ends.saturating_add(1000 * MINUTE);
    hold.ends_at = hold.ends_at.map(|ends_at| ends_at + 1000 * MINUTE);
    let now = after(15 * MINUTE);
    for boot in [boot("first", false), boot("second", true)] {
        let held = resumed(longer.clone(), None, &boot, now);
        let left = held.claim.time_left(&boot.id, now.monotonic());
        assert_eq!(left, Some(30 * MINUTE), "{boot:?}");
    }
}

#[test]
fn an_end_that_was_decided_stands_after_any_restart() {
    let mut ending = in_force(1, 21.0);
    assert!(ending.end(EndCause::Released, Some(person()), None, after(12 * MINUTE)));
    let claim = ending.claim;
    let second = boot("second", true);
    let held = resumed(claim.clone(), None, &second, after(MINUTE));
    // Only the time it has been under way goes on, in the run of this start: from nothing, as it had been
    // under way for nothing when it was last counted.
    let under_way = UnderWay {
        spent: Duration::ZERO,
        seen: after(MINUTE).monotonic(),
        boot: second.id.clone(),
    };
    let claim = Claim {
        under_way: Some(under_way),
        ..claim
    };
    assert_eq!(held.claim, claim);
    // Nothing ends it for another reason either.
    let mut held = held;
    assert!(!held.end(EndCause::Expired, None, None, after(20 * MINUTE)));
    assert_eq!(held.claim, claim);
}

#[test]
fn a_claim_ends_at_its_time_on_the_boot_clock_and_not_a_moment_before() {
    let mut held = in_force(1, 21.0);
    let end = 40 * MINUTE;
    assert!(!held.expire(after(end.checked_sub(Duration::from_nanos(1)).unwrap())));
    // Whatever the civil clock says.
    let clock = SimulatedClock::starting_at(start());
    clock.advance(20 * MINUTE);
    clock.set_civil(start() + Duration::from_secs(3 * 365 * 24 * 60 * 60));
    assert!(!held.expire(clock.clock().now()));
    assert!(held.expire(after(end)));
    assert_eq!(held.claim.ending.as_ref().unwrap().cause, EndCause::Expired);
    assert!(!held.expire(after(end + MINUTE)));
}

#[test]
fn a_confirmed_loss_of_time_is_taken_off_what_is_left_and_off_no_more() {
    let now = after(10 * MINUTE).monotonic();
    let left = |claim: &Claim| claim.time_left(&BootId::new("first").unwrap(), now);
    let mut held = in_force(1, 21.0);
    held.earlier = Some(in_force(2, 18.0).claim);
    assert_eq!(left(&held.claim), Some(30 * MINUTE));
    let changed = held.shorten(10 * MINUTE, now);
    assert_eq!(left(&held.claim), Some(20 * MINUTE));
    let earlier = held.earlier.as_ref().unwrap();
    assert_eq!(left(earlier), Some(20 * MINUTE));
    // The ledger has the earlier one as over, with the time that it would have left.
    assert_eq!(changed.len(), 2);
    assert_eq!(changed[1].state, ClaimState::Over(EndCause::Replaced));
    assert_eq!(changed[1].hold, earlier.hold);

    held.shorten(Duration::MAX, now);
    assert_eq!(left(&held.claim), Some(Duration::ZERO));
    assert!(held.expire(after(10 * MINUTE)));
}

#[test]
fn an_end_that_cannot_be_brought_about_is_marked_after_a_day_and_once() {
    let day = 24 * 60 * MINUTE;
    let mut held = in_force(1, 21.0);
    assert!(!held.abandon(day, after(100 * day).monotonic()));
    held.end(EndCause::Released, None, None, after(20 * MINUTE));
    assert!(!held.abandon(day, after(day).monotonic()));
    assert!(held.abandon(day, after(day + 20 * MINUTE).monotonic()));
    let marked = ClaimState::Ending { is_abandoned: true };
    assert_eq!(held.claim.state, marked);
    assert!(!held.abandon(day, after(3 * day).monotonic()));
    assert!(held.claim.is_open());
}

/// The end is decided 20 minutes after the start of the clock, and counted at 30 minutes: that is what the
/// ledger has.
#[test]
fn an_end_counts_on_after_a_start_with_the_time_off_in_the_same_run_and_without_it_in_another() {
    let day = 24 * 60 * MINUTE;
    let nanosecond = Duration::from_nanos(1);
    let mut ending = in_force(1, 21.0);
    ending.end(EndCause::Released, None, None, after(20 * MINUTE));
    assert!(ending.count(after(30 * MINUTE).monotonic()));
    let stored = ending.claim;
    let marked = |mut held: Held, at: Duration| {
        let early = at.checked_sub(nanosecond).unwrap();
        assert!(!held.abandon(day, after(early).monotonic()), "{at:?}");
        assert!(held.abandon(day, after(at).monotonic()), "{at:?}");
    };

    // The same run: the node was off from 30 to 50 minutes, and that counts.
    let first = boot("first", false);
    let same = resumed(stored.clone(), None, &first, after(50 * MINUTE));
    marked(same, day + 20 * MINUTE);

    // Another run, whatever its clock reads, or a reading of the same run from before the count: 10 minutes
    // were spent, and nothing after the count is known.
    let second = boot("second", true);
    for (boot, start) in [
        (&second, MINUTE),
        (&second, 1000 * MINUTE),
        (&first, 25 * MINUTE),
    ] {
        let held = resumed(stored.clone(), None, boot, after(start));
        let spent = held.claim.under_way.as_ref().unwrap().spent;
        assert_eq!(spent, 10 * MINUTE, "{boot:?} {start:?}");
        marked(held, start + day - 10 * MINUTE);
    }

    // A claim without an end has nothing to count.
    assert!(!in_force(2, 21.0).count(after(30 * MINUTE).monotonic()));
}

#[test]
fn an_end_that_nothing_counted_for_a_while_is_counted_for_itself() {
    let every = 10 * MINUTE;
    let at = |time: Duration| after(time).monotonic();
    let mut held = in_force(1, 21.0);
    assert!(!held.count_after(every, at(100 * MINUTE)));
    held.end(EndCause::Released, None, None, after(20 * MINUTE));
    let early = 30 * MINUTE - Duration::from_nanos(1);
    assert!(!held.count_after(every, at(early)));
    assert!(held.count_after(every, at(30 * MINUTE)));
    assert!(!held.count_after(every, at(35 * MINUTE)));
    // A try counts it as well, and the next count for itself comes that long after the try.
    assert!(held.count(at(38 * MINUTE)));
    assert!(!held.count_after(every, at(47 * MINUTE)));
    assert!(held.count_after(every, at(48 * MINUTE)));
    let under_way = held.claim.under_way.clone().unwrap();
    assert_eq!(
        (under_way.spent, under_way.seen),
        (28 * MINUTE, at(48 * MINUTE))
    );

    // A count of another run is counted again at once, whatever its reading, and nothing is added to it.
    let zeroth = BootId::new("zeroth").unwrap();
    for seen in [at(10 * MINUTE), at(1000 * MINUTE)] {
        let other = UnderWay {
            spent: 5 * MINUTE,
            seen,
            boot: zeroth.clone(),
        };
        held.claim.under_way = Some(other);
        assert!(held.count_after(every, at(50 * MINUTE)));
        let counted = held.claim.under_way.clone().unwrap();
        assert_eq!(
            (counted.spent, counted.seen),
            (5 * MINUTE, at(50 * MINUTE)),
            "{seen:?}"
        );
        assert_eq!(counted.boot, under_way.boot);
    }

    // Once the end is marked, nothing counts it for itself any more, from this run or another. A try still does.
    assert!(held.abandon(MINUTE, at(51 * MINUTE)));
    for boot in [under_way.boot.clone(), zeroth] {
        let marked = held.claim.under_way.clone().unwrap();
        held.claim.under_way = Some(UnderWay {
            boot,
            ..marked.clone()
        });
        assert!(!held.count_after(every, at(1000 * MINUTE)));
        held.claim.under_way = Some(marked);
    }
    assert!(held.count(at(1000 * MINUTE)));
    assert_eq!(held.claim.state, ClaimState::Ending { is_abandoned: true });
}

#[test]
fn a_request_that_the_link_did_not_say_it_took_is_not_called_sent() {
    let now = after(11 * MINUTE);
    let not_taken = Report {
        taken: false,
        ..report(WriteAnswer::Nothing, Err(CallError::NoAnswer))
    };
    let (held, _) = Held::new(claim(1), None, first_run()).written(&not_taken, IN_FLIGHT, now);
    assert_eq!(held.unwrap().claim.write.sent, Sent::Unknown);
    let mut held = in_force(1, 21.0);
    held.end(EndCause::Released, None, None, now);
    let (held, _) = held.released(Ok(not_taken), Sent::No, IN_FLIGHT, now);
    assert_eq!(held.unwrap().claim.release.sent, Sent::Unknown);
}

#[test]
fn a_claim_follows_what_is_in_control_and_its_outcome_stays_what_it_was() {
    let now = after(12 * MINUTE);
    let held = in_force(1, 21.0);
    let shadowed = levels(&[(7, None), (SLOT, Some(21.0))]);
    let (held, changed) = held.looked(&shadowed, now);
    assert_eq!(changed[0].state, ClaimState::Shadowed { by: 7 });
    assert_eq!(changed[0].outcome, Outcome::Applied);
    // The same again changes nothing.
    let (held, changed) = held.unwrap().looked(&shadowed, now);
    assert_eq!(changed, []);
    // A weaker slot in use does not matter.
    let alone = levels(&[(SLOT, Some(21.0)), (16, Some(1.0))]);
    let (held, _) = held.unwrap().looked(&alone, now);
    assert_eq!(held.unwrap().claim.state, ClaimState::Applied);
}

#[test]
fn a_number_that_the_device_rounded_is_the_nodes_own_and_so_is_the_one_that_was_sent() {
    let held = in_force(1, 20.5);
    assert_eq!(numbers(&held.ours()), [20.5, 21.0]);
    let now = after(12 * MINUTE);
    for own in [20.5, 21.0] {
        let (same, changed) = held.clone().looked(&levels(&[(SLOT, Some(own))]), now);
        assert!(same.unwrap().is_in_force());
        // What the device reported stays what it was.
        assert_eq!(changed, []);
    }
    let (gone, changed) = held.looked(&levels(&[(SLOT, Some(20.0))]), now);
    assert!(gone.is_none());
    let replaced = ClaimState::Over(EndCause::ReplacedByAnotherWriter);
    assert_eq!(changed[0].state, replaced);
}

#[test]
fn when_a_later_write_does_not_land_the_earlier_claim_is_in_force_again() {
    let now = after(12 * MINUTE);
    let later = || {
        let earlier = in_force(1, 18.0).claim;
        let mut later = claim(2);
        later.replaces = Some(earlier.id);
        Held::new(later, Some(earlier), first_run())
    };
    assert_eq!(numbers(&later().ours()), [21.0, 18.0]);
    let before = levels(&[(SLOT, Some(18.0))]);

    // The device refused.
    let refused = WriteAnswer::Refused(ProtocolError::Bacnet(
        bacnet_types::error::RemoteError::Abort {
            reason: bacnet_types::enums::AbortReason::OTHER,
        }
        .into(),
    ));
    let seen = report(refused, Ok(before.clone()));
    let (held, changed) = later().written(&seen, IN_FLIGHT, now);
    let held = held.unwrap();
    assert_eq!(held.claim.id, claim(1).id);
    assert!(held.is_in_force());
    assert_eq!(changed[0].state, ClaimState::Over(EndCause::WriteFailed));
    assert_eq!(changed[0].replaces, None);
    assert_eq!(changed[1], held.claim);

    // Nobody knows, and the slot is as before when it is read.
    let silent = report(WriteAnswer::Nothing, Err(CallError::NoAnswer));
    let (held, _) = later().written(&silent, IN_FLIGHT, now);
    let (held, changed) = held.unwrap().looked(&before, now);
    assert_eq!(held.unwrap().claim.id, claim(1).id);
    let never = ClaimState::Over(EndCause::WriteNotConfirmed);
    assert_eq!(changed[0].state, never);

    // Nothing was sent.
    let blocked = NotSent::Blocked(WriteBlocked::Replaced);
    let why = Refused {
        rule: Refusal::AnotherDevice,
        text: String::new(),
        try_again_in: None,
        altered_table: None,
    };
    let (held, changed) = later().not_written(&blocked, why.clone(), now);
    assert_eq!(held.unwrap().claim, in_force(1, 18.0).claim);
    let states: Vec<_> = changed.iter().map(|claim| claim.state).collect();
    assert_eq!(states, [ClaimState::Applied, ClaimState::Refused]);
    assert_eq!(changed[1].write.sent, Sent::No);

    // Nothing was sent because somebody else has the slot now. That ends the earlier one too.
    let taken = NotSent::SlotTaken(levels(&[(SLOT, Some(55.0))]));
    let (held, changed) = later().not_written(&taken, why, now);
    assert!(held.is_none());
    let replaced = ClaimState::Over(EndCause::ReplacedByAnotherWriter);
    assert_eq!(changed[0].state, replaced);
    assert_eq!(changed[1].state, ClaimState::Refused);
    let held = Slot::Holds(Value::Number(55.0));
    assert_eq!(changed[1].write.before, Some(held));

    // Once it was seen in the slot itself, there is no way back.
    let landed = report(WriteAnswer::Accepted, Ok(levels(&[(SLOT, Some(21.0))])));
    let (held, _) = later().written(&landed, IN_FLIGHT, now);
    let held = held.unwrap();
    assert_eq!(numbers(&held.ours()), [21.0]);
    let (gone, changed) = held.looked(&before, now);
    assert!(gone.is_none());
    assert_eq!(changed[0].state, replaced);
}

#[test]
fn a_release_is_over_only_once_the_slot_was_read_without_the_nodes_value() {
    let now = after(20 * MINUTE);
    let ending = || {
        let mut held = in_force(1, 21.0);
        held.end(EndCause::Released, Some(person()), None, now);
        held
    };
    let ours = || levels(&[(SLOT, Some(21.0))]);
    let release = |after| {
        let report = Report {
            before: ours(),
            taken: true,
            answer: WriteAnswer::Accepted,
            after,
        };
        ending().released(Ok(report), Sent::No, IN_FLIGHT, now)
    };
    let over = |claims: &[Claim]| match claims {
        [claim] => claim.state,
        other => panic!("{other:?}"),
    };
    let (held, changed) = release(Ok(levels(&[(16, Some(14.0))])));
    assert!(held.is_none());
    assert_eq!(over(&changed), ClaimState::Over(EndCause::Released));
    let seen = &changed[0].release;
    assert_eq!(seen.sent, Sent::Yes);
    assert_eq!(seen.before, Some(Slot::Holds(Value::Number(21.0))));
    assert_eq!(seen.after, Some(Slot::Empty));
    assert_eq!(seen.in_control, Some(16));

    let still = ClaimState::Ending {
        is_abandoned: false,
    };
    for after in [
        Ok(ours()),
        Err(CallError::NoAnswer),
        Err(CallError::WrongDevice),
    ] {
        let (held, changed) = release(after);
        assert_eq!(held.unwrap().claim.state, still);
        assert_eq!(over(&changed), still);
        assert_eq!(changed[0].release.sent, Sent::Yes);
    }
    let (held, changed) = release(Ok(levels(&[(SLOT, Some(55.0))])));
    assert!(held.is_none());
    let replaced = ClaimState::Over(EndCause::ReplacedByAnotherWriter);
    assert_eq!(over(&changed), replaced);

    // Nothing was sent.
    let not_sent = |why, was| ending().released(Err(why), was, IN_FLIGHT, now);
    for why in [
        NotSent::Blocked(WriteBlocked::NotRunning),
        NotSent::TooLate,
        NotSent::Outdated,
        NotSent::LinkFailed(ours()),
    ] {
        let (held, changed) = not_sent(why, Sent::No);
        assert_eq!(held.unwrap().claim.state, still);
        assert_eq!(changed[0].release.sent, Sent::No);
    }
    let taken = levels(&[(SLOT, Some(55.0))]);
    let (held, changed) = not_sent(NotSent::SlotTaken(taken), Sent::No);
    assert!(held.is_none());
    assert_eq!(over(&changed), replaced);
    assert_eq!(changed[0].release.sent, Sent::No);
    let held = Slot::Holds(Value::Number(55.0));
    assert_eq!(changed[0].release.before, Some(held));
    // An earlier try was sent and not answered, and this one finds the slot empty.
    let (held, changed) = not_sent(NotSent::SlotEmpty(levels(&[])), Sent::Yes);
    assert!(held.is_none());
    assert_eq!(over(&changed), ClaimState::Over(EndCause::Released));
    assert_eq!(changed[0].release.sent, Sent::Yes);
    assert_eq!(changed[0].release.after, Some(Slot::Empty));
}
