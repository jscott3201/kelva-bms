//! The queue of the writers in many orders of its threads.
//!
//! The threads of an ordinary test run in the few orders that the machine happens to give them. This compiles the file of
//! the queue a second time, with the locks of a library that runs one thread at a time and picks the next one at each lock,
//! by chance. The queue is the text that the node has; only what it takes from its neighbours is another.
//!
//! A red test prints the seed of the order that failed. `docs/testing.md`, "Thread orders", says how to run it again.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use shuttle::thread;

use self::queue::{Lane, LongestWaits, Queue};
use self::wait::Wait;
use super::StoreError;

#[expect(
    clippy::duplicate_mod,
    reason = "it is the one text of the queue, with other locks"
)]
#[path = "../queue.rs"]
mod queue;

/// Those of the library. They work only inside of its runs, and nothing but the queue above sees them.
mod locks {
    pub(super) use shuttle::sync::{Condvar, Mutex, MutexGuard, PoisonError};
}

/// Stands in for the limit of a wait. No time passes here: the library never ends a wait for its time.
mod wait {
    use std::time::Duration;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum Wait {
        /// Whoever has it waits for as long as it takes.
        Endless,
        /// Whoever has it gives up when it is not its turn at once.
        UsedUp,
    }

    impl Wait {
        pub(super) const fn left(self) -> Duration {
            match self {
                Self::Endless => Duration::MAX,
                Self::UsedUp => Duration::ZERO,
            }
        }
    }
}

/// Stands in for what is known of the holder: its name. It leaves out the times and what is told of long ones.
mod holding {
    #[derive(Debug, Default)]
    pub(super) struct Holding {
        pub(super) by: Option<&'static str>,
    }

    impl Holding {
        pub(super) const fn begins(&mut self, by: &'static str) {
            self.by = Some(by);
        }

        pub(super) const fn ends(&mut self) {
            self.by = None;
        }

        pub(super) const fn has_kept_one_out(&mut self) {}
    }
}

/// How many orders each test tries. They are new ones in every run.
const ORDERS: usize = 2_000;

/// A queue, and what its writers see of each other.
#[derive(Default)]
struct Watched {
    queue: Queue,
    writing: AtomicUsize,
}

impl Watched {
    /// One change of `by`, which notes that it has waited for this many milliseconds. Another thread can go on wherever this
    /// one takes or gives back a lock, and where it yields.
    fn change(
        &self,
        lane: Lane,
        by: &'static str,
        wait: Wait,
        waited: u64,
    ) -> Result<(), StoreError> {
        let turn = self.queue.turn(lane, by, &wait);
        self.queue.has_waited(lane, Duration::from_millis(waited));
        let turn = turn?;
        assert_eq!(
            self.writing.fetch_add(1, Ordering::SeqCst),
            0,
            "two write at once"
        );
        for _ in 0..2 {
            assert_eq!(
                self.queue.holding().by,
                Some(by),
                "the store names another as the one who writes"
            );
            thread::yield_now();
        }
        self.writing.fetch_sub(1, Ordering::SeqCst);
        drop(turn);
        Ok(())
    }

    /// Nobody writes and nobody waits any more, and no wait that was noted is lost.
    fn is_left(&self, longest: [u64; 2]) {
        assert_eq!(self.queue.who_waits(), (0, 0, false));
        assert_eq!(self.queue.holding().by, None);
        let [command, other] = longest.map(Duration::from_millis);
        assert_eq!(self.queue.take_longest(), LongestWaits { command, other });
    }
}

#[test]
fn in_each_order_one_writes_at_a_time_under_its_own_name_and_everybody_has_a_turn() {
    let scenario = || {
        let store = Watched::default();
        thread::scope(|scope| {
            for (by, lane, waited) in [
                ("points", Lane::Command, 3),
                ("model", Lane::Other, 5),
                ("faults", Lane::Other, 4),
            ] {
                let store = &store;
                scope.spawn(move || store.change(lane, by, Wait::Endless, waited).unwrap());
            }
        });
        store.is_left([3, 5]);
    };
    shuttle::check_random(scenario, ORDERS);
}

#[test]
fn in_each_order_one_that_gives_up_leaves_the_line_and_the_others_have_their_turns() {
    // How often it had a turn at once, and how often it gave up.
    let hasty = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
    let counts = Arc::clone(&hasty);
    let scenario = move || {
        let store = Watched::default();
        thread::scope(|scope| {
            for (by, lane) in [("points", Lane::Command), ("model", Lane::Other)] {
                let store = &store;
                scope.spawn(move || store.change(lane, by, Wait::Endless, 1).unwrap());
            }
            let (store, counts) = (&store, &counts);
            scope.spawn(move || {
                let gave_up = match store.change(Lane::Other, "faults", Wait::UsedUp, 2) {
                    Ok(()) => 0,
                    Err(StoreError::Busy) => 1,
                    Err(other) => panic!("{other}"),
                };
                counts[gave_up].fetch_add(1, Ordering::Relaxed);
            });
        });
        store.is_left([1, 2]);
    };
    shuttle::check_random(scenario, ORDERS);
    // Both have to be among the orders, or this tried only half of it.
    assert!(
        hasty.iter().all(|count| count.load(Ordering::Relaxed) > 0),
        "{hasty:?}"
    );
}
