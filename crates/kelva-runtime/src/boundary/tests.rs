//! What is caught, what is dropped when, and when an hour begins. Which panics count together, on which clock, is tested
//! with an instance.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::cell::Cell;
use std::panic::panic_any;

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

/// Panics when it is dropped, and what that panic carries does so too, this many times in all.
struct Carried(u32);

impl Drop for Carried {
    fn drop(&mut self) {
        if let Some(more) = self.0.checked_sub(1) {
            panic_any(Self(more));
        }
    }
}

#[test]
fn a_panic_that_carries_what_panics_when_it_is_dropped_does_not_leave_the_boundary() {
    for times in [1, 2, 9] {
        assert_eq!(contain::<()>(|| panic_any(Carried(times))), Err(Caught));
        assert_eq!(drop_inside(Carried(times)), Err(Caught));
        // The panic that goes on, and the one from the drop of what was kept.
        let kept = contain(|| {
            keep(Carried(times), |_| panic_any(Carried(times)));
        });
        assert_eq!(kept, Err(Caught));
    }
}

/// The instance is parked at the second one, so nothing asks again. A rule that ends its parking may one day.
#[test]
fn a_second_panic_does_not_begin_another_hour() {
    let mut panics = TwiceInAnHour::default();
    let at = |seconds| MonotonicTime::from_origin(Duration::from_secs(seconds));
    assert!(!panics.is_second(at(0)));
    assert!(panics.is_second(at(3000)));
    assert!(!panics.is_second(at(3600)));
}
