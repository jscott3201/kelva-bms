//! Writers and readers on threads of their own.
//!
//! Every loop has an end of its own: a count, or a deadline that fails the test.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Barrier, mpsc};
use std::time::{Duration, Instant};
use std::{hint, thread};

use kelva_base::clock::{Clock, Moment};
use kelva_points::sample::{DeviceFlags, Observation, Value, Via};
use kelva_points::table::{Intake, LatestValues, NotTaken, PointState, Quality, Reading};
use kelva_points::text::FieldText;

use crate::published::{self, Run};
use crate::support::{START, TEMPERATURE, Table, id, point};

/// Far longer than any of these tests needs, and shorter than the runner's own limit.
const DEADLINE: Duration = Duration::from_secs(30);

const SAMPLES: u64 = 20_000;

/// A table on the operating system's clock, whose points cannot go stale during a test.
fn table(points: u8) -> Intake {
    let points = (1..=points).map(|number| {
        let mut point = point(number, TEMPERATURE);
        point.stale_after = Duration::from_secs(24 * 3600);
        point
    });
    Intake::new(points, Clock::system(), START).unwrap()
}

/// An observation whose every part but the time follows from `number`, so that a mix of two shows.
fn observation(number: u64, arrived: Moment) -> Observation {
    let bit = |place: u64| number >> place & 1 == 1;
    Observation {
        value: Ok(Value::Number(number as f64)),
        unit_stated: bit(4),
        flags: Some(DeviceFlags {
            in_alarm: bit(0),
            fault: bit(1),
            overridden: bit(2),
            out_of_service: bit(3),
        }),
        via: match number % 4 {
            0 => Via::FirstRead,
            1 => Via::Notification,
            2 => Via::Poll,
            _ => Via::CheckRead,
        },
        arrived,
    }
}

/// Takes `number` into a point. When another writer's answer came later and was faster, it tries
/// again with a new one.
fn take(intake: &Intake, point: u8, number: u64) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let observation = observation(number, Clock::system().now());
        match intake.take(id(point), observation) {
            Ok(()) => return,
            Err(NotTaken::Outdated(_)) => assert!(Instant::now() < deadline),
            Err(refused) => panic!("{refused}"),
        }
    }
}

/// The number that every part of a reading follows from. Panics when the parts are of two samples,
/// and when the value is not ok: a fresh sample reads as anything else only if its age is unknown,
/// because the clock was read before the sample.
fn whole(reading: &Reading) -> u64 {
    let PointState::Ok {
        value: Value::Number(value),
        ..
    } = reading.state()
    else {
        panic!("{reading:?}");
    };
    let number = *value as u64;
    let expected = observation(number, Clock::system().now());
    let arrival = reading.arrival().unwrap();
    assert_eq!(
        (arrival.flags, arrival.via, reading.unit_stated_not_read()),
        (expected.flags, expected.via, expected.unit_stated),
        "{reading:?}"
    );
    number
}

/// Reads point 1 until the sample `last` is there. Each reading is whole, and none is older than
/// the one before it.
fn follow(latest: &LatestValues, last: u64, check: impl Fn(&Reading, u64)) {
    let deadline = Instant::now() + DEADLINE;
    let mut seen = None;
    loop {
        assert!(Instant::now() < deadline, "stuck at {seen:?} of {last}");
        let reading = latest.read(id(1)).unwrap();
        let Some(arrival) = reading.arrival() else {
            assert_eq!(seen, None, "a sample went away");
            continue;
        };
        let number = whole(&reading);
        check(&reading, number);
        let now = (arrival.stamp.sequence, arrival.received);
        if let Some((sequence, received)) = seen {
            assert!(now.0 >= sequence, "{sequence} then {}", now.0);
            assert!(now.1 >= received, "a receive time went back");
        }
        seen = Some(now);
        if arrival.stamp.sequence == last {
            return;
        }
    }
}

#[test]
fn readers_beside_one_writer_see_whole_samples_that_never_go_back() {
    let intake = table(1);
    let latest = intake.latest_values();
    let start = Barrier::new(5);
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                start.wait();
                follow(&latest, SAMPLES, |reading, number| {
                    // With one writer the stamp follows from the value as well.
                    assert_eq!(reading.arrival().unwrap().stamp.sequence, number);
                });
            });
        }
        start.wait();
        for number in 1..=SAMPLES {
            take(&intake, 1, number);
        }
    });
}

#[test]
fn writers_of_one_point_take_turns_and_no_reader_sees_a_sample_go_back() {
    let intake = table(1);
    let latest = intake.latest_values();
    let start = Barrier::new(6);
    thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                start.wait();
                follow(&latest, 3 * SAMPLES, |_, _| {});
            });
        }
        for writer in 0..3 {
            let (start, intake) = (&start, &intake);
            scope.spawn(move || {
                start.wait();
                for number in 1..=SAMPLES {
                    take(intake, 1, number * 3 + writer);
                }
            });
        }
    });
}

#[test]
fn a_read_of_many_points_beside_their_writer_finds_every_one_whole_and_fresh() {
    const POINTS: u8 = 50;
    let intake = table(POINTS);
    let latest = intake.latest_values();
    let write_all = |number| {
        for point in 1..=POINTS {
            take(&intake, point, number);
        }
    };
    write_all(1);
    let start = Barrier::new(2);
    thread::scope(|scope| {
        scope.spawn(|| {
            start.wait();
            (2..=1000).for_each(write_all);
        });
        start.wait();
        let deadline = Instant::now() + DEADLINE;
        let mut done = false;
        while !done {
            assert!(Instant::now() < deadline);
            let readings = latest.read_many((1..=POINTS).map(id));
            done = readings
                .iter()
                .map(|reading| whole(reading.as_ref().unwrap()))
                .min()
                == Some(1000);
        }
    });
}

#[test]
fn a_reader_that_keeps_its_readings_and_stops_does_not_hold_up_a_writer() {
    let intake = table(2);
    for point in [1, 2] {
        take(&intake, point, 1);
    }
    // The readers take their readings, say so, and then do nothing until the test ends.
    let (holds, held) = mpsc::channel();
    let readers: Vec<_> = (0..4)
        .map(|_| {
            let (latest, holds) = (intake.latest_values(), holds.clone());
            let (release, released) = mpsc::channel::<()>();
            let reader = thread::spawn(move || {
                let mut readings: Vec<_> = (0..100).map(|_| latest.read(id(1)).unwrap()).collect();
                for reading in latest.read_many([id(1), id(2)]) {
                    readings.push(reading.unwrap());
                }
                holds.send(()).unwrap();
                let _ = released.recv();
                // What a reader holds is still the sample it took.
                readings.iter().all(|reading| whole(reading) == 1)
            });
            (release, reader)
        })
        .collect();
    for _ in &readers {
        held.recv_timeout(DEADLINE).unwrap();
    }

    let (writes, written) = mpsc::channel();
    let writer = thread::spawn(move || {
        for number in 2..=SAMPLES {
            for point in [1, 2] {
                take(&intake, point, number);
            }
        }
        writes.send(intake).unwrap();
    });
    let intake = written
        .recv_timeout(DEADLINE)
        .expect("the writer finishes while the readers stand still");
    writer.join().unwrap();
    let reading = intake.latest_values().read(id(2)).unwrap();
    assert_eq!(whole(&reading), SAMPLES);

    for (release, reader) in readers {
        drop(release);
        assert!(reader.join().unwrap());
    }
}

/// Enables and disables point 1 again and again beside a thread that does nothing but `write` to it, and looks whether it
/// stays disabled each time. The clock of `table` stands still, so that nothing is refused for its time.
fn stays_disabled(table: &Table, write: impl Fn() + Sync) {
    const ROUNDS: u32 = 20_000;
    let done = AtomicBool::new(false);
    let start = Barrier::new(2);
    let mut came_back = 0;
    thread::scope(|scope| {
        scope.spawn(|| {
            let deadline = Instant::now() + DEADLINE;
            start.wait();
            while !done.load(Ordering::Relaxed) && Instant::now() < deadline {
                write();
            }
        });
        start.wait();
        for _ in 0..ROUNDS {
            table.intake.set_enabled(id(1), true).unwrap();
            table.intake.set_enabled(id(1), false).unwrap();
            let disabled = (0..10).all(|_| table.quality() == Quality::Disabled);
            came_back += u32::from(!disabled);
        }
        done.store(true, Ordering::Relaxed);
    });
    assert_eq!(came_back, 0, "of {ROUNDS} times");
}

#[test]
fn a_point_that_is_disabled_beside_its_writer_stays_disabled() {
    let table = Table::with_temperature();
    stays_disabled(&table, || {
        let _ = table.intake.take(id(1), table.number(13.0));
    });
}

#[test]
fn a_published_point_that_is_disabled_beside_its_service_stays_disabled() {
    let table = published::table(TEMPERATURE);
    let run = Run::of(&table);
    stays_disabled(&table, || {
        let _ = run.publish(Ok(Value::Number(13.0)), table.now());
    });
}

/// A run whose pass is looked at in one turn and whose value is put there in another one would put it over that of the next
/// run. How often this test meets that depends on the machine, so the old run publishes on three threads.
/// `src/table/tests/thread_orders.rs` has the same in orders that do not depend on it, on a table that stands in for this.
#[test]
fn a_run_that_is_given_up_while_it_publishes_puts_nothing_over_the_value_of_the_next_one() {
    const ROUNDS: u32 = 3_000;
    let table = published::table(TEMPERATURE);
    // Every value is from the same moment, so that the time refuses none.
    let now = table.now();
    let publish = |run: &Run, number| run.publish(Ok(Value::Number(number)), now);
    let of_the_new = PointState::Ok {
        value: &Value::Number(2.0),
        age: Duration::ZERO,
    };
    let mut wrong = 0;
    for round in 0..ROUNDS {
        let old = Run::of(&table);
        let start = Barrier::new(4);
        thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    start.wait();
                    let _ = (0..SAMPLES).find(|_| publish(&old, 1.0).is_err());
                });
            }
            start.wait();
            // It is closed at another place in its work each time.
            (0..round % 100).for_each(|_| hint::spin_loop());
            old.fence.close();
            publish(&Run::of(&table), 2.0).unwrap();
        });
        wrong += u32::from(table.read().state() != of_the_new);
    }
    assert_eq!(wrong, 0, "of {ROUNDS} rounds");
}

#[test]
fn a_down_mark_beside_a_writer_never_brings_an_older_sample_back() {
    // The clock stands still, so that nothing is refused for its time.
    let table = Table::with_temperature();
    let start = Barrier::new(3);
    thread::scope(|scope| {
        scope.spawn(|| {
            start.wait();
            for number in 1..=SAMPLES {
                table.take(observation(number, table.now()));
            }
        });
        scope.spawn(|| {
            start.wait();
            for _ in 1..=SAMPLES {
                table.mark_down("no answer");
            }
        });
        start.wait();
        let deadline = Instant::now() + DEADLINE;
        let mut seen = 0;
        while seen < SAMPLES {
            assert!(Instant::now() < deadline, "stuck at {seen} of {SAMPLES}");
            let reading = table.read();
            let Some(arrival) = reading.arrival() else {
                assert_eq!(seen, 0, "a sample went away");
                continue;
            };
            let sequence = arrival.stamp.sequence;
            assert!(sequence >= seen, "{seen} then {sequence}");
            seen = sequence;
            if let PointState::Down { reason, last, .. } = reading.state() {
                assert_eq!(reason, &FieldText::new("no answer"));
                assert_eq!(last.unwrap().value, &Value::Number(sequence as f64));
            }
        }
    });
}

#[test]
fn a_point_switched_off_and_on_beside_a_writer_of_down_marks_never_reads_as_if_its_device_answered()
{
    const ROUNDS: u32 = 20_000;
    // The clock stands still, so that no mark is refused for its time.
    let table = Table::with_temperature();
    table.mark_down("no answer");
    let done = AtomicBool::new(false);
    let start = Barrier::new(3);
    let mut wrong = Vec::new();
    thread::scope(|scope| {
        scope.spawn(|| {
            let deadline = Instant::now() + DEADLINE;
            start.wait();
            while !done.load(Ordering::Relaxed) && Instant::now() < deadline {
                table.mark_down("no answer");
            }
        });
        let reader = scope.spawn(|| {
            let deadline = Instant::now() + DEADLINE;
            let mut seen = Vec::new();
            start.wait();
            while !done.load(Ordering::Relaxed) && Instant::now() < deadline {
                let quality = table.quality();
                if !matches!(quality, Quality::Down | Quality::Disabled) {
                    seen.push(quality);
                }
            }
            seen
        });
        start.wait();
        for _ in 0..ROUNDS {
            table.intake.set_enabled(id(1), false).unwrap();
            if table.quality() != Quality::Disabled {
                wrong.push(table.quality());
            }
            table.intake.set_enabled(id(1), true).unwrap();
            if table.quality() != Quality::Down {
                wrong.push(table.quality());
            }
        }
        done.store(true, Ordering::Relaxed);
        wrong.extend(reader.join().unwrap());
    });
    assert_eq!(wrong, [], "of {ROUNDS} rounds");
}
