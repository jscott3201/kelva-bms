//! Faults that a test puts into a part of the node, so that a supervisor has something to see.
//!
//! Whoever holds the [`Pulse`] of a part can put one in, so a test reaches every part of a node that runs, and no part
//! knows of it. The part takes the fault where it marks its [heartbeat](super::Heartbeat). That a part ends by itself is
//! none of these: no mark can make it return.
//!
//! ```
//! use std::thread;
//!
//! use kelva_base::supervision::Heartbeat;
//! use kelva_base::supervision::faults::Fault;
//!
//! for fault in [Fault::Block, Fault::Stall] {
//!     let heartbeat = Heartbeat::default();
//!     let fault = heartbeat.pulse().put_in(fault);
//!     let part = thread::spawn(move || heartbeat.mark());
//!     while !fault.is_taken() {
//!         thread::yield_now();
//!     }
//!     assert!(!part.is_finished());
//!     drop(fault);
//!     assert!(part.join().is_ok());
//! }
//! ```

mod from_outside;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::runtime::Handle;
use tokio::sync::oneshot;

use self::from_outside::FromOutside;
use super::Pulse;

pub use from_outside::FROM_OUTSIDE;

/// What goes wrong in a part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The next mark panics, on the thread or the task of the part.
    Panic,
    /// A task falls silent and keeps no worker: its next `while_idle`, `while_asking` or `while_calling` waits, and does
    /// not even look at what it is for. A mark of a task that is in none of the three leaves the fault for them. A thread
    /// has nothing to wait in, so there it is the same as [`Block`](Self::Block).
    Stall,
    /// The next mark blocks its thread. Under a task this keeps a worker of the runtime. Until the test lets go it can be
    /// that nobody drives the timers of that runtime, however many workers it has, so the test waits outside of it.
    Block,
}

impl Pulse {
    /// Puts `fault` into the part that marks this. Its next mark takes it, and none after that. One that no mark has
    /// taken yet makes room for this one, and is never taken.
    ///
    /// The part goes on as if nothing had been as soon as what this gives is dropped, so that no thread of a test that
    /// failed hangs for good. A fault that was not taken until then is gone.
    pub fn put_in(&self, fault: Fault) -> Injected {
        let is_taken = Arc::default();
        let (blocks, blocked) = mpsc::channel();
        let (stalls, stalled) = oneshot::channel();
        let held = Held {
            fault,
            is_taken: Arc::clone(&is_taken),
            blocked,
            stalled,
        };
        *lock(&self.marks.faults.held) = Some(held);
        Injected {
            is_taken,
            _blocks: blocks,
            _stalls: stalls,
        }
    }
}

/// A fault that is in a part, for as long as this is there. The part goes on when it is dropped.
#[derive(Debug)]
#[must_use = "the fault is gone as soon as this is dropped"]
pub struct Injected {
    is_taken: Arc<AtomicBool>,
    // Nothing is ever sent. The part hears that they are gone.
    _blocks: mpsc::Sender<()>,
    _stalls: oneshot::Sender<()>,
}

impl Injected {
    /// Whether the part has come to the fault.
    #[must_use]
    pub fn is_taken(&self) -> bool {
        self.is_taken.load(Ordering::Acquire)
    }
}

/// One fault, as the part has it.
#[derive(Debug)]
struct Held {
    fault: Fault,
    is_taken: Arc<AtomicBool>,
    blocked: mpsc::Receiver<()>,
    stalled: oneshot::Receiver<()>,
}

/// The fault that waits for a mark of one heartbeat.
#[derive(Debug, Default)]
pub(super) struct Faults {
    held: Mutex<Option<Held>>,
    from_outside: FromOutside,
}

/// Nothing panics while this is held.
fn lock(held: &Mutex<Option<Held>>) -> MutexGuard<'_, Option<Held>> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Faults {
    /// Takes the fault, as a mark does.
    #[expect(
        clippy::panic,
        reason = "the test that put the fault in wants the part to panic here, and no build that a site runs has this"
    )]
    pub(super) fn strike(&self) {
        if self.from_outside.strike() {
            panic!("the environment wanted this panic");
        }
        // Whoever is in a runtime can wait in a task.
        let is_a_task = || Handle::try_current().is_ok();
        let Some(held) = self.take(|fault| fault != Fault::Stall || !is_a_task()) else {
            return;
        };
        if held.fault == Fault::Panic {
            panic!("a test wanted this panic");
        }
        let _ = held.blocked.recv();
    }

    /// Takes the fault when it is a stall, and waits until the test lets go.
    pub(super) async fn stall(&self) {
        if let Some(held) = self.take(|fault| fault == Fault::Stall) {
            let _ = held.stalled.await;
        }
    }

    /// The fault, if `can_have` says so of it and the test has not let go before.
    fn take(&self, can_have: impl FnOnce(Fault) -> bool) -> Option<Held> {
        let mut held = lock(&self.held).take_if(|held| can_have(held.fault))?;
        let is_let_go = held.stalled.try_recv() == Err(oneshot::error::TryRecvError::Closed);
        held.is_taken.store(!is_let_go, Ordering::Release);
        (!is_let_go).then_some(held)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::future::pending;
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    use tokio::runtime::Builder;
    use tokio::time::{sleep, timeout};

    use super::*;
    use crate::supervision::Heartbeat;

    const SECOND: Duration = Duration::from_secs(1);

    fn has_marked(pulse: &mut Pulse) -> bool {
        pulse.look(SECOND).is_zero()
    }

    fn until(what: &str, is_so: impl Fn() -> bool) {
        let began = Instant::now();
        while !is_so() {
            assert!(began.elapsed() < 30 * SECOND, "{what}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_panic_comes_once_and_not_at_all_when_the_test_let_go_before() {
        let heartbeat = Heartbeat::default();
        let mut pulse = heartbeat.pulse();
        drop(pulse.put_in(Fault::Panic));
        heartbeat.mark();
        assert!(has_marked(&mut pulse));

        let put_in = pulse.put_in(Fault::Panic);
        let heartbeat = Arc::new(heartbeat);
        let marks = Arc::clone(&heartbeat);
        let died = thread::spawn(move || marks.mark()).join().unwrap_err();
        assert_eq!(
            died.downcast_ref::<&str>(),
            Some(&"a test wanted this panic")
        );
        assert!(put_in.is_taken() && !has_marked(&mut pulse));
        heartbeat.mark();
        assert!(has_marked(&mut pulse));
    }

    /// The runtime has one worker, and another task wants a turn. The test waits outside of it.
    #[test]
    fn a_task_that_stalls_keeps_no_worker_and_one_that_blocks_does() {
        let mut runtime = Builder::new_multi_thread();
        let runtime = runtime.worker_threads(1).enable_time().build().unwrap();
        for (fault, goes_on) in [(Fault::Stall, true), (Fault::Block, false)] {
            let heartbeat = Heartbeat::default();
            let mut pulse = heartbeat.pulse();
            let put_in = pulse.put_in(fault);
            let part = runtime.spawn(async move {
                // This one is in no wait, and leaves a stall for the next one.
                if fault == Fault::Stall {
                    heartbeat.mark();
                }
                heartbeat.while_idle(async {}).await;
            });
            until("it is taken", || put_in.is_taken());
            assert_eq!(has_marked(&mut pulse), fault == Fault::Stall);
            let (tell, told) = mpsc::channel();
            runtime.spawn(async move { tell.send(()) });
            let turn = told.recv_timeout(if goes_on { 30 * SECOND } else { SECOND / 5 });
            assert_eq!(turn.is_ok(), goes_on, "{fault:?}");
            assert!(!part.is_finished() && !has_marked(&mut pulse));
            drop(put_in);
            until("it goes on", || part.is_finished());
            assert!(has_marked(&mut pulse));
        }
    }

    /// What it waits for has come meanwhile, and is there when the test lets go.
    #[tokio::test(start_paused = true)]
    async fn a_stall_also_comes_in_the_middle_of_a_wait_and_loses_nothing_of_it() {
        let heartbeat = Heartbeat::default();
        let mut pulse = heartbeat.pulse();
        let mut waits = Box::pin(heartbeat.while_idle(async {
            sleep(5 * SECOND).await;
            "it came"
        }));
        assert!(timeout(SECOND, &mut waits).await.is_err());
        let put_in = pulse.put_in(Fault::Stall);
        assert!(timeout(60 * SECOND, &mut waits).await.is_err());
        assert!(put_in.is_taken() && has_marked(&mut pulse));
        assert!(timeout(60 * SECOND, &mut waits).await.is_err());
        assert!(!has_marked(&mut pulse));
        drop(put_in);
        assert_eq!(timeout(SECOND, waits).await, Ok("it came"));
        assert!(has_marked(&mut pulse));

        // To be cut off is no end of the test, and the next wait is free.
        let put_in = pulse.put_in(Fault::Stall);
        let cut_off = timeout(SECOND, heartbeat.while_idle(pending::<()>())).await;
        assert!(cut_off.is_err() && put_in.is_taken());
        assert_eq!(heartbeat.while_idle(async { 1 }).await, 1);
    }
}
