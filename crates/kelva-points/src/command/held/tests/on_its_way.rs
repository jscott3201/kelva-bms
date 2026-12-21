//! What may still land: writes and releases that nobody answered, or that the slot did not show yet.

use super::*;

#[test]
fn a_write_without_a_read_after_it_is_in_doubt_until_its_slot_is_read() {
    let now = after(11 * MINUTE);
    let silent = report(WriteAnswer::Nothing, Err(CallError::NoAnswer));
    let (held, changed) = Held::new(claim(1), None, first_run()).written(&silent, IN_FLIGHT, now);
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
    let (held, changed) =
        Held::new(claim(1), None, first_run()).written(&silent, IN_FLIGHT, after(sent_at));
    let held = held.unwrap();
    assert_eq!(held.claim.state, ClaimState::Unconfirmed);
    assert_eq!(held.claim.outcome, Outcome::Unknown);
    assert_eq!(changed, from_ref(&held.claim));
    assert_eq!(held.may_change_until(), Some(after(until).monotonic()));

    // It was asked for too early, however late the answer came, and whatever is in the slot.
    for slots in [vec![], vec![(SLOT, Some(55.0))], vec![(SLOT, None)]] {
        let early = levels_at(just_before, &slots);
        let (still, changed) = held.clone().looked(&early, after(20 * MINUTE));
        let still = still.unwrap();
        assert_eq!((&still.claim, changed), (&held.claim, vec![]));
        assert_eq!(still.may_change_until(), held.may_change_until());
    }
    // The value itself counts at any time.
    let landed = levels_at(sent_at, &[(SLOT, Some(21.0))]);
    let (seen, _) = held.clone().looked(&landed, after(sent_at));
    let seen = seen.unwrap();
    assert!(seen.is_in_force());
    assert_eq!(seen.claim.outcome, Outcome::Applied);
    assert_eq!(seen.may_change_until(), None);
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
    let write =
        Held::new(claim(1), Some(earlier), first_run()).written(&silent, IN_FLIGHT, after(sent_at));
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
    let (held, _) = held.released(Ok(emptied), Sent::No, IN_FLIGHT, after(sent_at));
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
    let (kept, _) = held
        .clone()
        .released(Err(empty), Sent::Yes, IN_FLIGHT, after(until));
    assert_eq!(kept.unwrap().claim.state, ending);
    let (gone, changed) = held
        .clone()
        .released(Ok(landed), Sent::Yes, IN_FLIGHT, after(until));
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
        let (gone, changed) = held
            .clone()
            .released(result, Sent::Yes, IN_FLIGHT, after(until));
        assert!(gone.is_none());
        assert_eq!(changed[0].state, ClaimState::Over(EndCause::Released));
        let Outcome::Failed(failed) = &changed[0].outcome else {
            panic!("{changed:?}");
        };
        assert_eq!(failed.cause, EndCause::WriteNotConfirmed);
    }
}

#[test]
fn a_node_that_starts_after_it_may_have_sent_something_gives_that_the_time_to_land() {
    let start = after(11 * MINUTE);
    let until = 11 * MINUTE + IN_FLIGHT;
    let resumed = |claim| Held::resumed(claim, None, &boot("first", true), IN_FLIGHT, start);
    for answer in [None, Some(Answered::Nothing), Some(Answered::Accepted)] {
        let mut claim = claim(1);
        claim.write.answer = answer;
        let early = levels_at(11 * MINUTE, &[]);
        let (held, changed) = resumed(claim).looked(&early, start);
        let held = held.unwrap();
        assert_eq!(held.claim.state, ClaimState::Unconfirmed);
        assert_eq!(changed, []);
        let (gone, _) = held.looked(&levels_at(until, &[]), after(until));
        assert!(gone.is_none());
    }
    // Nothing lands any more of what the device refused, and of what was seen in its slot.
    let mut refused = claim(1);
    refused.write.answer = Some(Answered::Refused(String::new()));
    let seen = in_force(1, 21.0).claim;
    for claim in [refused, seen.clone()] {
        assert_eq!(resumed(claim).may_change_until(), None);
    }
    // The slot held the same before, or it was seen with another number: nobody has seen it land.
    let mut again = seen.clone();
    again.write.before = Some(Slot::Holds(Value::Number(21.0)));
    let until = Some(after(until).monotonic());
    for claim in [again, in_force(1, 20.5).claim] {
        assert_eq!(resumed(claim).may_change_until(), until);
    }
    // The same for a release.
    for sent in [Sent::Unknown, Sent::Yes] {
        let mut ending = seen.clone();
        ending.ending = Some(Ending {
            cause: EndCause::Expired,
            at: start.civil(),
            by: None,
            reason: None,
        });
        ending.under_way = Some(UnderWay::begins(
            BootId::new("first").unwrap(),
            start.monotonic(),
        ));
        ending.release.sent = sent;
        assert_eq!(resumed(ending).may_change_until(), until);
    }
}

#[test]
fn the_same_value_again_proves_nothing_of_a_write_without_an_answer() {
    let sent_at = 11 * MINUTE;
    let there = |at| levels_at(at, &[(SLOT, Some(21.0))]);
    let again = |answer, before| {
        let report = Report {
            before,
            ..report(answer, Ok(there(sent_at)))
        };
        let again = Held::new(claim(2), Some(in_force(1, 21.0).claim), first_run());
        again.written(&report, IN_FLIGHT, after(sent_at)).0.unwrap()
    };
    let until = Some(after(sent_at + IN_FLIGHT).monotonic());

    let held = again(WriteAnswer::Nothing, there(sent_at));
    assert_eq!(held.claim.outcome, Outcome::Unknown);
    assert_eq!(held.may_change_until(), until);
    let (held, _) = held.looked(&there(sent_at + IN_FLIGHT), after(sent_at + IN_FLIGHT));
    let held = held.unwrap();
    assert_eq!(held.claim.outcome, Outcome::Applied);
    assert_eq!(held.may_change_until(), None);

    // With an answer it is in force at once, and may come once more all the same.
    let held = again(WriteAnswer::Accepted, there(sent_at));
    assert_eq!(held.claim.state, ClaimState::Applied);
    assert_eq!(held.may_change_until(), until);
    let (held, _) = held.looked(&levels_at(sent_at, &[]), after(sent_at));
    assert_eq!(held.unwrap().claim.state, ClaimState::Unconfirmed);

    // Somebody had emptied the slot before, so it has landed.
    let held = again(WriteAnswer::Nothing, levels_at(sent_at, &[]));
    assert_eq!(held.claim.state, ClaimState::Applied);
    assert_eq!(held.may_change_until(), None);
}

#[test]
fn the_first_read_tells_what_the_device_made_of_a_number_if_it_comes_in_time() {
    let sent_at = 11 * MINUTE;
    let until = sent_at + IN_FLIGHT;
    let lost = report(WriteAnswer::Accepted, Err(CallError::NoAnswer));
    let earlier = || in_force(1, 18.0).claim;
    let written = || {
        let held = Held::new(claim(2), Some(earlier()), first_run());
        let held = held.written(&lost, IN_FLIGHT, after(sent_at)).0.unwrap();
        assert_eq!(held.claim.state, ClaimState::Unconfirmed);
        held
    };
    let rounded = |at| levels_at(at, &[(SLOT, Some(20.5))]);
    let in_time = until.checked_sub(Duration::from_nanos(1)).unwrap();
    let (held, _) = written().looked(&rounded(in_time), after(until));
    let held = held.unwrap();
    assert_eq!(held.claim.outcome, Outcome::Applied);
    assert_eq!(numbers(&held.ours()), [20.5, 21.0]);
    // Nothing tells it from the number of somebody else, so the write may still land.
    assert_eq!(held.may_change_until(), Some(after(until).monotonic()));
    let (held, _) = held.looked(&rounded(until), after(until));
    let held = held.unwrap();
    assert_eq!(held.claim.state, ClaimState::Applied);
    assert_eq!(held.may_change_until(), None);

    let is_theirs = |step: Step| {
        let (gone, changed) = step;
        assert!(gone.is_none());
        let replaced = ClaimState::Over(EndCause::ReplacedByAnotherWriter);
        assert_eq!(changed[0].state, replaced);
    };
    // Too late, or the device was away, or another read came before: it may be somebody else's.
    is_theirs(written().looked(&rounded(until), after(until)));
    let mut away = written();
    away.lost();
    let (away, _) = away.looked(&rounded(in_time), after(in_time));
    is_theirs(away.unwrap().looked(&rounded(until), after(until)));
    let empty = levels_at(sent_at, &[]);
    let (second, _) = written().looked(&empty, after(sent_at));
    let (second, _) = second.unwrap().looked(&rounded(in_time), after(in_time));
    is_theirs(second.unwrap().looked(&rounded(until), after(until)));
}

#[test]
fn a_release_that_nobody_answered_keeps_the_claim_open_until_it_cannot_land_any_more() {
    let sent_at = 20 * MINUTE;
    let until = sent_at + IN_FLIGHT;
    let ours = levels_at(sent_at, &[(SLOT, Some(21.0))]);
    let release = |answer, after_it| {
        let mut held = in_force(1, 21.0);
        held.end(EndCause::Released, None, None, after(sent_at));
        let report = Report {
            before: ours.clone(),
            ..report(answer, after_it)
        };
        held.released(Ok(report), Sent::No, IN_FLIGHT, after(sent_at))
    };
    let empty = |at| levels_at(at, &[]);
    for (answer, after_it) in [
        (WriteAnswer::Nothing, Ok(empty(sent_at))),
        (WriteAnswer::Nothing, Ok(ours.clone())),
        (WriteAnswer::Nothing, Err(CallError::NoAnswer)),
        // The device said yes, and the slot does not show it.
        (WriteAnswer::Accepted, Ok(ours.clone())),
        (WriteAnswer::Accepted, Err(CallError::NoAnswer)),
    ] {
        let (held, _) = release(answer, after_it);
        let held = held.unwrap();
        assert_eq!(held.may_change_until(), Some(after(until).monotonic()));
        // A later one that was answered and seen says nothing of the first.
        let next = Report {
            before: ours.clone(),
            ..report(WriteAnswer::Accepted, Ok(empty(sent_at)))
        };
        let next = held.released(Ok(next), Sent::Yes, IN_FLIGHT, after(sent_at));
        let mut held = next.0.unwrap();
        for at in [sent_at, until.checked_sub(Duration::from_nanos(1)).unwrap()] {
            let early = NotSent::SlotEmpty(empty(at));
            let (still, _) = held.released(Err(early), Sent::Yes, IN_FLIGHT, after(at));
            held = still.unwrap();
            assert!(held.is_ending());
        }
        let then = NotSent::SlotEmpty(empty(until));
        let (gone, changed) = held.released(Err(then), Sent::Yes, IN_FLIGHT, after(until));
        assert!(gone.is_none());
        assert_eq!(changed[0].state, ClaimState::Over(EndCause::Released));
    }
    // What was seen to be done, or refused, is not on its way.
    assert!(
        release(WriteAnswer::Accepted, Ok(empty(sent_at)))
            .0
            .is_none()
    );
    let no = ProtocolError::Bacnet(
        bacnet_types::error::RemoteError::Abort {
            reason: bacnet_types::enums::AbortReason::OTHER,
        }
        .into(),
    );
    let (held, _) = release(WriteAnswer::Refused(no), Ok(ours.clone()));
    assert_eq!(held.unwrap().may_change_until(), None);
}

#[test]
fn an_earlier_claim_that_somebody_ended_comes_back_only_to_be_released() {
    let now = after(12 * MINUTE);
    let earlier = in_force(1, 18.0).claim;
    let silent = report(WriteAnswer::Nothing, Err(CallError::NoAnswer));
    let later = Held::new(claim(2), Some(earlier.clone()), first_run());
    let mut held = later.written(&silent, IN_FLIGHT, now).0.unwrap();
    assert!(held.end_earlier(claim(3).id, person(), None, now).is_none());
    assert!(held.end_earlier(claim(2).id, person(), None, now).is_none());
    let (ending, row) = held.end_earlier(earlier.id, person(), None, now).unwrap();
    let row = row.unwrap();
    assert!(matches!(ending.state, ClaimState::Ending { .. }));
    assert_eq!(row.state, ClaimState::Over(EndCause::Replaced));
    assert_eq!(row.ending, ending.ending);
    assert_eq!(ending.ending.as_ref().unwrap().by, Some(person()));
    // Whoever comes second changes nothing.
    let again = held.end_earlier(earlier.id, person(), None, after(13 * MINUTE));
    assert_eq!(again, Some((ending.clone(), None)));
    // An end that a start without a clock has decided is not in the ledger before somebody asks for it.
    for (kept, is_stored) in [(earlier.clone(), false), (row.clone(), true)] {
        let boot = boot("second", false);
        let mut held = Held::resumed(held.claim.clone(), Some(kept), &boot, IN_FLIGHT, now);
        let (ending, row) = held.end_earlier(earlier.id, person(), None, now).unwrap();
        assert_eq!(row.is_none(), is_stored);
        assert!(row.is_none_or(|row| row.ending == ending.ending));
        let (_, again) = held.end_earlier(earlier.id, person(), None, now).unwrap();
        assert_eq!(again, None);
    }

    let before = levels(&[(SLOT, Some(18.0))]);
    let restarted = Held::resumed(
        held.claim.clone(),
        Some(row),
        &boot("first", false),
        IN_FLIGHT,
        now,
    );
    let day = 24 * 60 * MINUTE;
    for held in [held, restarted] {
        let (back, _) = held.looked(&before, after(20 * MINUTE));
        let mut back = back.unwrap();
        assert_eq!(back.claim.state, ending.state);
        assert_eq!(back.claim.ending, ending.ending);
        assert!(!back.is_in_force());
        // Its end can be brought about from now on, so its day begins now and not when it was decided.
        let under_way = UnderWay::begins(first_run(), after(20 * MINUTE).monotonic());
        assert_eq!(back.claim.under_way, Some(under_way));
        let early = after(day + 20 * MINUTE - Duration::from_nanos(1));
        assert!(!back.abandon(day, early.monotonic()));
        assert!(back.abandon(day, after(day + 20 * MINUTE).monotonic()));
    }
}
