//! The boundary of an instance: a panic in what works for one instance ends no thread and no other instance.
//!
//! Whoever does such work does it in [`contain`]. That is the gate, the trackers, making the engine, the frame, reading
//! its outputs and dropping the engine, on a scan thread as on the loader. What the instances share stays outside, and
//! a panic there ends the thread.
//!
//! # An engine is never dropped while a panic unwinds
//!
//! Its drop can panic as well. A second panic that leaves a drop while the first one unwinds ends the process, and
//! nothing catches it. So the work in a boundary only borrows an engine, and [`drop_inside`] drops it afterwards, in a
//! boundary of its own. [`keep`] is for an engine that has only just been made.
//!
//! # The text of a panic
//!
//! It is in the log and nowhere else: the panic hook of the binary writes it before anything is caught. [`Caught`] only
//! says that there was one. What the panic carried is dropped in a boundary as well ([`let_go`]), because it can be
//! anything.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use kelva_base::supervision;

/// Within how long of a first one a second one parks the instance.
const COUNTS_FOR: Duration = Duration::from_secs(60 * 60);

/// There was a panic, and it has been caught.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Caught;

/// Does `work` for one instance. Whoever calls this makes new whatever `work` may have left halfway when it panicked.
pub(crate) fn contain<T>(work: impl FnOnce() -> T) -> Result<T, Caught> {
    catch_unwind(AssertUnwindSafe(work)).map_err(let_go)
}

/// Drops what a caught panic carried, also that of a thread that died of one, as [`supervision::let_go`] does.
pub(crate) fn let_go(carried: Box<dyn Any + Send>) -> Caught {
    supervision::let_go(carried);
    Caught
}

/// Drops `what`, and whatever is in it.
pub(crate) fn drop_inside<T>(what: T) -> Result<(), Caught> {
    contain(move || drop(what))
}

/// Does `work` with `what`, and gives both back. When `work` panics, `what` is dropped first, in a boundary of its own,
/// and then the panic goes on.
pub(crate) fn keep<T, R>(what: T, work: impl FnOnce(&T) -> R) -> (T, R) {
    match catch_unwind(AssertUnwindSafe(|| work(&what))) {
        Ok(done) => (what, done),
        Err(panic) => {
            // One of the two is enough to go on with.
            let _ = drop_inside(what);
            resume_unwind(panic)
        }
    }
}

/// How often one thing went wrong in one instance, as far as that decides what becomes of it: its panics, or the steps of
/// the clock that only its trackers found. Each kind has one of these, and they do not add up. It is in memory only, so a
/// start of the node begins without any.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TwiceInAnHour {
    /// The last one that was a first one.
    first: Option<MonotonicTime>,
}

impl TwiceInAnHour {
    /// Counts one more, at `at` on the boot clock, and gives whether it is a second one.
    ///
    /// The hour begins with the first of the two. One exactly an hour after it, or later, is a first one again.
    pub(crate) fn is_second(&mut self, at: MonotonicTime) -> bool {
        // The boot clock never goes back. If it did, this one would count.
        let since = |first| at.checked_duration_since(first).unwrap_or_default();
        let is_second = self.first.is_some_and(|first| since(first) < COUNTS_FOR);
        if !is_second {
            self.first = Some(at);
        }
        is_second
    }
}

#[cfg(test)]
mod tests;
