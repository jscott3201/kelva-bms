//! What only the table itself can be brought into: a clock read too early, and a writer that stops
//! in the middle of its turn.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::sync::mpsc;
use std::thread;
use std::time::UNIX_EPOCH;

use kelva_base::clock::SimulatedClock;

use super::*;
use crate::sample::Via;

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

fn running() -> Observation {
    Observation {
        value: Ok(Value::Boolean(true)),
        flags: None,
        via: Via::Poll,
    }
}

#[test]
fn a_sample_from_after_the_clock_was_read_is_stale_and_not_zero_seconds_old() {
    let (clock, intake) = table();
    let too_early = intake.0.clock.now().monotonic();
    clock.advance(Duration::from_nanos(1));
    intake.take(id(), running()).unwrap();

    let entry = intake.0.slot(id()).unwrap().latest();
    let reading = Reading::at(Arc::clone(&entry), too_early);
    assert_eq!(reading.age(), None);
    assert_eq!(
        reading.state(),
        PointState::Stale {
            last: Some(&Value::Boolean(true)),
        }
    );
    let in_order = Reading::at(entry, intake.0.clock.now().monotonic());
    assert_eq!(in_order.quality(), Quality::Ok);
}

#[test]
fn a_writer_that_stops_in_the_middle_of_its_turn_holds_up_no_reader() {
    let (_clock, intake) = table();
    intake.take(id(), running()).unwrap();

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

    intake.take(id(), running()).unwrap();
    let reading = intake.latest_values().read(id()).unwrap();
    assert_eq!(reading.quality(), Quality::Ok);
    assert_eq!(reading.arrival().unwrap().stamp.sequence, 1);
}
