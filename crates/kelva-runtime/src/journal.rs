//! What the [journal](kelva_base::journal) says of the runtime. The kinds and what they say are here.
//!
//! `kelva-node` writes the entries of the scan threads, because none of those waits for the store, and the one of the
//! [snapshots](crate::snapshot) that a start refuses. The entry of a [record](crate::record) is stored in the same change as
//! the record.

use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use kelva_base::journal::journal_kinds;
use serde::Serialize;

use crate::scan::{Overran, Stage};

journal_kinds! {
    BindingStored = "runtime.binding.stored";
    ProgramStored<'_> = "runtime.program.stored";
    ScanOverran = "runtime.scan.overran";
    SnapshotsRefused = "runtime.snapshots.refused";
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

/// The start found snapshots of fault rules that another version of the engine stored at the stop before it. No version goes on
/// from what another one wrote, so these rules start fresh. A start that finds none has no such entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct SnapshotsRefused {
    /// The version of the engine that wrote them.
    pub engine_version: String,
    /// How many there are, one for each fault rule on a piece of equipment.
    pub snapshots: u64,
}

/// The node has a new revision of a program. The entry is about the program. The same source a second time has none, and
/// neither has a card, a vector file or a content id that comes later for the same source.
#[derive(Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub(crate) struct ProgramStored<'a> {
    /// The id of the bundle of the library that it came from.
    pub(crate) bundle_id: &'a str,
    /// The digest of the card that came with it.
    pub(crate) card: String,
    /// What the engine calls it. That can have another meaning in another version of the engine.
    pub(crate) content_id: &'a str,
    /// The version of that engine.
    pub(crate) engine_version: &'a str,
    /// What the program is.
    pub(crate) kind: &'static str,
    /// The SHA-256 of its CXF source, which names the revision for good.
    pub(crate) program_key: String,
    /// The digest of the vector file that came with it.
    pub(crate) vectors: String,
}

/// The node has a new binding of a program to a piece of equipment. The entry is about the binding, and it also names the
/// program and the equipment. A start of the node that finds nothing new has none.
#[derive(Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub(crate) struct BindingStored {
    /// The digest of everything that the record of the binding says.
    pub(crate) digest: String,
    /// The equipment that the program is about.
    pub(crate) equipment: String,
    /// The digest of the node file, when the binding is from there. It is null when a person saved it.
    pub(crate) node_file: Option<String>,
    /// Whether it was saved because the newest binding before it could not be read. It can say the same as that one then.
    pub(crate) previous_unreadable: bool,
    /// The SHA-256 of the CXF source of the program, which names its revision for good.
    pub(crate) program_key: String,
}
