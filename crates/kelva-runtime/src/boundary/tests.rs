//! What is caught, what is dropped when, and which panics count together.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::cell::Cell;

use super::*;

/// Panics when it is dropped, and says that it was.
struct Panicking<'a>(&'a Cell<u32>);

impl Drop for Panicking<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
        panic!("the drop panics");
    }
}

/// If it were dropped while the first panic unwinds, this process would be gone.
#[test]
fn what_a_panic_leaves_is_dropped_once_and_outside_of_it_though_its_drop_panics_too() {
    let drops = Cell::new(0);
    let kept = contain(|| {
        keep(Panicking(&drops), |_| panic!("the work panics"));
    });
    assert_eq!((kept, drops.get()), (Err(Caught), 1));
}

#[test]
fn what_is_kept_comes_back_with_what_was_found_out_about_it() {
    let (kept, length) = keep(vec![1, 2, 3], Vec::len);
    assert_eq!((kept.len(), length), (3, 3));
}

#[test]
fn a_panic_in_a_drop_is_caught_like_any_other() {
    let drops = Cell::new(0);
    assert_eq!(drop_inside(Panicking(&drops)), Err(Caught));
    assert_eq!((drop_inside(7), drops.get()), (Ok(()), 1));
}

#[test]
fn a_panic_counts_with_the_first_one_for_an_hour_and_the_hour_does_not_move() {
    // When there is a panic, in seconds and nanoseconds since the first, and whether it is the second one.
    let nanos_before = |seconds: u64| Duration::from_secs(seconds) - Duration::from_nanos(1);
    let seconds = Duration::from_secs;
    let rows: [&[(Duration, bool)]; 4] = [
        &[(seconds(0), false), (seconds(0), true)],
        &[(seconds(0), false), (nanos_before(3600), true)],
        // Exactly an hour later it is a first one again, and its own hour begins.
        &[
            (seconds(0), false),
            (seconds(3600), false),
            (nanos_before(7200), true),
        ],
        &[
            (seconds(0), false),
            (seconds(4000), false),
            (seconds(7599), true),
        ],
    ];
    for row in rows {
        let mut panics = Panics::default();
        let began = MonotonicTime::from_origin(seconds(12));
        for (after, is_second) in row {
            let at = began.saturating_add(*after);
            assert_eq!(panics.is_second(at), *is_second, "{row:?} at {after:?}");
        }
    }
}

/// The instance is parked at the second one, so nothing asks again. A rule that ends its parking may one day.
#[test]
fn a_second_panic_does_not_begin_another_hour() {
    let mut panics = Panics::default();
    let at = |seconds| MonotonicTime::from_origin(Duration::from_secs(seconds));
    assert!(!panics.is_second(at(0)));
    assert!(panics.is_second(at(3000)));
    assert!(!panics.is_second(at(3600)));
}
