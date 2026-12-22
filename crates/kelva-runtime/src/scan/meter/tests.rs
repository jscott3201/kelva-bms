//! How late a frame starts, in shares of its period.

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
