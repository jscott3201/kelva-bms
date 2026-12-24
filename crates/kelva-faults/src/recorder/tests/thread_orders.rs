//! The hand-over from one recorder to the next in many orders of the threads.
//!
//! This compiles the file of the turns a second time, with the locks of a library that runs one thread at a time and picks
//! the next one by chance. `docs/testing.md`, "Thread orders", says how to run an order again that has failed.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use shuttle::rand::{Rng, thread_rng};
use shuttle::thread;

use self::turns::{Number, Turns};

#[expect(
    clippy::duplicate_mod,
    reason = "it is the one text of the turns, with other locks"
)]
#[path = "../turns.rs"]
mod turns;

/// Those of the library. They work only inside of its runs, and nothing but the turns above sees them.
mod locks {
    pub(super) use shuttle::sync::atomic::{AtomicU64, Ordering};
    pub(super) use shuttle::sync::{Mutex, MutexGuard, PoisonError};
}

/// How many orders each test tries, new ones in every run.
const ORDERS: usize = 5_000;

/// A queue, and which recorder has taken each frame out of it.
#[derive(Debug, Default)]
struct Frames {
    left: Vec<u32>,
    taken: Vec<(u32, u32)>,
}

const FRAMES: u32 = 4;

/// How long the first recorder is left alone at most, in steps of the threads. By chance alone it would come to the last frame
/// in one order of some thousands.
const LEFT_ALONE: usize = 24;

/// Takes frames until there is none, or the turn is over. Gives how many it has taken.
fn takes(frames: &Turns<Frames>, turn: Number, name: u32) -> usize {
    let mut count = 0;
    let take = || {
        frames.act(turn, |frames| {
            let frame = frames.left.pop()?;
            frames.taken.push((name, frame));
            Some(())
        })
    };
    while take().flatten().is_some() {
        count += 1;
    }
    count
}

/// One recorder is given up while it is at work, and the next one begins at once. The first knows nothing of that, and ends
/// its turn when it is done with it.
#[test]
fn in_many_orders_each_frame_is_taken_once_and_in_its_order_and_none_by_a_recorder_after_the_next_one()
 {
    // How many the first has taken: none, some or all.
    let seen = Arc::new([const { AtomicUsize::new(0) }; 3]);
    let counts = Arc::clone(&seen);
    let scenario = move || {
        let frames = Turns::at(Frames {
            left: (0..FRAMES).collect(),
            taken: Vec::new(),
        });
        let first = frames.next();
        let shared = &frames;
        let of_the_first = thread::scope(|scope| {
            let of_the_first = scope.spawn(|| {
                let count = takes(&frames, first, 1);
                frames.leave(first);
                count
            });
            for _ in 0..thread_rng().gen_range(0..=LEFT_ALONE) {
                thread::yield_now();
            }
            frames.end();
            assert!(frames.is_over(first));
            let next = frames.next();
            let of_the_next = scope.spawn(move || takes(shared, next, 2));
            // Whoever comes to its own end late ends nobody else's turn.
            assert!(of_the_next.join().unwrap() <= FRAMES as usize);
            let count = of_the_first.join().unwrap();
            assert!(!frames.is_over(next));
            count
        });
        let Frames { left, taken } = &*frames.lock();
        assert_eq!(left.len(), 0);
        let by = taken.iter().map(|(name, _)| *name);
        assert!(by.is_sorted(), "{taken:?}");
        let in_order = taken.iter().map(|(_, frame)| *frame);
        assert!(in_order.eq((0..FRAMES).rev()), "{taken:?}");
        let which = match of_the_first {
            0 => 0,
            some if some < FRAMES as usize => 1,
            _ => 2,
        };
        counts[which].fetch_add(1, Ordering::Relaxed);
    };
    shuttle::check_random(scenario, ORDERS);
    // Without all three among the orders this has tried only a part of it.
    let seen = seen.each_ref().map(|count| count.load(Ordering::Relaxed));
    assert!(!seen.contains(&0), "{seen:?}");
}
