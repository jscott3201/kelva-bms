#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::SimulatedClock;
use kelva_base::supervision::Fence;

use super::*;
use crate::point::{Accepts, Kind};
use crate::sample::{Observation, Via};
use crate::table::Intake;
use crate::table::publishing::{Declared, PublishedPoint, Publisher};

fn id(number: u8) -> PointId {
    PointId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// A point that takes texts.
fn point(number: u8, name: &str) -> Point {
    Point {
        id: id(number),
        name: FieldText::new(name),
        accepts: Accepts::Text,
        stale_after: Duration::from_secs(15),
        enabled: true,
    }
}

/// A table of such points, one for each name.
fn table(names: &[&str]) -> Intake {
    let points = (0..).zip(names).map(|(number, name)| point(number, name));
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    Intake::new(points, clock.clock(), 1).unwrap()
}

fn take(intake: &Intake, value: Result<Value, FieldText>) {
    let observation = Observation {
        value,
        unit_stated: false,
        flags: None,
        via: Via::Poll,
        arrived: intake.0.clock.now(),
    };
    intake.take(id(0), observation).unwrap();
}

#[test]
fn a_table_takes_as_much_more_as_it_has_points_and_longer_texts() {
    let of = |names: &[&str]| table(names).latest_values().memory();
    let one = of(&["fan"]);
    assert_eq!(of(&[]), 0);
    assert_eq!(of(&["fan"; 100]), 100 * one);
    assert_eq!(of(&["fan status", "fan"]), 2 * one + 7);
    // The entry, the point and its name are each shared, which takes two counts.
    let records = size_of::<(PointId, Slot)>() + size_of::<Entry>() + size_of::<Point>();
    assert_eq!(one as usize, records + 3 * 2 * 8 + 3);
}

/// Each row takes the place of the one before it, so nothing of that is left in the number.
#[test]
fn what_is_known_of_a_point_counts_with_every_text_in_it_for_as_long_as_it_is_kept() {
    let intake = table(&["fan"]);
    let latest = intake.latest_values();
    let bare = latest.memory();
    let more = || latest.memory() - bare;
    let text = |length: usize| FieldText::new(&"x".repeat(length));
    let counts = 16;
    take(&intake, Ok(Value::Text(text(200))));
    assert_eq!(more(), 200 + counts);
    take(&intake, Ok(Value::Text(text(50))));
    assert_eq!(more(), 50 + counts);
    // A value of the wrong kind leaves the last good one, and so does an error of the device, which has a text of its own.
    take(&intake, Ok(Value::Boolean(true)));
    assert_eq!(more(), 50 + counts);
    take(&intake, Err(text(30)));
    assert_eq!(more(), 80 + 2 * counts);
    let now = intake.0.clock.now();
    intake.mark_down(id(0), text(20), now).unwrap();
    assert_eq!(more(), 100 + 3 * counts);
}

#[test]
fn the_reason_of_a_service_that_publishes_a_point_counts_like_that_of_a_device() {
    const SERVICE: Publisher = Publisher::new("device_health");
    let published = PublishedPoint {
        publisher: SERVICE,
        point: point(0, "fan"),
    };
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let intake = Intake::with_published([], [published], clock.clock(), 1).unwrap();
    let latest = intake.latest_values();
    let bare = latest.memory();
    assert_eq!(bare, table(&["fan"]).latest_values().memory());
    let declared = Declared {
        point: id(0),
        kind: Kind::Text,
        unit: None,
    };
    let run = Fence::default();
    let handle = intake.publisher_handle(SERVICE, [declared], run.pass());
    let reason = Err(FieldText::new("no answer"));
    let now = clock.clock().now();
    handle.unwrap().publish(id(0), reason, now).unwrap();
    assert_eq!(latest.memory() - bare, 9 + 16);
}

/// The look stands at the second point here, as when the machine stops that point's writer in the middle of its swap.
#[test]
fn a_look_that_waits_at_one_point_holds_up_no_writer_of_another() {
    let intake = table(&["fan", "pump"]);
    let latest = intake.latest_values();
    let held = intake.0.slots[&id(1)].lock();
    thread::scope(|scope| {
        let (begins, has_begun) = mpsc::channel();
        let look = scope.spawn(move || {
            begins.send(()).unwrap();
            latest.memory()
        });
        has_begun.recv().unwrap();
        // It has nothing to do but to come to the lock.
        thread::sleep(Duration::from_millis(50));
        let (wrote, written) = mpsc::channel();
        let intake = &intake;
        scope.spawn(move || {
            take(intake, Ok(Value::Boolean(true)));
            // Nobody waits for it any more once the test has failed.
            let _ = wrote.send(());
        });
        let is_written = written.recv_timeout(Duration::from_secs(10));
        let is_waiting = !look.is_finished();
        drop(held);
        assert!(is_written.is_ok() && is_waiting);
        look.join().unwrap();
    });
}
