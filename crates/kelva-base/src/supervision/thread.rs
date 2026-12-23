//! The thread of a part, for whoever must never wait for it.

use std::any::Any;
use std::mem::forget;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::thread::JoinHandle;

/// A thread that can be dropped whatever it died of.
///
/// A [`JoinHandle`] that is dropped drops what the panic of its thread carried, which can be anything. When that panics
/// too, the standard library ends the process: there is no crash record, and no claim is released. This one
/// [lets go](let_go) of it.
///
/// It cannot do that when it is dropped before its thread has ended: the thread goes on alone, and still ends the process
/// when it dies like that. So keep it until the thread [has ended](Self::has_ended), unless the node stops anyway.
#[derive(Debug)]
pub struct Thread(Option<JoinHandle<()>>);

/// The thread died of a panic. The panic hook has told its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Died;

impl From<JoinHandle<()>> for Thread {
    fn from(handle: JoinHandle<()>) -> Self {
        Self(Some(handle))
    }
}

impl Thread {
    /// Whether it has ended, of a panic too. This waits for nothing.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        self.0.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Waits for its end, and nobody knows how long that takes.
    ///
    /// # Errors
    ///
    /// [`Died`] when it died of a panic.
    pub fn join(mut self) -> Result<(), Died> {
        self.settle()
    }

    fn settle(&mut self) -> Result<(), Died> {
        let ended = self.0.take().map_or(Ok(()), JoinHandle::join);
        ended.map_err(|carried| {
            let_go(carried);
            Died
        })
    }
}

impl Drop for Thread {
    /// Joins a thread that has ended, and no other. All that is left to wait for then is that the destructors of its
    /// thread-local values are done, and no thread of the node has one that waits.
    fn drop(&mut self) {
        if self.has_ended() {
            let _ = self.settle();
        }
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
    use std::panic::panic_any;
    use std::sync::mpsc::{Sender, channel};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;

    /// What a thread dies of here. It tells of its drop, and panics in it.
    struct Panicking(Sender<()>);

    impl Drop for Panicking {
        fn drop(&mut self) {
            let _ = self.0.send(());
            panic!("a test wanted this panic, in what the first one carried");
        }
    }

    /// Without the boundary this process would be gone.
    #[test]
    fn a_thread_that_died_is_joined_or_dropped_though_dropping_what_it_died_of_panics() {
        for is_joined in [true, false] {
            let (tells, told) = channel();
            let died = Thread::from(thread::spawn(|| panic_any(Panicking(tells))));
            if is_joined {
                assert_eq!(died.join(), Err(Died));
            } else {
                let end = Instant::now() + Duration::from_secs(30);
                while !died.has_ended() {
                    assert!(Instant::now() < end, "it does not end");
                    thread::sleep(Duration::from_millis(1));
                }
                drop(died);
            }
            // It was dropped once, and is gone.
            assert_eq!(told.iter().count(), 1);
        }
    }

    #[test]
    fn a_thread_that_goes_on_is_dropped_without_a_wait_for_it() {
        let (lets_go, held) = channel::<()>();
        let (tells, told) = channel();
        let goes_on = Thread::from(thread::spawn(move || {
            let _ = held.recv();
            let _ = tells.send(());
        }));
        assert!(!goes_on.has_ended());
        drop(goes_on);
        assert!(told.try_recv().is_err());
        drop(lets_go);
        assert_eq!(told.recv(), Ok(()));
    }
}
