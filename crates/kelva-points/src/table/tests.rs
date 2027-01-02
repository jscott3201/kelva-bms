//! What only the table itself can be brought into: a clock read too early, and a writer that stops
//! in the middle of its turn.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod thread_orders;

use std::sync::mpsc;
use std::thread;
use std::time::{Instant, UNIX_EPOCH};

use kelva_base::clock::SimulatedClock;
use kelva_base::supervision::Fence;

use super::publishing::{Declared, PublishRefused, PublisherHandle};
use super::*;
use crate::point::Kind;
use crate::sample::Via;

const ON: Value = Value::Boolean(true);

fn id() -> PointId {
    PointId::mint(UNIX_EPOCH, [1; 10]).unwrap()
}

fn switch() -> Point {
    Point {
        id: id(),
        name: FieldText::new("Supply fan status"),
        accepts: Accepts::Boolean,
        stale_after: Duration::from_secs(15),
        enabled: true,
    }
}

/// A table of one switch, and the clock it runs on.
fn table() -> (SimulatedClock, Intake) {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let intake = Intake::new([switch()], clock.clock(), 1).unwrap();
    (clock, intake)
}

impl Intake {
    /// Takes in an answer to the switch's poll that arrives now.
    fn take_now(&self, value: Value) -> Result<(), NotTaken> {
        let observation = Observation {
            value: Ok(value),
            unit_stated: false,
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

/// Starts `write` on another thread while this test has the turn, and puts what `meanwhile` makes of
/// the entry in its place, as a writer in its turn would. Then it gives the turn up, and gives what
/// `write` returned.
fn waits_for_turn<T: Send + 'static>(
    intake: &Intake,
    write: impl FnOnce(&Intake) -> T + Send + 'static,
    meanwhile: impl FnOnce(&Entry) -> Entry,
) -> T {
    let before = intake.slot().latest();
    let turn = intake.0.writing();
    let writer = thread::spawn({
        let intake = intake.clone();
        move || write(&intake)
    });
    // One that looked at the point before its turn has hold of the entry, beside its place in the
    // table and this test.
    happens(|| Arc::strong_count(&before) > 2);
    intake.slot().replace(&turn, meanwhile(&before));
    drop(turn);
    writer.join().unwrap()
}

/// What a down mark found at `at` makes of `before`.
fn marked(before: &Entry, reason: &str, at: Moment) -> Entry {
    Entry {
        point: Arc::clone(&before.point),
        as_of: before.as_of.max(at.monotonic()),
        heard: at.monotonic(),
        down: Some(DownMark {
            reason: FieldText::new(reason),
            at,
        }),
        last: before.last.clone(),
    }
}

#[test]
fn a_sample_that_waited_for_its_turn_is_refused_when_the_point_was_disabled_meanwhile() {
    let (_clock, intake) = table();
    let taken = waits_for_turn(
        &intake,
        |intake| intake.take_now(ON),
        |before| {
            let disabled = Point {
                enabled: false,
                ..Point::clone(&before.point)
            };
            Entry::without_sample(disabled, before.as_of)
        },
    );
    assert_eq!(taken, Err(NotTaken::Disabled(id())));
    let reading = intake.latest_values().read(id()).unwrap();
    assert_eq!(reading.state(), PointState::Disabled);
}

#[test]
fn an_enabling_that_waited_for_its_turn_keeps_a_down_mark_given_meanwhile() {
    let (_clock, intake) = table();
    intake.set_enabled(id(), false).unwrap();
    let found = intake.0.clock.now();
    let enabled = waits_for_turn(
        &intake,
        |intake| intake.set_enabled(id(), true),
        |before| marked(before, "no answer", found),
    );
    assert_eq!(enabled, Ok(()));
    let reading = intake.latest_values().read(id()).unwrap();
    let down = PointState::Down {
        reason: &FieldText::new("no answer"),
        at: found,
        last: None,
    };
    assert_eq!(reading.state(), down);
}

#[test]
fn a_refused_answer_that_waited_for_its_turn_leaves_a_newer_down_mark_given_meanwhile() {
    let (clock, intake) = table();
    intake.lose_and_disable();
    clock.advance(Duration::from_secs(1));
    let answer = Observation {
        value: Ok(ON),
        unit_stated: false,
        flags: None,
        via: Via::Poll,
        arrived: intake.0.clock.now(),
    };
    clock.advance(Duration::from_secs(1));
    let found = intake.0.clock.now();
    let refused = waits_for_turn(
        &intake,
        move |intake| intake.take(id(), answer),
        |before| marked(before, "another device", found),
    );
    assert_eq!(refused, Err(NotTaken::Disabled(id())));
    // The mark is from after the answer, so the answer leaves it.
    intake.set_enabled(id(), true).unwrap();
    let reading = intake.latest_values().read(id()).unwrap();
    let down = PointState::Down {
        reason: &FieldText::new("another device"),
        at: found,
        last: None,
    };
    assert_eq!(reading.state(), down);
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

const SERVICE: Publisher = Publisher::new("device_health");

/// A handle for the run of `fence`, which publishes the switch.
fn handle(intake: &Intake, fence: &Fence) -> PublisherHandle {
    let declared = Declared {
        point: id(),
        kind: Kind::Boolean,
        unit: None,
    };
    let handle = intake.publisher_handle(SERVICE, [declared], fence.pass());
    handle.unwrap()
}

/// With the real pass and a real thread: the old run waits for its turn while it is given up and the next one publishes.
/// Both found their value at the same moment, so the time refuses neither.
#[test]
fn what_a_run_publishes_is_refused_when_it_was_given_up_while_it_waited_for_its_turn() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let published = PublishedPoint {
        publisher: SERVICE,
        point: switch(),
    };
    let intake = Intake::with_published([], [published], clock.clock(), 1).unwrap();
    let (old, new) = (Fence::default(), Fence::default());
    let of_the_old = handle(&intake, &old);
    let now = clock.clock().now();
    let refused = waits_for_turn(
        &intake,
        move |_| of_the_old.publish(id(), Ok(Value::Boolean(false)), now),
        |before| {
            old.close();
            let arrival = Arrival {
                stamp: ReceiveStamp {
                    time: now.civil(),
                    start: 1,
                    sequence: 1,
                },
                received: now.monotonic(),
                via: Via::Published,
                flags: None,
            };
            let value = Ok(Passed {
                value: ON,
                unit_stated: false,
            });
            before.with_sample(value, arrival)
        },
    );
    assert_eq!(refused, Err(PublishRefused::PassIsOver));
    let reading = intake.latest_values().read(id()).unwrap();
    let age = Duration::ZERO;
    assert_eq!(reading.state(), PointState::Ok { value: &ON, age });
    // The turn was not kept.
    let of_the_new = handle(&intake, &new);
    of_the_new.publish(id(), Ok(ON), now).unwrap();
}
