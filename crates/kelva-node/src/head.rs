//! The head of the site at a start: what a start reads of it, and how it makes the head say what the node file does.
//!
//! These are the steps of a start on its store, as functions. The [start of the node](crate::node) takes them in this order:
//!
//! 1. [`read`] reads the whole head. It writes nothing.
//! 2. [`who_set_the_zone`] asks who has set the time zone of the site, when that decides anything. The start waits for the
//!    answer for [so long](LONGEST_QUESTION) and no longer.
//! 3. [`work_out`] works out the rows that the head is to have, or refuses with everything that is in the way. Nothing is
//!    stored yet, and only now the start is counted.
//! 4. [`Cleared::of`] discards every open draft that an earlier start has left, also when nothing differs.
//! 5. [`Cleared::fill`] puts the difference into a new draft. When nothing differs there is none, and the start publishes
//!    nothing.
//! 6. [`WholeDraft::publish`] publishes that draft, when it still is what was worked out.
//! 7. [`SaidByTheHead`] reads the head once more and makes [`RunsBy`], by which every part of the node runs.
//!
//! None of them says anything in the log. [`Published::tell`], [`tell_head`], [`tell_ignored_zone`],
//! [`tell_altered_drafts`] and [`tell_who_decided`] do that, after the step.
//!
//! The first three only read, so they take a [look](kelva_base::store::Look) at a store as well as one that is open to write.
//! That is how somebody can [know before a start](crate::look_ahead) what it would do.
//!
//! Each step that writes takes what the one before it gives, so none can be left out. Each fits into the time that a start
//! has for one step at the disk.
//!
//! # A start that is cut off
//!
//! The next start finishes what this one has begun, wherever it ended, and nobody has to do anything:
//!
//! | It ends after | The store has | The next start |
//! | --- | --- | --- |
//! | the opening of the draft | an open draft with a mark | discards it, and does all of it again |
//! | the last call of the filling | a whole open draft | the same |
//! | the publication | the new head | finds no difference and publishes nothing |
//!
//! Each of these is one change of the store, and nothing can end in the middle of one.
//!
//! # What is refused only after the count
//!
//! What the rows say is known before that. Left are the store itself, somebody else who changes it while the node starts,
//! more [open drafts](MOST_OPEN_OF_A_SERVICE) of the node file than there may be, a head that would be
//! [too large](kelva_model::load::HEAVIEST_HEAD), and a part that is named under a
//! [number above that of the head](revision::NotPublished::NamedLater) or in a section that is
//! [empty in the head](revision::Part::EmptySection). A start leaves one draft at most, a node file has 256 points at most,
//! and every revision is stored with its parts, so the last four come only of a store that somebody has changed. In all of
//! these `--check` accepts the file, and the start is counted and then refused.
//!
//! The design is the configuration and identity note, `docs/design/configuration-identity.md` (AIO-17), "The node settings
//! file is kept small" and "How a running node takes a change".

mod asking;
mod publishing;
mod refused;
mod runs_by;
mod telling;

use kelva_base::journal::{SHAPE, SUBJECT_SHAPE};
use kelva_base::store::{ReadTables, Shape};
use kelva_model::draft;
#[cfg(doc)]
use kelva_model::draft::MOST_OPEN_OF_A_SERVICE;
use kelva_model::revision::{self, LastChange};
use kelva_model::rows::HeadRows;
use kelva_model::section::Section;

use crate::configuration::{At, Configuration, Wanted, time_zone_row};

pub use self::asking::{LONGEST_QUESTION, NobodySays, ZoneStays, who_changed, who_set_the_zone};
pub(crate) use self::publishing::LONGEST_WAIT;
pub use self::publishing::{Cleared, NodeFile, WholeDraft};
pub use self::refused::NoHead;
pub(crate) use self::refused::{of_the_journal, of_the_store};
pub use self::runs_by::{RunsBy, SaidByTheHead, ToRun};
pub use self::telling::{
    Published, ignored_zone_in_words, tell_altered_drafts, tell_head, tell_ignored_zone,
    tell_who_decided,
};

/// The tables that the steps use: those of the site revisions and of the drafts, and two of the journal. A start makes the
/// ones that are missing before the first step.
pub const TABLES: [Shape; 7] = {
    let ([parts, changed_parts, revisions], [drafts, changes]) = (revision::SHAPES, draft::SHAPES);
    [
        parts,
        changed_parts,
        revisions,
        drafts,
        changes,
        SHAPE,
        SUBJECT_SHAPE,
    ]
};

/// The whole head, or a site without one.
///
/// This is the one place that says which sections a start reads, and it is every one. A row of a section that was not read
/// is noticed by nobody: a time zone that a person has set would count as none, and the site would run in UTC.
///
/// # Errors
///
/// [`NoHead::NotRead`], also when the damage is in a section of which no part of the node runs: nothing can be published on
/// such a head.
pub fn read(store: &impl ReadTables) -> Result<HeadRows, NoHead> {
    let head = store.read_tables(&TABLES, |moment| HeadRows::read(moment, &Section::ALL));
    head.map_err(NoHead::NotRead)
}

/// What the head is to be, by the node file and by what [`who_set_the_zone`] has said of this head.
///
/// # Errors
///
/// [`NoHead::NoZone`], and [`NoHead::NotWanted`] for anything else that is in the way.
pub fn work_out(
    file: &Configuration,
    head: HeadRows,
    zone_set: &Result<Option<LastChange>, NobodySays>,
) -> Result<Wanted, NoHead> {
    let last_change = zone_set.as_ref().ok().copied().flatten();
    Wanted::of(file, head, last_change).map_err(|why| {
        let zone = time_zone_row();
        let mut findings = why.rows.iter().flat_map(|it| &it.findings);
        let is_in_the_way =
            findings.any(|it| matches!(&it.place, At::Row(place) if place.row == zone));
        if is_in_the_way && file.site().time_zone().is_none() {
            return NoHead::NoZone(why);
        }
        let zone_stays = is_in_the_way.then(|| ZoneStays::of(zone_set)).flatten();
        NoHead::NotWanted { why, zone_stays }
    })
}
