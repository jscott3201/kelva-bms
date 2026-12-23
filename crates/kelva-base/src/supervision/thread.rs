//! A thread of the node that lets go of its own panic.

use std::any::Any;
use std::io;
use std::mem::forget;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::thread::{Builder, JoinHandle};

/// A thread that can be dropped at any time, whatever it dies of.
///
/// What a panic carries can be anything. Whoever joins or drops a thread of the standard library drops that too: it can
/// take long, and when it panics, the process can end without a crash record and with no claim released. So this thread
/// catches its own panic, and has [let go](let_go) of what it carried before it ends.
///
/// Dropping this waits for nothing. A thread that has not ended goes on alone.
#[derive(Debug)]
pub struct Thread(JoinHandle<Result<(), Died>>);

/// The thread died of a panic. The panic hook has told its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Died;

impl Thread {
    /// Starts a thread that does `work`. The operating system shows it under `name`.
    ///
    /// # Errors
    ///
    /// When the operating system cannot start it.
    ///
    /// # Panics
    ///
    /// When `name` has a zero byte in it. The names of the node are constants.
    pub fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> io::Result<Self> {
        let contained = || {
            catch_unwind(AssertUnwindSafe(work)).map_err(|carried| {
                let_go(carried);
                Died
            })
        };
        let thread = Builder::new().name(name.to_owned());
        thread.spawn(contained).map(Self)
    }

    /// Whether it has ended, of a panic too. This waits for nothing.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        self.0.is_finished()
    }

    /// Waits for its end, and nobody knows how long that takes.
    ///
    /// # Errors
    ///
    /// [`Died`] when it died of a panic.
    pub fn join(self) -> Result<(), Died> {
        // No panic leaves the thread, so there is nothing here to let go of.
        self.0.join().unwrap_or(Err(Died))
    }
}

/// Drops what a caught panic carried.
///
/// When that panics, what the second panic carries is never dropped: it may panic too, and so on without an end.
pub fn let_go(carried: Box<dyn Any + Send>) {
    if let Err(another) = catch_unwind(AssertUnwindSafe(|| drop(carried))) {
        forget(another);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::panic::panic_any;
    use std::sync::mpsc::{Sender, channel};
    use std::thread::{ThreadId, current, yield_now};

    use super::*;

    /// What a thread dies of here. When it is dropped, it tells on which thread. Then it panics with another one, so many
    /// times.
    struct Carried(Sender<ThreadId>, u32);

    impl Drop for Carried {
        fn drop(&mut self) {
            let _ = self.0.send(current().id());
            if let Some(more) = self.1.checked_sub(1) {
                panic_any(Self(self.0.clone(), more));
            }
        }
    }

    #[test]
    fn what_a_thread_died_of_is_dropped_once_and_on_that_thread_and_not_by_whoever_joins_or_drops_it()
     {
        for (is_joined, more) in [(true, 0), (true, 2), (false, 0), (false, 2)] {
            let (tells, told) = channel();
            let (is, its_id) = channel();
            let work = move || {
                is.send(current().id()).unwrap();
                panic_any(Carried(tells, more));
            };
            let dies = Thread::spawn("dies", work).unwrap();
            if is_joined {
                assert_eq!(dies.join(), Err(Died));
            } else {
                while !dies.has_ended() {
                    yield_now();
                }
                drop(dies);
            }
            let dropped_on: Vec<_> = told.try_iter().collect();
            assert_eq!(dropped_on, [its_id.recv().unwrap()]);
        }
    }

    thread_local! {
        /// The standard library drops this when it is done with everything else of the thread.
        static LAST: RefCell<Option<Sender<()>>> = const { RefCell::new(None) };
    }

    /// The process is there after the thread is gone. Nobody waited for that when it was dropped.
    #[test]
    fn a_thread_that_is_dropped_goes_on_and_ends_no_process_when_it_dies_then() {
        let (lets_go, held) = channel::<()>();
        let (tells, told) = channel();
        let (last, is_gone) = channel();
        let work = move || {
            LAST.set(Some(last));
            let _ = held.recv();
            panic_any(Carried(tells, 2));
        };
        drop(Thread::spawn("dies later", work).unwrap());
        assert_eq!(told.try_iter().count(), 0);
        drop(lets_go);
        assert!(is_gone.recv().is_err());
        assert_eq!(told.try_iter().count(), 1);
    }
}
