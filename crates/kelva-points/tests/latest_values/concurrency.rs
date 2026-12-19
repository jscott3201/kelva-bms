//! Writers and readers on threads of their own, on the operating system's clock.
//!
//! Every loop has an end of its own: a count, or a deadline that fails the test.

use std::sync::{Barrier, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use kelva_base::clock::Clock;
use kelva_points::sample::{DeviceFlags, Observation, Value, Via};
use kelva_points::table::{Intake, LatestValues, PointState, Reading};

use crate::support::{BOOT, TEMPERATURE, id, point};

/// Far longer than any of these tests needs, and shorter than the runner's own limit.
const DEADLINE: Duration = Duration::from_secs(30);

const SAMPLES: u64 = 20_000;

/// A table whose points cannot go stale during a test.
fn table(points: u8) -> Intake {
    let points = (1..=points).map(|number| {
        let mut point = point(number, TEMPERATURE);
        point.stale_after = Duration::from_secs(24 * 3600);
        point
    });
    Intake::new(points, Clock::system(), BOOT).unwrap()
}

/// An observation whose every part follows from `number`, so that a mix of two shows.
fn observation(number: u64) -> Observation {
    let bit = |place: u64| number >> place & 1 == 1;
    Observation {
        value: Ok(Value::Number(number as f64)),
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
    let expected = observation(number);
    let arrival = reading.arrival().unwrap();
    assert_eq!(
        (arrival.flags, arrival.via),
        (expected.flags, expected.via),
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
            intake.take(id(1), observation(number)).unwrap();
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
                    intake
                        .take(id(1), observation(number * 3 + writer))
                        .unwrap();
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
            intake.take(id(point), observation(number)).unwrap();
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
    for point in [id(1), id(2)] {
        intake.take(point, observation(1)).unwrap();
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
            for point in [id(1), id(2)] {
                intake.take(point, observation(number)).unwrap();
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
