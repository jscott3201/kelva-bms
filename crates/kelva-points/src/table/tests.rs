//! What only the table itself can be brought into: a clock read too early, and a writer that stops
//! in the middle of its turn.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::sync::mpsc;
use std::thread;
use std::time::{Instant, UNIX_EPOCH};

use kelva_base::clock::SimulatedClock;

use super::*;
use crate::sample::Via;

const ON: Value = Value::Boolean(true);

fn id() -> PointId {
    PointId::mint(UNIX_EPOCH, [1; 10]).unwrap()
}

/// A table of one switch, and the clock it runs on.
fn table() -> (SimulatedClock, Intake) {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let point = Point {
        id: id(),
        name: FieldText::new("Supply fan status"),
        accepts: Accepts::Boolean,
        stale_after: Duration::from_secs(15),
        enabled: true,
    };
    let intake = Intake::new([point], clock.clock(), 1).unwrap();
    (clock, intake)
}

impl Intake {
    /// Takes in an answer to the switch's poll that arrives now.
    fn take_now(&self, value: Value) -> Result<(), NotTaken> {
        let observation = Observation {
            value: Ok(value),
            flags: None,
            via: Via::Poll,
            arrived: self.0.clock.now(),
        };
        self.take(id(), observation)
    }

    fn slot(&self) -> &Slot {
        self.0.slot(id()).unwrap()
    }
}

/// Waits until `condition` holds, for a twentieth of a second at most, and says whether it does.
///
/// It is for what must not happen: a writer that does not wait for its turn needs far less.
fn happens(condition: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(50);
    while Instant::now() < end {
        if condition() {
            return true;
        }
        thread::yield_now();
    }
    false
}

#[test]
fn a_sample_from_after_the_clock_was_read_is_stale_and_not_zero_seconds_old() {
    let (clock, intake) = table();
    let too_early = intake.0.clock.now().monotonic();
    clock.advance(Duration::from_nanos(1));
    intake.take_now(ON).unwrap();

    let reading = Reading {
        entry: intake.slot().latest(),
        now: too_early,
    };
    assert_eq!(reading.sample_age(), None);
    let last = Some(LastValue {
        value: &ON,
        age: None,
    });
    assert_eq!(reading.state(), PointState::Stale { last });

    let in_order = intake.latest_values().read(id()).unwrap();
    assert_eq!(in_order.quality(), Quality::Ok);
}

#[test]
fn a_known_age_of_the_last_good_value_is_not_lost_with_that_of_a_later_sample() {
    let (clock, intake) = table();
    intake.take_now(ON).unwrap();
    clock.advance(Duration::from_secs(1));
    let too_early = intake.0.clock.now().monotonic();
    clock.advance(Duration::from_secs(1));
    intake.take_now(Value::Number(1.0)).unwrap();

    let reading = Reading {
        entry: intake.slot().latest(),
        now: too_early,
    };
    assert_eq!(reading.sample_age(), None);
    let last = Some(LastValue {
        value: &ON,
        age: Some(Duration::from_secs(1)),
    });
    assert_eq!(reading.state(), PointState::Stale { last });
}

#[test]
fn a_writer_that_stops_in_the_middle_of_its_turn_holds_up_no_reader() {
    let (_clock, intake) = table();
    intake.take_now(ON).unwrap();

    let (answers, answer) = mpsc::channel();
    let stuck = intake.0.writing();
    let latest = intake.latest_values();
    let reader = thread::spawn(move || {
        let one = latest.read(id()).unwrap().quality();
        let many = latest.read_many([id()]).remove(0).unwrap().quality();
        answers.send([one, many]).unwrap();
    });
    let read = answer.recv_timeout(Duration::from_secs(30));
    // Let go first, so that a reader that did wait ends with the test.
    drop(stuck);
    assert_eq!(read, Ok([Quality::Ok, Quality::Ok]));
    reader.join().unwrap();
}

impl Intake {
    fn mark_down_now(&self) {
        let now = self.0.clock.now();
        self.mark_down(id(), FieldText::new("no answer"), now)
            .unwrap();
    }

    /// Marks the switch down, and disables it.
    fn lose_and_disable(&self) {
        self.mark_down_now();
        self.set_enabled(id(), false).unwrap();
    }
}

#[test]
fn no_writer_changes_a_point_while_another_has_the_turn() {
    type Write = fn(&Intake);
    let as_made: Write = |_| {};
    let writes: [(&str, Write, Write); 5] = [
        ("take", as_made, |intake| intake.take_now(ON).unwrap()),
        ("mark_down", as_made, Intake::mark_down_now),
        ("set_enabled", as_made, |intake| {
            intake.set_enabled(id(), false).unwrap();
        }),
        // A disabled point keeps the mark.
        (
            "mark_down on a disabled point",
            Intake::lose_and_disable,
            Intake::mark_down_now,
        ),
        // An answer that is refused ends the mark all the same.
        (
            "take on a disabled point",
            Intake::lose_and_disable,
            |intake| {
                let refused = intake.take_now(ON);
                assert_eq!(refused, Err(NotTaken::Disabled(id())));
            },
        ),
    ];
    for (name, prepare, write) in writes {
        let (_clock, intake) = table();
        prepare(&intake);
        let before = intake.slot().latest();
        let changed = || !Arc::ptr_eq(&before, &intake.slot().latest());

        let turn = intake.0.writing();
        let (starts, started) = mpsc::channel();
        let writer = thread::spawn({
            let intake = intake.clone();
            move || {
                starts.send(()).unwrap();
                write(&intake);
            }
        });
        started.recv().unwrap();
        let out_of_turn = happens(changed);
        drop(turn);
        writer.join().unwrap();
        assert!(!out_of_turn, "{name} did not wait for its turn");
        assert!(changed(), "{name} did nothing in its turn");
    }
}

#[test]
fn a_sample_that_waited_for_its_turn_is_refused_when_the_point_was_disabled_meanwhile() {
    let (_clock, intake) = table();
    let before = intake.slot().latest();
    let turn = intake.0.writing();
    let writer = thread::spawn({
        let intake = intake.clone();
        move || intake.take_now(ON)
    });
    // One that looked at the point before its turn has hold of the entry, beside its place in the
    // table and this test.
    happens(|| Arc::strong_count(&before) > 2);
    let disabled = Point {
        enabled: false,
        ..Point::clone(&before.point)
    };
    intake
        .slot()
        .replace(Entry::without_sample(disabled, before.as_of));
    drop(turn);

    assert_eq!(writer.join().unwrap(), Err(NotTaken::Disabled(id())));
    let reading = intake.latest_values().read(id()).unwrap();
    assert_eq!(reading.state(), PointState::Disabled);
}

#[test]
fn the_next_writer_goes_on_after_one_that_panicked_in_its_turn() {
    let (_clock, intake) = table();
    let panicking = intake.clone();
    thread::spawn(move || {
        let _turn = panicking.0.writing();
        panic!("a writer fails, as this test asks");
    })
    .join()
    .unwrap_err();

    intake.take_now(ON).unwrap();
    let reading = intake.latest_values().read(id()).unwrap();
    assert_eq!(reading.quality(), Quality::Ok);
    assert_eq!(reading.arrival().unwrap().stamp.sequence, 1);
}
