//! What changes a claim, without a device and without a disk.
#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::slice::from_ref;
use std::time::{SystemTime, UNIX_EPOCH};

use kelva_base::clock::SimulatedClock;
use kelva_base::id::{ClaimId, PointId};
use kelva_drivers::contract::{CallError, ProtocolError, ReadProblem, WriteBlocked};
use proptest::prelude::*;

use super::*;
use crate::command::claim::{BootId, Hold, Made, Refusal};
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
        clock_is_trusted,
    }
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
    let seen = report(WriteAnswer::Accepted, Ok(levels(&[(SLOT, Some(held))])));
    let (held, changed) =
        Held::new(claim(number), None).written(&seen, IN_FLIGHT, after(10 * MINUTE));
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
        let held = Held::resumed(claim(1), None, boot, IN_FLIGHT, now);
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
    // The clock is behind the time when the claim was made, so it is another one after all.
    assert_eq!(left(&same, after(5 * MINUTE)), Err(EndCause::Restarted));

    let trusted = boot("second", true);
    assert_eq!(left(&trusted, other(MINUTE, 30 * MINUTE)), Ok(10 * MINUTE));
    assert_eq!(
        left(&trusted, other(MINUTE, 41 * MINUTE)),
        Ok(Duration::ZERO)
    );
    // Never more than it was given.
    assert_eq!(
        left(&trusted, other(MINUTE, Duration::ZERO)),
        Ok(30 * MINUTE)
    );
    let untrusted = boot("second", false);
    assert_eq!(
        left(&untrusted, other(MINUTE, 30 * MINUTE)),
        Err(EndCause::Restarted)
    );
    // It was made while the clock was not trusted.
    let mut unknown = claim(1);
    unknown.hold.as_mut().unwrap().ends_at = None;
    let now = other(MINUTE, 30 * MINUTE);
    let held = Held::resumed(unknown, None, &trusted, IN_FLIGHT, now);
    assert_eq!(held.claim.ending.unwrap().cause, EndCause::Restarted);
}

#[test]
fn an_end_that_was_decided_stands_after_any_restart() {
    let mut ending = in_force(1, 21.0);
    assert!(ending.end(EndCause::Released, Some(person()), None, after(12 * MINUTE)));
    let claim = ending.claim;
    let second = boot("second", true);
    let held = Held::resumed(claim.clone(), None, &second, IN_FLIGHT, after(MINUTE));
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

#[test]
fn a_write_without_a_read_after_it_is_in_doubt_until_its_slot_is_read() {
    let now = after(11 * MINUTE);
    let silent = report(WriteAnswer::Nothing, Err(CallError::NoAnswer));
    let (held, changed) = Held::new(claim(1), None).written(&silent, IN_FLIGHT, now);
    let held = held.unwrap();
    assert_eq!(held.claim.state, ClaimState::Unconfirmed);
    assert_eq!(held.claim.outcome, Outcome::Unknown);
    assert_eq!(held.claim.write.sent, Sent::Yes);
    assert_eq!(changed, from_ref(&held.claim));

    let (seen, _) = held
        .clone()
        .looked(&levels(&[(3, Some(1.0)), (SLOT, Some(21.0))]), now);
    let seen = seen.unwrap().claim;
    assert_eq!(seen.outcome, Outcome::Shadowed { by: 3 });
    assert_eq!(seen.state, ClaimState::Shadowed { by: 3 });
    assert_eq!(seen.write.after, Some(Slot::Holds(Value::Number(21.0))));
    assert_eq!(seen.write.in_control, Some(3));

    let (gone, changed) = held.looked(&levels(&[]), now);
    assert!(gone.is_none());
    let Outcome::Failed(failed) = &changed[0].outcome else {
        panic!("{changed:?}");
    };
    assert_eq!(failed.cause, EndCause::WriteNotConfirmed);
    assert_eq!(
        failed.text,
        "the device did not answer, and slot 8 is empty"
    );
    let over = ClaimState::Over(EndCause::WriteNotConfirmed);
    assert_eq!(changed[0].state, over);
    assert_eq!(changed[0].over_at, Some(now.civil()));
}

#[test]
fn a_write_without_an_answer_has_failed_only_once_it_cannot_land_any_more() {
    let sent_at = 11 * MINUTE;
    let until = sent_at + IN_FLIGHT;
    let just_before = until.checked_sub(Duration::from_nanos(1)).unwrap();
    let as_before = levels_at(sent_at, &[]);
    let silent = report(WriteAnswer::Nothing, Ok(as_before));
    let (held, changed) = Held::new(claim(1), None).written(&silent, IN_FLIGHT, after(sent_at));
    let held = held.unwrap();
    assert_eq!(held.claim.state, ClaimState::Unconfirmed);
    assert_eq!(held.claim.outcome, Outcome::Unknown);
    assert_eq!(changed, from_ref(&held.claim));
    assert_eq!(held.may_land_until(), Some(after(until).monotonic()));

    // It was asked for too early, however late the answer came, and whatever is in the slot.
    for slots in [vec![], vec![(SLOT, Some(55.0))], vec![(SLOT, None)]] {
        let early = levels_at(just_before, &slots);
        let (still, changed) = held.clone().looked(&early, after(20 * MINUTE));
        let still = still.unwrap();
        assert_eq!((&still.claim, changed), (&held.claim, vec![]));
        assert_eq!(still.may_land_until(), held.may_land_until());
    }
    // The value itself counts at any time.
    let landed = levels_at(sent_at, &[(SLOT, Some(21.0))]);
    let (seen, _) = held.clone().looked(&landed, after(sent_at));
    let seen = seen.unwrap();
    assert!(seen.is_in_force());
    assert_eq!(seen.claim.outcome, Outcome::Applied);
    assert_eq!(seen.may_land_until(), None);
    // From then on an empty slot means that it is gone.
    let (gone, changed) = seen.looked(&levels_at(sent_at, &[]), after(sent_at));
    assert!(gone.is_none());
    assert_eq!(changed[0].state, ClaimState::Over(EndCause::Lost));

    let (gone, changed) = held.looked(&levels_at(until, &[]), after(until));
    assert!(gone.is_none());
    let never = ClaimState::Over(EndCause::WriteNotConfirmed);
    assert_eq!(changed[0].state, never);
}

#[test]
fn a_claim_that_is_to_end_stays_open_until_its_write_cannot_land_any_more() {
    let sent_at = 11 * MINUTE;
    let until = sent_at + IN_FLIGHT;
    let silent = report(WriteAnswer::Nothing, Err(CallError::NoAnswer));
    let earlier = in_force(2, 18.0).claim;
    let write = Held::new(claim(1), Some(earlier)).written(&silent, IN_FLIGHT, after(sent_at));
    let mut held = write.0.unwrap();
    held.end(EndCause::Released, None, None, after(sent_at));
    let ending = held.claim.state;

    // The slot still holds the value of the earlier claim. That is released.
    let emptied = Report {
        before: levels_at(sent_at, &[(SLOT, Some(18.0))]),
        taken: true,
        answer: WriteAnswer::Accepted,
        after: Ok(levels_at(sent_at, &[])),
    };
    let (held, _) = held.released(Ok(emptied), Sent::No, after(sent_at));
    let held = held.unwrap();
    assert_eq!(held.claim.state, ending);
    assert_eq!(held.claim.outcome, Outcome::Unknown);

    // Now the write lands, and it is the node's to release.
    let landed = Report {
        before: levels_at(sent_at + MINUTE / 60, &[(SLOT, Some(21.0))]),
        taken: true,
        answer: WriteAnswer::Accepted,
        after: Ok(levels_at(sent_at + MINUTE / 60, &[])),
    };
    assert!(numbers(&held.ours()).contains(&21.0));
    let empty = NotSent::SlotEmpty(levels_at(sent_at + MINUTE / 60, &[]));
    let (kept, _) = held.clone().released(Err(empty), Sent::Yes, after(until));
    assert_eq!(kept.unwrap().claim.state, ending);
    let (gone, changed) = held.clone().released(Ok(landed), Sent::Yes, after(until));
    assert!(gone.is_none());
    assert_eq!(changed[0].state, ClaimState::Over(EndCause::Released));
    assert_eq!(changed[0].outcome, Outcome::Applied);

    // Or it never does. The time for it can be over between the two looks of one release.
    let empty = NotSent::SlotEmpty(levels_at(until, &[]));
    let emptied = Report {
        before: levels_at(sent_at, &[(SLOT, Some(18.0))]),
        taken: true,
        answer: WriteAnswer::Accepted,
        after: Ok(levels_at(until, &[])),
    };
    for result in [Err(empty), Ok(emptied)] {
        let (gone, changed) = held.clone().released(result, Sent::Yes, after(until));
        assert!(gone.is_none());
        assert_eq!(changed[0].state, ClaimState::Over(EndCause::Released));
        let Outcome::Failed(failed) = &changed[0].outcome else {
            panic!("{changed:?}");
        };
        assert_eq!(failed.cause, EndCause::WriteNotConfirmed);
    }
}

#[test]
fn a_node_that_starts_after_it_may_have_sent_a_write_gives_that_the_time_to_land() {
    let start = after(11 * MINUTE);
    let until = 11 * MINUTE + IN_FLIGHT;
    let resumed = |answer| {
        let mut claim = claim(1);
        claim.write.answer = answer;
        Held::resumed(claim, None, &boot("first", true), IN_FLIGHT, start)
    };
    for answer in [None, Some(Answered::Nothing)] {
        let held = resumed(answer);
        let early = levels_at(11 * MINUTE, &[]);
        let (held, changed) = held.looked(&early, start);
        let held = held.unwrap();
        assert_eq!(held.claim.state, ClaimState::Unconfirmed);
        assert_eq!(changed, []);
        let (gone, _) = held.looked(&levels_at(until, &[]), after(until));
        assert!(gone.is_none());
    }
    // The device had taken it, so it is there or somebody took it away.
    let held = resumed(Some(Answered::Accepted));
    assert_eq!(held.may_land_until(), None);
    // What was seen in its slot once needs no time either.
    let seen = in_force(1, 21.0).claim;
    let held = Held::resumed(seen, None, &boot("first", true), IN_FLIGHT, start);
    assert_eq!(held.may_land_until(), None);
}

#[test]
fn a_request_that_the_link_did_not_say_it_took_is_not_called_sent() {
    let now = after(11 * MINUTE);
    let not_taken = Report {
        taken: false,
        ..report(WriteAnswer::Nothing, Err(CallError::NoAnswer))
    };
    let (held, _) = Held::new(claim(1), None).written(&not_taken, IN_FLIGHT, now);
    assert_eq!(held.unwrap().claim.write.sent, Sent::Unknown);
    let mut held = in_force(1, 21.0);
    held.end(EndCause::Released, None, None, now);
    let (held, _) = held.released(Ok(not_taken), Sent::No, now);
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
fn a_number_that_the_device_rounded_is_the_nodes_own_and_the_one_sent_is_not() {
    let held = in_force(1, 20.5);
    assert_eq!(numbers(&held.ours()), [20.5]);
    let now = after(12 * MINUTE);
    let (same, _) = held.clone().looked(&levels(&[(SLOT, Some(20.5))]), now);
    assert!(same.unwrap().is_in_force());
    let (gone, changed) = held.looked(&levels(&[(SLOT, Some(21.0))]), now);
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
        Held::new(later, Some(earlier))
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
            answer: WriteAnswer::Nothing,
            after,
        };
        ending().released(Ok(report), Sent::No, now)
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
    let not_sent = |why, was| ending().released(Err(why), was, now);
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

/// What every slot in use holds.
type Slots = Vec<(u8, Option<f64>)>;

/// What can happen to a claim.
#[derive(Clone, Debug)]
enum Event {
    Look(Slots),
    Release(Slots, Option<Slots>),
    Doubt,
    End,
    Shorten(u64),
}

/// The slots of a device. A few values only, so that those of the claims come up often.
fn any_slots() -> impl Strategy<Value = Slots> {
    let held =
        proptest::option::weighted(0.9, proptest::sample::select(vec![18.0, 20.5, 21.0, 55.0]));
    let stronger = proptest::option::of(held.clone());
    let own = proptest::option::weighted(0.8, held);
    (stronger, own).prop_map(|(stronger, own)| {
        let stronger = stronger.map(|held| (3, held));
        stronger
            .into_iter()
            .chain(own.map(|held| (SLOT, held)))
            .collect()
    })
}

fn any_event() -> impl Strategy<Value = Event> {
    prop_oneof![
        4 => any_slots().prop_map(Event::Look),
        2 => (any_slots(), proptest::option::of(any_slots()))
            .prop_map(|(before, after)| Event::Release(before, after)),
        1 => Just(Event::Doubt),
        1 => Just(Event::End),
        1 => (0..100_u64).prop_map(Event::Shorten),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Whatever is read in whatever order: a claim is in force only with its value in the slot at the last
    /// read, it ends only when the slot does not hold what the node calls its own and its write cannot land
    /// any more, its outcome never changes once it is known, and its time never grows.
    #[test]
    fn no_order_of_events_breaks_what_a_claim_says(
        has_earlier in any::<bool>(),
        is_unanswered in any::<bool>(),
        events in proptest::collection::vec((any_event(), any::<bool>()), 1..12),
    ) {
        let now = after(20 * MINUTE);
        let earlier = has_earlier.then(|| in_force(1, 18.0).claim);
        let mut held = Held::new(claim(2), earlier);
        if is_unanswered {
            let silent = report(WriteAnswer::Nothing, Err(CallError::NoAnswer));
            held = held.written(&silent, IN_FLIGHT, after(11 * MINUTE)).0.unwrap();
        }
        for (event, is_early) in events {
            let asked = if is_early { 11 * MINUTE } else { 20 * MINUTE };
            let levels = |slots: &[(u8, Option<f64>)]| levels_at(asked, slots);
            let may_land = is_early && held.may_land_until().is_some();
            let before = held.clone();
            let mut ours = numbers(&held.ours());
            let (next, changed, read) = match event {
                Event::Look(slots) => {
                    let (next, changed) = held.looked(&levels(&slots), now);
                    (next, changed, Some(slots))
                }
                Event::Release(slots, last) => {
                    // The driver sends nothing unless the slot is the node's.
                    held.end(EndCause::Released, None, None, now);
                    // Once its own value was seen there, the earlier claim's is somebody else's.
                    if ours.contains(&21.0) && slots.contains(&(SLOT, Some(21.0))) {
                        ours = vec![21.0];
                    }
                    let seen = levels(&slots);
                    let own = slots.iter().find(|(slot, _)| *slot == SLOT);
                    let (result, read) = match own {
                        None => (Err(NotSent::SlotEmpty(seen)), Some(slots)),
                        Some((_, Some(value))) if ours.contains(value) => {
                            let report = Report {
                                before: seen,
                                taken: true,
                                answer: WriteAnswer::Accepted,
                                after: last.as_deref().map(levels).ok_or(CallError::NoAnswer),
                            };
                            (Ok(report), last)
                        }
                        Some(_) => (Err(NotSent::SlotTaken(seen)), Some(slots)),
                    };
                    let was = held.claim.release.sent;
                    let (next, changed) = held.released(result, was, now);
                    (next, changed, read)
                }
                Event::Doubt => {
                    held.doubt();
                    (Some(held), Vec::new(), None)
                }
                Event::End => {
                    held.end(EndCause::Expired, None, None, now);
                    (Some(held), Vec::new(), None)
                }
                Event::Shorten(seconds) => {
                    let changed = held.shorten(Duration::from_secs(seconds), now.monotonic());
                    (Some(held), changed, None)
                }
            };
            let own = read.as_ref().map(|slots| {
                let own = slots.iter().find(|(slot, _)| *slot == SLOT);
                own.map(|(_, held)| *held)
            });
            for claim in &changed {
                if let ClaimState::Over(cause) = claim.state && claim.id == before.claim.id {
                    // Either the slot holds nothing of the node, or the earlier claim has it again.
                    let is_ours = matches!(own, Some(Some(Some(held))) if ours.contains(&held));
                    let is_earlier = next.as_ref().is_some_and(|next| next.claim.id != claim.id);
                    prop_assert!(!is_ours || is_earlier, "{cause:?}");
                    // It was seen in the slot before, or it is too late for it to come.
                    let was_seen =
                        matches!(claim.outcome, Outcome::Applied | Outcome::Shadowed { .. });
                    prop_assert!(!may_land || was_seen);
                }
            }
            let Some(next) = next else {
                prop_assert!(changed.iter().any(|claim| claim.id == before.claim.id && !claim.is_open()));
                break;
            };
            if next.is_in_force() && next.claim.state != before.claim.state {
                let own = own.unwrap().unwrap().unwrap();
                prop_assert_eq!(numbers(&next.ours()), [own]);
            }
            if next.claim.id == before.claim.id {
                if before.claim.outcome != Outcome::Unknown {
                    prop_assert_eq!(&next.claim.outcome, &before.claim.outcome);
                    prop_assert_eq!(&next.claim.write, &before.claim.write);
                }
                let left = |held: &Held| held.claim.hold.as_ref().unwrap().ends;
                prop_assert!(left(&next) <= left(&before));
                prop_assert!(before.claim.ending.is_none() || next.claim.ending == before.claim.ending);
            }
            held = next;
        }
    }
}
