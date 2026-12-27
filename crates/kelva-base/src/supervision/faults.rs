//! Faults that a test puts into a part of the node, so that a supervisor has something to see.
//!
//! Whoever holds the [`Pulse`] of a part can put one in, so a test reaches every part of a node that runs, and no part
//! knows of it. The part takes the fault where it marks its [heartbeat](super::Heartbeat). That a part ends by itself is
//! none of these: no mark can make it return.
//!
//! # A part that has no pulse yet
//!
//! A part that is started again has another heartbeat, and a node that runs gives its pulses to nobody. So a test can
//! [name the part](put_into) as well. Whichever heartbeat [of that part](super::Heartbeat::of) marks next takes the fault. A
//! test that runs the node as a process of its own names the part in the [environment](FROM_OUTSIDE).
//!
//! All of these are in one list, which the process has once. Two tests in one process that name the same part can take the
//! faults of each other, so each of them needs a process of its own, as nextest gives it, or a name of its own.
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
mod named;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::runtime::Handle;
use tokio::sync::oneshot;

use self::named::Way;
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
        let (held, injected) = Held::of(fault);
        *lock(&self.marks.faults.held) = Some(held);
        injected
    }
}

/// Puts `fault` into the part with this code. The next mark of any heartbeat [of that part](super::Heartbeat::of) takes it,
/// also of one that is not made yet, and none after that.
///
/// There can be several. Those for one part are taken in the order in which they were put in, each by a mark of its own. What
/// this gives is the same as that of [`put_in`](Pulse::put_in).
pub fn put_into(part: &str, fault: Fault) -> Injected {
    let (held, injected) = Held::of(fault);
    named::add(part, Way::Held(held));
    injected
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

impl Held {
    fn of(fault: Fault) -> (Self, Injected) {
        let is_taken = Arc::default();
        let (blocks, blocked) = mpsc::channel();
        let (stalls, stalled) = oneshot::channel();
        let held = Self {
            fault,
            is_taken: Arc::clone(&is_taken),
            blocked,
            stalled,
        };
        let injected = Injected {
            is_taken,
            _blocks: blocks,
            _stalls: stalls,
        };
        (held, injected)
    }

    /// Whether the test still wants it.
    fn is_wanted(&self) -> bool {
        self.blocked.try_recv() != Err(mpsc::TryRecvError::Disconnected)
    }
}

/// The faults that a mark of one heartbeat can take.
#[derive(Debug, Default)]
pub(super) struct Faults {
    /// The part that marks it, if somebody has said so.
    part: Option<&'static str>,
    /// The one that is for this heartbeat alone.
    held: Mutex<Option<Held>>,
}

/// Nothing panics while this is held.
fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Faults {
    /// Those of a heartbeat of this part.
    pub(super) fn of(part: &'static str) -> Self {
        named::reads_the_environment();
        Self {
            part: Some(part),
            ..Self::default()
        }
    }

    /// Takes the fault, as a mark does.
    #[expect(
        clippy::panic,
        reason = "the test that put the fault in wants the part to panic here, and no build that a site runs has this"
    )]
    pub(super) fn strike(&self) {
        // Whoever is in a runtime can wait in a task.
        let is_a_task = || Handle::try_current().is_ok();
        match self.take(|fault| fault != Fault::Stall || !is_a_task()) {
            None => {}
            Some(Way::Held(held)) if held.fault == Fault::Panic => {
                panic!("a test wanted this panic")
            }
            Some(Way::Held(held)) => {
                let _ = held.blocked.recv();
            }
            Some(Way::FromOutside(wanted)) => wanted.strike(),
        }
    }

    /// Takes the fault when it is a stall, and waits until the test lets go.
    pub(super) async fn stall(&self) {
        if let Some(Way::Held(held)) = self.take(|fault| fault == Fault::Stall) {
            let _ = held.stalled.await;
        }
    }

    /// The fault, if `can_have` says so of it and the test has not let go before. Those of the part come after the one of
    /// this heartbeat.
    fn take(&self, can_have: impl Fn(Fault) -> bool) -> Option<Way> {
        let own = lock(&self.held).take_if(|held| can_have(held.fault));
        if let Some(held) = own.filter(Held::is_wanted) {
            held.is_taken.store(true, Ordering::Release);
            return Some(Way::Held(held));
        }
        named::take(self.part?, can_have)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::fs;
    use std::future::pending;
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    use tokio::runtime::Builder;
    use tokio::time::{sleep, timeout};

    use super::from_outside::Wanted;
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

    /// Whether the part that marks this panics at its next mark.
    fn dies(heartbeat: Heartbeat) -> bool {
        thread::spawn(move || heartbeat.mark()).join().is_err()
    }

    /// No other test has parts with these names.
    #[test]
    fn a_fault_for_a_part_hits_that_part_whichever_marks_first_and_the_next_one_hits_its_next_start()
     {
        for order in [["a_part", "another"], ["another", "a_part"]] {
            let running = order.map(Heartbeat::of);
            let faults = ["a_part", "another", "a_part"].map(|part| put_into(part, Fault::Panic));
            let taken = || faults.each_ref().map(Injected::is_taken);
            for part in [Heartbeat::of("a_third"), Heartbeat::default()] {
                assert!(!dies(part));
            }
            assert_eq!(taken(), [false; 3]);
            let [first, second] = running.map(dies);
            assert!(first && second);
            assert_eq!(taken(), [true, true, false]);
            assert!(!dies(Heartbeat::of("another")));
            assert!(dies(Heartbeat::of("a_part")));
            assert_eq!(taken(), [true; 3]);
            assert!(!dies(Heartbeat::of("a_part")));
        }
    }

    #[test]
    fn a_fault_that_the_test_let_go_is_taken_by_nobody_and_hides_none_behind_it() {
        let faults = [Fault::Block, Fault::Block, Fault::Panic];
        let [first, second, last] = faults.map(|fault| put_into("a_part_let_go", fault));
        drop((first, second));
        assert!(dies(Heartbeat::of("a_part_let_go")));
        assert!(last.is_taken());
    }

    /// A stall for a part is for the waits of a task as well.
    #[tokio::test(start_paused = true)]
    async fn a_task_stalls_by_the_name_of_its_part_until_the_test_lets_go() {
        let heartbeat = Heartbeat::of("a_task");
        let put_in = put_into("a_task", Fault::Stall);
        heartbeat.mark();
        assert!(!put_in.is_taken());
        let mut waits = Box::pin(heartbeat.while_idle(async { "it came" }));
        assert!(timeout(60 * SECOND, &mut waits).await.is_err());
        assert!(put_in.is_taken());
        drop(put_in);
        assert_eq!(timeout(SECOND, waits).await, Ok("it came"));
    }

    /// The lines are in the list as those of the environment are, and each has a file of its own.
    #[test]
    fn a_file_says_when_the_fault_of_its_own_part_is_due_and_says_so_again_for_the_next_start() {
        let parts = ["a_part_by_file", "another_by_file"];
        let files = parts.map(|part| {
            let name = format!("kelva-{part}-{}", std::process::id());
            std::env::temp_dir().join(name)
        });
        for (part, file) in parts.iter().zip(&files) {
            let (part, wanted) = Wanted::read(&format!("{part} panic {}", file.display()));
            named::add(&part, Way::FromOutside(Arc::new(wanted)));
        }
        // One that a killed test of an earlier process with this number left behind.
        files.iter().for_each(|file| drop(fs::remove_file(file)));
        let die = || parts.map(|part| dies(Heartbeat::of(part)));
        assert_eq!(die(), [false, false]);
        for (at, file) in [1, 0, 0].map(|at| (at, &files[at])) {
            fs::write(file, "").unwrap();
            assert_eq!(die(), [at == 0, at == 1]);
            assert!(!file.exists());
            assert_eq!(die(), [false, false]);
        }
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
