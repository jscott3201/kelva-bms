//! How late a frame starts, in shares of its period, and what the thread leaves for the journal.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::thread;

use kelva_base::clock::MonotonicTime;

use super::super::overruns::{Overruns, Stage};
use super::*;

/// The place of the count that goes up when a frame of this period starts this late.
fn counted(late_by: Duration, seconds: u64) -> usize {
    let meter = ThreadMeter::default();
    meter.count_start(late_by, Period::of_seconds(seconds));
    let starts = meter.starts();
    assert_eq!(starts.iter().sum::<u64>(), 1);
    starts.iter().position(|&count| count == 1).unwrap()
}

#[test]
fn a_frame_that_is_late_by_exactly_a_bound_is_within_it_and_one_a_nanosecond_later_is_not() {
    let nanosecond = Duration::from_nanos(1);
    for &seconds in Period::FOR_FAULT_RULES {
        for (place, bound) in ThreadMeter::BOUNDS.into_iter().enumerate() {
            let late_by = Duration::from_secs(seconds) * bound / 100;
            assert_eq!(counted(late_by, seconds), place, "{bound} % of {seconds} s");
            assert_eq!(counted(late_by + nanosecond, seconds), place + 1);
        }
        assert_eq!(counted(Duration::ZERO, seconds), 0);
        assert_eq!(counted(Duration::MAX, seconds), ThreadMeter::BOUNDS.len());
    }
}

#[test]
fn a_copy_of_a_meter_reads_the_same_counters() {
    let meter = ThreadMeter::default();
    let copy = meter.clone();
    meter.count_overruns(3);
    meter.count_start(Duration::from_secs(2), Period::of_seconds(5));
    assert_eq!((copy.overruns(), copy.starts()), (3, [0, 0, 0, 0, 1, 0]));
}

const SECOND: Duration = Duration::from_secs(1);

#[test]
fn a_run_that_goes_on_is_told_of_when_it_has_lasted_for_a_minute_and_no_sooner() {
    let meter = ThreadMeter::default();
    let mut overruns = Overruns::on("kelva-scan-0".to_owned(), meter.clone());
    let mut lost_at = |time| {
        overruns.frame(MonotonicTime::from_origin(time), SECOND, 1);
        meter.take_overran().map(|told| (told.run, told.frames))
    };
    let (began, millisecond) = (7 * SECOND, Duration::from_millis(1));
    assert_eq!(lost_at(began), None);
    assert_eq!(lost_at(began + 60 * SECOND - millisecond), None);
    assert_eq!(lost_at(began + 60 * SECOND), Some((Stage::GoesOn, 3)));
}

/// Somebody takes just when the thread has something to tell.
#[test]
fn what_the_meter_does_not_take_comes_with_the_next_frame_or_when_the_thread_stops() {
    let at = |second| MonotonicTime::from_origin(SECOND * second);
    let told = |run, frames, longest_delay, began| Overran {
        run,
        runs: 2,
        frames,
        longest_delay,
        began: at(began),
    };
    let meter = ThreadMeter::default();
    let mut overruns = Overruns::on("kelva-scan-0".to_owned(), meter.clone());

    let held = meter.0.overran.lock().unwrap();
    overruns.frame(at(10), 2 * SECOND, 3);
    overruns.end();
    overruns.frame(at(20), SECOND, 1);
    overruns.end();
    assert_eq!(meter.take_overran(), None);
    drop(held);
    assert_eq!(meter.take_overran(), None);
    // This one is on time.
    overruns.frame(at(30), Duration::ZERO, 0);
    let both = told(Stage::Ended, 4, 2 * SECOND, 10);
    assert_eq!(meter.take_overran(), Some(both));

    let held = meter.0.overran.lock().unwrap();
    overruns.frame(at(40), SECOND, 1);
    overruns.end();
    overruns.frame(at(50), 3 * SECOND, 2);
    // It has no next frame, so here it waits.
    let stops = thread::spawn(move || overruns.stop());
    thread::sleep(Duration::from_millis(50));
    assert!(!stops.is_finished());
    drop(held);
    stops.join().unwrap();
    let both = told(Stage::Stopped, 3, 3 * SECOND, 40);
    assert_eq!(meter.take_overran(), Some(both));
}
