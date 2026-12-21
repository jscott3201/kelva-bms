//! Which points take a value that a write read back, at moments that no link brings about.

use proptest::prelude::*;

use super::order::next;
use super::*;
use crate::contract::Flags;

/// Something that happens to the board, by its name.
type Happening = (&'static str, fn(&Board));

/// The place of the analog input of this number.
fn address(number: u8) -> ObjectAddress {
    ObjectAddress::checked(PointAddress::present_value(0, number.into())).unwrap()
}

/// Hands a value read back at the analog input `number` on, as a read that began at `began` found it.
fn read_back(board: &Board, began: Mark, number: u8) -> usize {
    board.read_back(began.place, address(number), |point| Sample {
        point,
        value: Ok(Value::Number(21.0)),
        unit: Ok(None),
        flags: Some(Flags::default()),
        arrived: began.at,
        device_time: None,
        via: Via::CheckRead,
    })
}

/// Whether the board would hand on a value read back at `number` by a read that began at `began`, and
/// how many streams took it when it tried.
fn offered(board: &Board, began: Mark, number: u8) -> (bool, usize) {
    let wanted = board.wants_read_back(began.place, address(number));
    (wanted, read_back(board, began, number))
}

/// A board whose points, the analog inputs 1 to `count`, were read once, in one stream.
fn read(clock: &SimulatedClock, limits: Limits, count: u8) -> (Board, Updates) {
    let board = board_with(clock, limits);
    board.starting();
    board.started();
    let mut updates = board.watch(inputs(count)).unwrap();
    read_again(&board);
    while next(&mut updates).is_some() {}
    (board, updates)
}

/// A regular read of every point that is due, answered by the configured device.
fn read_again(board: &Board) {
    let targets = due(board);
    assert!(board.answered(values(board, poll(board), &targets), &targets));
}

fn failure(board: &Board) -> Failure {
    Failure {
        at: board.clock.now(),
        kind: FailureKind::Link,
        text: String::new(),
    }
}

/// All that the board shows of the device and the points.
fn shown(board: &Board, count: u8) -> (NetworkHealth, Vec<Option<CollectionState>>) {
    let points = inputs(count).into_iter();
    let points = points.map(|source| board.collection(source.point));
    (board.health(), points.collect())
}

#[test]
fn a_value_read_back_goes_to_each_point_collected_at_its_place_and_changes_nothing_else() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let board = board(&clock);
    board.starting();
    board.started();
    let mut sources = inputs(2);
    let twin = PointSource {
        point: PointId::mint(UNIX_EPOCH, [9; 10]).unwrap(),
        ..sources[0].clone()
    };
    let mut updates = board.watch(std::mem::take(&mut sources)).unwrap();
    let mut twin_updates = board.watch(vec![twin.clone()]).unwrap();
    read_again(&board);
    while next(&mut updates).is_some() {}
    while next(&mut twin_updates).is_some() {}

    clock.advance(SECOND);
    let before = shown(&board, 2);
    let began = board.mark();
    assert_eq!(offered(&board, began, 1), (true, 2));
    let Some(Update::Sample(sample)) = next(&mut updates) else {
        panic!("no sample");
    };
    assert_eq!(sample.point, inputs(1)[0].point);
    assert_eq!((sample.via, sample.arrived), (Via::CheckRead, began.at));
    assert_eq!(next(&mut updates), None);
    let Some(Update::Sample(sample)) = next(&mut twin_updates) else {
        panic!("no sample");
    };
    assert_eq!(sample.point, twin.point);
    assert_eq!(shown(&board, 2), before);
    // Nothing is collected at the third input.
    assert_eq!(offered(&board, began, 3), (false, 0));
}

#[test]
fn a_value_read_back_is_dropped_when_anything_newer_is_known_of_the_device() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let newer: [Happening; 5] = [
        ("an answered regular read", read_again),
        ("a regular read without an answer", |board| {
            let targets = due(board);
            let miss = failed(board, Why::NoAnswer);
            assert_eq!(
                board.missed(&miss, &targets, Blame::Either),
                Verdict::Missed
            );
        }),
        ("another device", |board| {
            board.found_another(board.mark(), Some(7))
        }),
        ("a failure of the driver", |board| {
            board.failed(failure(board), SECOND);
            board.starting();
            board.started();
        }),
        ("the end of the driver", Board::stopped),
    ];
    for (what, news) in newer {
        let (board, mut updates) = read(&clock, Limits::default(), 1);
        let began = board.mark();
        news(&board);
        let before = shown(&board, 1);
        let mut waiting = Vec::new();
        while let Some(update) = next(&mut updates) {
            waiting.push(update);
        }
        assert_eq!(offered(&board, began, 1), (false, 0), "{what}");
        assert_eq!(next(&mut updates), None, "{what}");
        assert_eq!(shown(&board, 1), before, "{what}");
        // The news itself came, and nothing older took its place.
        let is_sample = |update: &Update| matches!(update, Update::Sample(sample) if sample.via == Via::CheckRead);
        assert!(!waiting.iter().any(is_sample), "{what}: {waiting:?}");
    }
}

#[test]
fn a_point_that_is_down_or_not_read_yet_takes_no_value_read_back_until_a_regular_read() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);

    // Collected, and not read yet.
    let board = board(&clock);
    board.starting();
    board.started();
    let _updates = board.watch(inputs(1)).unwrap();
    assert_eq!(offered(&board, board.mark(), 1), (false, 0));
    read_again(&board);
    assert_eq!(offered(&board, board.mark(), 1), (true, 1));

    // Down alone: the first input misses twice while the second answers in between.
    let limits = Limits {
        misses_before_offline: 2,
        ..Limits::default()
    };
    let (board, mut updates) = read(&clock, limits, 2);
    let targets = due(&board);
    let (first, second) = targets.split_at(1);
    for _ in 0..2 {
        let miss = failed(&board, Why::NoAnswer);
        assert_eq!(board.missed(&miss, first, Blame::Points), Verdict::Missed);
        assert!(board.answered(values(&board, poll(&board), second), second));
    }
    assert!(matches!(next(&mut updates), Some(Update::Sample(_))));
    assert!(matches!(next(&mut updates), Some(Update::Down(down)) if down.is_alone));
    while next(&mut updates).is_some() {}
    let began = board.mark();
    assert_eq!(offered(&board, began, 1), (false, 0));
    assert_eq!(offered(&board, began, 2), (true, 1));

    // The device lost, replaced, or the driver failed and started again.
    let lose: [Happening; 3] = [
        ("lost", |board| {
            let targets = due(board);
            let miss = failed(board, Why::NoAnswer);
            assert_eq!(board.missed(&miss, &targets, Blame::Device), Verdict::Lost);
        }),
        ("replaced", |board| {
            board.found_another(board.mark(), Some(7))
        }),
        ("restarted", |board| {
            board.failed(failure(board), SECOND);
            board.starting();
            board.started();
        }),
    ];
    let at_once = Limits {
        misses_before_offline: 1,
        ..Limits::default()
    };
    for (what, loss) in lose {
        let (board, _updates) = read(&clock, at_once, 1);
        loss(&board);
        assert_eq!(offered(&board, board.mark(), 1), (false, 0), "{what}");
        read_again(&board);
        assert_eq!(offered(&board, board.mark(), 1), (true, 1), "{what}");
    }
}

#[test]
fn a_stream_that_nobody_reads_takes_no_value_read_back() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let (board, updates) = read(&clock, Limits::default(), 1);
    drop(updates);
    assert_eq!(offered(&board, board.mark(), 1), (false, 0));
}

/// Something that the board hears of the device.
#[derive(Clone, Copy, Debug)]
enum Heard {
    Answer,
    Miss(Blame),
    Another,
    Failure,
}

fn any_heard() -> impl Strategy<Value = Heard> {
    prop_oneof![
        Just(Heard::Answer),
        prop_oneof![
            Just(Blame::Either),
            Just(Blame::Device),
            Just(Blame::Points)
        ]
        .prop_map(Heard::Miss),
        Just(Heard::Another),
        Just(Heard::Failure),
    ]
}

#[test]
fn a_replacement_found_before_a_read_back_and_told_after_it_is_not_dated_before_its_sample() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let (board, mut updates) = read(&clock, Limits::default(), 1);
    // A scan loses track of what it hears here, and finds another device in its result only at its end.
    clock.advance(SECOND);
    let missed = board.mark();
    clock.advance(SECOND);
    let began = board.mark();
    assert_eq!(read_back(&board, began, 1), 1);
    let Some(Update::Sample(sample)) = next(&mut updates) else {
        panic!("no value read back");
    };
    board.found_another(missed, Some(7));
    let Some(Update::Down(down)) = next(&mut updates) else {
        panic!("not down");
    };
    assert_eq!(down.reason, DownReason::Replaced);
    // Dated at the sample, and not before it: whoever keeps the newest of the point takes it.
    assert_eq!(down.at, sample.arrived);
    assert!(next(&mut updates).is_none());
}

#[test]
fn a_replacement_found_between_two_read_backs_and_told_after_both_is_not_dated_before_the_newer() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let (board, mut updates) = read(&clock, Limits::default(), 1);
    clock.advance(SECOND);
    let first = board.mark();
    assert_eq!(read_back(&board, first, 1), 1);
    let Some(Update::Sample(_)) = next(&mut updates) else {
        panic!("no first value read back");
    };
    // A scan loses track of what it hears between two writes, and finds another device only at its end.
    clock.advance(SECOND);
    let missed = board.mark();
    clock.advance(SECOND);
    let second = board.mark();
    assert_eq!(read_back(&board, second, 1), 1);
    let Some(Update::Sample(sample)) = next(&mut updates) else {
        panic!("no second value read back");
    };
    assert_eq!(sample.arrived, second.at);
    board.found_another(missed, Some(7));
    let Some(Update::Down(down)) = next(&mut updates) else {
        panic!("not down");
    };
    assert_eq!(down.reason, DownReason::Replaced);
    // Dated at the newer sample: the older one would leave the mark before it, and outdated.
    assert_eq!(down.at, sample.arrived);
    assert!(next(&mut updates).is_none());
}

/// Lets the board hear of it, as a call that begins and ends now.
fn hear(board: &Board, heard: Heard) {
    match heard {
        Heard::Answer => {
            let targets = due(board);
            board.answered(values(board, poll(board), &targets), &targets);
        }
        Heard::Miss(blame) => {
            let targets = due(board);
            board.missed(&failed(board, Why::NoAnswer), &targets, blame);
        }
        Heard::Another => board.found_another(board.mark(), Some(7)),
        Heard::Failure => {
            board.failed(failure(board), SECOND);
            board.starting();
            board.started();
        }
    }
}

/// Lets the board hear of it as found out at `found`, which may be long before it is told. Only another
/// device and a failure of the driver can be told late; the rest is heard as a call that ends now.
fn hear_found_at(board: &Board, heard: Heard, found: Mark) {
    match heard {
        Heard::Another => board.found_another(found, Some(7)),
        Heard::Failure => {
            let failed = Failure {
                at: found.at,
                ..failure(board)
            };
            board.failed(failed, SECOND);
            board.starting();
            board.started();
        }
        Heard::Answer | Heard::Miss(_) => hear(board, heard),
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// In whatever order the board hears of the device after a value was read back, and however late it
    /// is told what was found out before that read began, no down mark is dated before the sample that
    /// was handed on: also when another value was read back before it was found out.
    #[test]
    fn no_down_mark_is_dated_before_a_value_read_back_however_late_it_is_told(
        before in prop::collection::vec(any_heard(), 0..10),
        twice in any::<bool>(),
        after in prop::collection::vec((any_heard(), any::<bool>()), 1..6),
    ) {
        let clock = SimulatedClock::starting_at(UNIX_EPOCH);
        let (board, mut updates) = read(&clock, Limits::default(), 1);
        for heard in before {
            clock.advance(SECOND);
            hear(&board, heard);
        }
        clock.advance(SECOND);
        if twice {
            let first = board.mark();
            read_back(&board, first, 1);
            clock.advance(SECOND);
        }
        let early = board.mark();
        clock.advance(SECOND);
        let began = board.mark();
        while next(&mut updates).is_some() {}
        let taken = read_back(&board, began, 1);
        let handed_on = next(&mut updates);
        let arrived = match &handed_on {
            Some(Update::Sample(sample)) if sample.via == Via::CheckRead => sample.arrived,
            None if taken == 0 => return Ok(()),
            other => panic!("{other:?}"),
        };
        for (heard, is_late) in after {
            clock.advance(SECOND);
            let found = if is_late { early } else { board.mark() };
            hear_found_at(&board, heard, found);
            while let Some(update) = next(&mut updates) {
                if let Update::Down(down) = update {
                    prop_assert!(down.at.monotonic() >= arrived.monotonic(), "{:?} {:?}", down, arrived);
                }
            }
        }
    }

    /// In whatever order the board heard of the device, a value read back goes to the point exactly when
    /// nothing was heard of the device after its read began and the device may be written to: it answered for
    /// the point last, and nothing speaks against it.
    #[test]
    fn a_value_read_back_goes_to_the_point_only_while_nothing_newer_speaks_against_it(
        misses in 1_u32..4,
        before in prop::collection::vec(any_heard(), 0..20),
        after in prop::collection::vec(any_heard(), 0..3),
    ) {
        let clock = SimulatedClock::starting_at(UNIX_EPOCH);
        let limits = Limits {
            misses_before_offline: misses,
            ..Limits::default()
        };
        let (board, mut updates) = read(&clock, limits, 1);
        for heard in before {
            clock.advance(SECOND);
            hear(&board, heard);
        }
        let began = board.mark();
        for heard in &after {
            clock.advance(SECOND);
            hear(&board, *heard);
        }
        while next(&mut updates).is_some() {}
        let expected = after.is_empty() && board.may_write(device()).is_ok();
        let taken = usize::from(expected);
        prop_assert_eq!(offered(&board, began, 1), (expected, taken));
        let read_back = next(&mut updates);
        let is_read_back = matches!(&read_back, Some(Update::Sample(sample)) if sample.via == Via::CheckRead);
        prop_assert_eq!(is_read_back, expected, "{:?}", read_back);
    }
}
