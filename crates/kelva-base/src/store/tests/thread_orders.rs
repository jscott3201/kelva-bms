//! The queue of the writers in many orders of its threads.
//!
//! The threads of an ordinary test run in the few orders that the machine happens to give them. This compiles the file of
//! the queue a second time, with the locks of a library that runs one thread at a time and picks the next one by chance
//! wherever a lock is taken or given back. The queue is the text that the node has. Only what it takes from its neighbours
//! is another.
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

/// Stands in for the limit of a wait, without a clock: the library never ends a wait for its time.
mod wait {
    use std::time::Duration;

    #[derive(Clone, Copy, Debug)]
    pub(super) enum Wait {
        /// Whoever has it waits for as long as it takes.
        Endless,
        /// Whoever has it gives up unless it has its turn at once.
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

/// Stands in for what is known of the holder: its name. It leaves out the times, and so what is told of long ones.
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

/// How many orders each test tries, new ones in every run. The rarest of the faults that were planted here on 23 December
/// 2026 showed in one order of 300.
const ORDERS: usize = 5_000;

/// A queue, and what its writers see of each other.
#[derive(Default)]
struct Watched {
    queue: Queue,
    /// How many write now. Not one of the library's: each step of those is one more place to change threads, and the more
    /// of them a scenario has, the more seldom it meets a rare order.
    writing: AtomicUsize,
}

impl Watched {
    /// One change of `by`, which has waited for this many milliseconds, as it says.
    fn change(
        &self,
        lane: Lane,
        by: &'static str,
        wait: Wait,
        waited: u64,
    ) -> Result<(), StoreError> {
        let turn = self.queue.turn(lane, by, &wait);
        // The store notes this for one that was refused too, which has no turn then.
        self.queue.has_waited(lane, Duration::from_millis(waited));
        let turn = turn?;
        let others = self.writing.fetch_add(1, Ordering::SeqCst);
        assert_eq!(others, 0, "two write at once");
        let holder = self.queue.holding().by;
        assert_eq!(holder, Some(by), "the holder is not the one who writes");
        self.writing.fetch_sub(1, Ordering::SeqCst);
        drop(turn);
        Ok(())
    }

    /// Nobody writes and nobody waits any more, and the longest wait of each lane is known, the command lane first.
    fn is_done(&self, longest: [u64; 2]) {
        assert_eq!(self.queue.who_waits(), (0, 0, false));
        assert_eq!(self.queue.holding().by, None);
        let [command, other] = longest.map(Duration::from_millis);
        assert_eq!(self.queue.take_longest(), LongestWaits { command, other });
    }
}

/// One that never has its turn is a deadlock, which the library finds.
#[test]
fn in_many_orders_one_writes_at_a_time_under_its_own_name_and_everybody_has_a_turn() {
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
        store.is_done([3, 5]);
    };
    shuttle::check_random(scenario, ORDERS);
}

#[test]
fn in_many_orders_one_that_gives_up_leaves_the_line_and_the_others_have_their_turns() {
    // How often it had its turn at once, and how often it gave up.
    let hasty = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
    let counts = Arc::clone(&hasty);
    let scenario = move || {
        let store = Watched::default();
        thread::scope(|scope| {
            for (by, lane) in [("points", Lane::Command), ("model", Lane::Other)] {
                let store = &store;
                scope.spawn(move || store.change(lane, by, Wait::Endless, 1).unwrap());
            }
            scope.spawn(|| {
                let has_given_up = match store.change(Lane::Other, "faults", Wait::UsedUp, 2) {
                    Ok(()) => 0,
                    Err(StoreError::Busy) => 1,
                    Err(other) => panic!("{other}"),
                };
                counts[has_given_up].fetch_add(1, Ordering::Relaxed);
            });
        });
        store.is_done([1, 2]);
    };
    shuttle::check_random(scenario, ORDERS);
    // Without both among the orders this has tried only half of it.
    let hasty = hasty.each_ref().map(|count| count.load(Ordering::Relaxed));
    assert!(!hasty.contains(&0), "{hasty:?}");
}
