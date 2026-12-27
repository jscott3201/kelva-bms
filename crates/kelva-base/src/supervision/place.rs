//! Whether a thread is at the store, for whoever watches it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Where a thread is: at the store, or anywhere else. A clone says the same.
///
/// A silent heartbeat does not say whether the disk holds the thread up or the thread hangs by itself. This does. It is one
/// flag in memory, so neither side waits for the other.
#[derive(Clone, Debug, Default)]
pub struct Place(Arc<AtomicBool>);

/// Says that the thread is anywhere else again, also when it leaves the store by a panic.
struct Leaves<'a>(&'a AtomicBool);

impl Drop for Leaves<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Place {
    /// Does `work`, which waits for the store. Only a call to the store belongs in here.
    pub fn at_the_store<T>(&self, work: impl FnOnce() -> T) -> T {
        self.0.store(true, Ordering::Release);
        let _leaves = Leaves(&self.0);
        work()
    }

    /// Whether the thread is at the store now.
    #[must_use]
    pub fn is_the_store(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::panic, reason = "a test wants a call to the store to panic")]

    use std::panic::{AssertUnwindSafe, catch_unwind};

    use super::*;

    #[test]
    fn a_thread_is_at_the_store_for_as_long_as_the_call_and_no_longer_also_when_it_panics() {
        let place = Place::default();
        let seen = place.clone();
        assert!(!seen.is_the_store());
        assert!(place.at_the_store(|| seen.is_the_store()));
        assert!(!seen.is_the_store());
        let call = AssertUnwindSafe(|| place.at_the_store(|| panic!("a test wanted this")));
        assert!(catch_unwind(call).is_err());
        assert!(!seen.is_the_store());
    }
}
