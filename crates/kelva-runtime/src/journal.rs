//! What the node writes into its [journal](kelva_base::journal) of the runtime. The kinds and what they say are here,
//! and `kelva-node` writes the entries, because no scan thread waits for the store.

use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use kelva_base::journal::journal_kinds;
use serde::Serialize;

use crate::scan::{Overran, Stage};

journal_kinds! {
    ScanOverran = "runtime.scan.overran";
}

/// A scan thread lost frames, because it was at work for so long that the next frame of a rule was due before the last
/// one had begun. It tells of one run of such losses, or of several when they came within a minute.
///
/// A run ends when the thread has caught up. One that lasts for more than a minute is told of then, and again at its end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct ScanOverran {
    /// The name of the thread.
    pub thread: String,
    /// How far the newest of the runs has come.
    pub run: Stage,
    /// How many runs the entry tells of. One that the entry before this one says goes on is counted here again. So are the
    /// runs of an entry that counts as refused and was stored after all.
    pub runs: u64,
    /// How many frames were lost in these runs that no entry before this one is known to have.
    ///
    /// Nobody may know whether an entry was stored, and then it counts as refused. If it was stored after all, the next
    /// one of the thread has its frames again. So the frames of all entries can add up to more than were lost, and never
    /// to fewer because of it.
    pub frames: u64,
    /// The longest time that a frame has waited for the thread in all of these runs, in milliseconds.
    pub longest_delay_ms: u64,
    /// How long before this entry the first loss of the first run was seen, in milliseconds.
    pub first_loss_ms_ago: u64,
}

impl ScanOverran {
    /// The entry for `overran` of the thread with this name. It is one of `at`, on the clock of the thread.
    #[must_use]
    pub fn of(thread: String, overran: &Overran, at: MonotonicTime) -> Self {
        let ms = |time: Duration| u64::try_from(time.as_millis()).unwrap_or(u64::MAX);
        let since = at.checked_duration_since(overran.began);
        Self {
            thread,
            run: overran.run,
            runs: overran.runs,
            frames: overran.frames,
            longest_delay_ms: ms(overran.longest_delay),
            first_loss_ms_ago: ms(since.unwrap_or_default()),
        }
    }
}
