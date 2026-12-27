//! The one [`Watch`] in the hands of several threads: the supervisor has it look once a second, and each scan thread once
//! more, between its last frame and its captures.
//!
//! # Nobody waits for a scan thread
//!
//! The watch has a lock of its own, and the supervisor only tries it. While a scan thread has it, the supervisor passes the
//! clock over, and goes on with the parts and with the stop. So a look that hangs on a scan thread costs what that thread
//! would have captured. Neither the release of the claims nor the thread of the supervisor waits for it.
//!
//! A scan thread does wait for the lock. The supervisor has it for one look, which waits for nothing, and the limit of the
//! step of the scan threads ends every wait of theirs. With several of them one looks after the other, so one that hangs
//! keeps those after it from looking. They capture nothing then, because nobody knows whether time was lost before their
//! last frames. The node has one scan thread.
//!
//! # Whether the clock is trusted meanwhile
//!
//! The [answer](kelva_base::clock::trust::ClockTrust) that was told last holds. It has a lock of its own, so whoever asks
//! gets it at once. No look that came to its end has found anything else. One that hangs or has panicked may have found that
//! the clock was set. Then what is stored in the rest of that stop, which is minutes, can say that the clock is trusted
//! when it is not.
//!
//! # Who tells of what a scan thread has found
//!
//! That thread does, in the same look: it tells whoever asks for the trust, whoever listens for lost time, and the log. A
//! step is found once, because each look goes on from the one before, whichever thread that was on. Nobody can look before
//! it is told of, because the lock is held for both. Only the entries belong to the supervisor. They wait in the watch for its
//! next look, and the one at the end of the stop is the last that takes them.
//!
//! # After a panic
//!
//! Nobody knows whether that look had found a step of which it told nobody. So the lock stays poisoned, and nobody looks any
//! more in this process: a scan thread captures nothing, and the supervisor passes the clock over. It never runs into the
//! same panic itself. For the next process it is as after a kill: it goes on from what the journal has.

use std::sync::{Arc, Mutex};

use super::Watch;

/// The watch, for the supervisor and for the scan threads. Each clone is the same one.
#[derive(Clone)]
pub(in crate::node) struct SharedWatch(Arc<Mutex<Watch>>);

impl SharedWatch {
    pub(in crate::node) fn of(watch: Watch) -> Self {
        Self(Arc::new(Mutex::new(watch)))
    }

    /// Does `work` with the watch, for the supervisor. It waits for nobody: `None` when somebody else has the watch, and when
    /// a look has panicked.
    pub(in crate::node) fn try_with<T>(&self, work: impl FnOnce(&mut Watch) -> T) -> Option<T> {
        let mut watch = self.0.try_lock().ok()?;
        Some(work(&mut watch))
    }

    /// Looks once, for a scan thread that runs no frame any more. False when a look has panicked, because nobody looks after
    /// that.
    pub(in crate::node) fn look_after_the_frames(&self) -> bool {
        let watch = self.0.lock();
        watch.map(|mut it| it.look_after_the_frames()).is_ok()
    }
}
