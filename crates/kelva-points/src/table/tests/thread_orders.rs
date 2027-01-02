//! Two runs of a service that publish, in many orders of their threads.
//!
//! This compiles the files of the turns and of the handle a second time, with the locks of a library that runs one thread at
//! a time and picks the next one by chance. A small [`Table`] stands in for the real one; its entries are the real ones.
//! `docs/testing.md`, "Thread orders", says how to run an order again that has failed.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;

use kelva_base::clock::{Moment, MonotonicTime, SimulatedClock};
use kelva_base::id::PointId;
use shuttle::rand::{Rng, thread_rng};
use shuttle::thread;

use self::locks::{Mutex, Pass};
use self::publishing::{Declared, NoHandle, PublishRefused, Publisher, PublisherHandle};
use self::turn::{Turn, Turns};
use super::{id, switch};
use crate::point::Kind;
use crate::sample::{ReceiveStamp, Value};
use crate::table::{Entry, NotTaken, UnknownPoint, WrongTime};

#[expect(
    clippy::duplicate_mod,
    reason = "it is the one text of the handle, with other locks"
)]
#[expect(dead_code, reason = "the orders need no more than a part of it")]
#[path = "../publishing.rs"]
mod publishing;

#[expect(
    clippy::duplicate_mod,
    reason = "it is the one text of the turns, with other locks"
)]
#[path = "../turn.rs"]
mod turn;

/// Those of the library. They work only inside of its runs, and nothing but the files above and the table here sees them.
mod locks {
    use std::sync::Arc;

    use shuttle::sync::atomic::{AtomicBool, Ordering};
    pub(super) use shuttle::sync::{Mutex, MutexGuard, PoisonError};

    /// Stands in for the pass of a run, and for the fence that closes it.
    #[derive(Clone, Debug, Default)]
    pub struct Pass(Arc<AtomicBool>);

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

/// Stands in for the handle of the table.
pub struct Intake(Arc<Table>);

/// Stands in for the table. Its time refuses nothing. No other writer stands beside the service here, so this does not show
/// that the others take their turns at the same lock.
#[derive(Debug)]
struct Table {
    turns: Turns,
    slots: BTreeMap<PointId, Slot>,
}

/// Stands in for the place of a point. It keeps every entry, in the order in which they were put there.
#[derive(Debug)]
struct Slot {
    entries: Mutex<Vec<Arc<Entry>>>,
    publisher: Option<Publisher>,
}

impl Slot {
    fn latest(&self) -> Arc<Entry> {
        Arc::clone(self.entries.lock().unwrap().last().unwrap())
    }

    fn replace(&self, _: &Turn, entry: Entry) {
        self.entries.lock().unwrap().push(Arc::new(entry));
    }
}

impl Table {
    fn slot(&self, point: PointId) -> Result<&Slot, UnknownPoint> {
        self.slots.get(&point).ok_or(UnknownPoint(point))
    }

    const fn in_time(&self, _: MonotonicTime, _: MonotonicTime) -> Result<(), WrongTime> {
        Ok(())
    }

    const fn stamp(&self, turn: &mut Turn, at: Moment) -> ReceiveStamp {
        ReceiveStamp {
            time: at.civil(),
            start: 1,
            sequence: turn.next_number(),
        }
    }
}

impl Intake {
    /// One switch, which [`SERVICE`] publishes.
    fn of_a_switch(now: Moment) -> Self {
        let slot = Slot {
            entries: Mutex::new(vec![Arc::new(Entry::without_sample(
                switch(),
                now.monotonic(),
            ))]),
            publisher: Some(SERVICE),
        };
        Self(Arc::new(Table {
            turns: Turns::default(),
            slots: BTreeMap::from([(id(), slot)]),
        }))
    }

    fn handle(&self, pass: &Pass) -> Result<PublisherHandle, NoHandle> {
        let declared = Declared {
            point: id(),
            kind: Kind::Boolean,
            unit: None,
        };
        self.publisher_handle(SERVICE, [declared], pass.clone())
    }

    /// The number of each sample and its value, which says by which run it is.
    fn samples(&self) -> Vec<(u64, Value)> {
        let entries = self.0.slots[&id()].entries.lock().unwrap();
        let samples = entries.iter().filter_map(|entry| entry.last.as_ref());
        samples
            .map(|it| (it.arrival.stamp.sequence, it.value.clone().unwrap().value))
            .collect()
    }
}

/// Publishes as often as a run does, or until the run is over. Gives how often that was taken.
fn publish(handle: &PublisherHandle, value: bool, now: Moment) -> usize {
    let publish = || {
        let taken = handle.publish(id(), Ok(Value::Boolean(value)), now);
        taken.inspect_err(|refused| assert_eq!(*refused, PublishRefused::PassIsOver))
    };
    (0..FINDINGS).map_while(|_| publish().ok()).count()
}

/// The old run is given up while it is at work, and knows nothing of that. The new one asks for its handle again and again,
/// from before the old pass is closed in some orders and from after it in others.
#[test]
fn in_many_orders_a_run_that_was_given_up_writes_nothing_after_the_handle_of_the_next_one() {
    // How often the old run has written nothing, a part or everything, and the new one had to ask once or more often.
    let seen = Arc::new([const { AtomicUsize::new(0) }; 5]);
    let counts = Arc::clone(&seen);
    let now = SimulatedClock::starting_at(UNIX_EPOCH).clock().now();
    let scenario = move || {
        let intake = Intake::of_a_switch(now);
        let (old, new) = (Pass::default(), Pass::default());
        let of_the_old = intake.handle(&old).unwrap();
        let (of_the_old, asked) = thread::scope(|scope| {
            let at_work = scope.spawn(|| publish(&of_the_old, false, now));
            let next = scope.spawn(|| {
                let mut asked = 1;
                let of_the_new = loop {
                    match intake.handle(&new) {
                        Ok(handle) => break handle,
                        Err(refused) => assert_eq!(refused, NoHandle::StillPublishing(SERVICE)),
                    }
                    thread::yield_now();
                    asked += 1;
                };
                assert!(!old.is_good(), "two runs have a good handle");
                assert_eq!(publish(&of_the_new, true, now), FINDINGS);
                asked
            });
            for _ in 0..thread_rng().gen_range(0..=LEFT_ALONE) {
                thread::yield_now();
            }
            old.close();
            (at_work.join().unwrap(), next.join().unwrap())
        });
        let of_each = [(false, of_the_old), (true, FINDINGS)];
        let values = of_each.map(|(value, times)| vec![Value::Boolean(value); times]);
        let expected: Vec<_> = (1..).zip(values.concat()).collect();
        assert_eq!(intake.samples(), expected);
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
