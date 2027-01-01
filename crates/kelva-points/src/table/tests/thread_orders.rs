//! Two runs of a service that publish, in many orders of their threads.
//!
//! This compiles the file of the turns a second time, with the locks of a library that runs one thread at a time and picks
//! the next one by chance. `docs/testing.md`, "Thread orders", says how to run an order again that has failed.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use shuttle::rand::{Rng, thread_rng};
use shuttle::thread;

use self::locks::Pass;
use self::turn::Turns;
use crate::table::publishing::{NoHandle, Publisher};

#[expect(
    clippy::duplicate_mod,
    reason = "it is the one text of the turns, with other locks"
)]
#[path = "../turn.rs"]
mod turn;

/// Those of the library. They work only inside of its runs, and nothing but the turns above sees them.
mod locks {
    use std::sync::Arc;

    use shuttle::sync::atomic::{AtomicBool, Ordering};
    pub(super) use shuttle::sync::{Mutex, MutexGuard, PoisonError};

    /// Stands in for the pass of a run, and for the fence that closes it.
    #[derive(Clone, Debug, Default)]
    pub(super) struct Pass(Arc<AtomicBool>);

    impl Pass {
        pub(super) fn is_good(&self) -> bool {
            !self.0.load(Ordering::Acquire)
        }

        pub(super) fn close(&self) {
            self.0.store(true, Ordering::Release);
        }
    }
}

/// How many orders each test tries, new ones in every run.
const ORDERS: usize = 5_000;

const SERVICE: Publisher = Publisher::new("device_health");

/// How often each run publishes.
const FINDINGS: usize = 4;

/// How long the old run is left alone at most, in steps of the threads.
const LEFT_ALONE: usize = 24;

/// The turns, and what was written in them: the number of each sample, and the run that it is of. The list has a lock of the
/// standard library, which is no place to change threads: whoever takes it has the turn, so nobody waits for it.
#[derive(Default)]
struct Written {
    turns: Turns,
    samples: Mutex<Vec<(u64, u8)>>,
}

impl Written {
    /// Publishes as often as a run does, or until the run is over. Gives how often it has written.
    fn publish(&self, pass: &Pass, run: u8) -> usize {
        let write = || {
            let mut turn = self.turns.wait_with(pass)?;
            let number = turn.next_number();
            self.samples.lock().unwrap().push((number, run));
            Some(())
        };
        (0..FINDINGS).map_while(|_| write()).count()
    }
}

/// The old run is given up while it is at work, and knows nothing of that. The new one asks for its handle again and again,
/// from before the old pass is closed in some orders and from after it in others.
#[test]
fn in_many_orders_a_run_that_was_given_up_writes_nothing_after_the_handle_of_the_next_one() {
    // How often the old run has written nothing, a part or everything, and the new one had to ask once or more often.
    let seen = Arc::new([const { AtomicUsize::new(0) }; 5]);
    let counts = Arc::clone(&seen);
    let scenario = move || {
        let written = Written::default();
        let (old, new) = (Pass::default(), Pass::default());
        written.turns.admit(SERVICE, &old).unwrap();
        let (of_the_old, asked) = thread::scope(|scope| {
            let at_work = scope.spawn(|| written.publish(&old, 1));
            let next = scope.spawn(|| {
                let mut asked = 1;
                while let Err(refused) = written.turns.admit(SERVICE, &new) {
                    assert_eq!(refused, NoHandle::StillPublishing(SERVICE));
                    thread::yield_now();
                    asked += 1;
                }
                assert!(!old.is_good(), "two runs have a good handle");
                assert_eq!(written.publish(&new, 2), FINDINGS);
                asked
            });
            for _ in 0..thread_rng().gen_range(0..=LEFT_ALONE) {
                thread::yield_now();
            }
            old.close();
            (at_work.join().unwrap(), next.join().unwrap())
        });
        let samples = written.samples.lock().unwrap();
        assert!(samples.is_sorted_by_key(|(_, run)| *run), "{samples:?}");
        let numbers = samples.iter().map(|(number, _)| *number);
        assert!(numbers.eq(1..=samples.len() as u64), "{samples:?}");
        let how_much = match of_the_old {
            0 => 0,
            some if some < FINDINGS => 1,
            _ => 2,
        };
        counts[how_much].fetch_add(1, Ordering::Relaxed);
        counts[if asked == 1 { 3 } else { 4 }].fetch_add(1, Ordering::Relaxed);
    };
    shuttle::check_random(scenario, ORDERS);
    // Without all of them among the orders this has tried only a part of it.
    let seen = seen.each_ref().map(|count| count.load(Ordering::Relaxed));
    assert!(!seen.contains(&0), "{seen:?}");
}

/// Such as when a supervisor starts two runs by mistake.
#[test]
fn in_many_orders_one_of_two_runs_that_ask_at_once_gets_the_handle_and_the_other_hears_why() {
    let scenario = || {
        let turns = Turns::default();
        let passes = [Pass::default(), Pass::default()];
        let answers = thread::scope(|scope| {
            let turns = &turns;
            let asks = passes.each_ref();
            let asks = asks.map(|pass| scope.spawn(move || turns.admit(SERVICE, pass)));
            asks.map(|ask| ask.join().unwrap())
        });
        let refused = Err(NoHandle::StillPublishing(SERVICE));
        assert!(
            answers == [Ok(()), refused] || answers == [refused, Ok(())],
            "{answers:?}"
        );
    };
    shuttle::check_random(scenario, ORDERS);
}
