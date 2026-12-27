//! What a start says in the log about the head, once each step is done.
//!
//! | What | Level | Lines of one start |
//! | --- | --- | --- |
//! | A row that the node file has changed | INFO | one for each of 100 rows, and one that counts the rest; one alone for the first revision |
//! | Which site revision the node runs by, and whose that is | INFO, and WARN when nobody can say whose | one with every start |
//! | The time zone of the node file is not used | WARN | one |
//! | Altered drafts stay in the store | WARN | one |
//! | The record of what feeds the rule names this start's file for somebody else | WARN | one for each of two causes |
//!
//! A change is what the file was edited for, and the site revision has all of it, so nobody has to look at it. A start that is
//! killed right after the publication has told none of it, and nobody tells it later. So each start says which revision it
//! runs by. An ignored zone and altered drafts are for a person: the site runs by another zone than the file says, or the
//! store is not as the node left it. The first comes back until the two zones are the same, and the second one with every
//! start.
//!
//! **No line names a person,** neither by a name nor by a reason: the words of a change
//! [leave them out](Difference::in_words). And every text is a field in quotation marks, so nothing that stands in the store
//! ends a line or looks like another field.
//!
//! The design is the logging note, `docs/design/logging.md` (AIO-796). The register of events that it describes is not there
//! yet (AIO-798).

use std::collections::BTreeMap;

use kelva_model::draft::AllDiscarded;
use kelva_model::revision::{ChangedBy, Digests, LastChange};
use kelva_model::rows::{Difference, RowId};
use tracing::field::display;
use tracing::{info, warn};

use super::asking::{ALTERED, ZoneStays};
use super::{NobodySays, SaidByTheHead};
use crate::configuration::IgnoredZone;

/// The site revision that a start has published, with what it has changed. Only a publication gives one, so the log can say
/// of nothing that it has changed when it has not.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use = "the log does not say yet what has changed"]
pub struct Published {
    revision: Digests,
    changes: Vec<String>,
}

impl Published {
    pub(super) fn of(revision: Digests, difference: &Difference) -> Self {
        Self {
            revision,
            changes: difference.in_words(),
        }
    }

    /// The digests of the new head.
    #[must_use]
    pub const fn revision(&self) -> &Digests {
        &self.revision
    }

    /// Says in the log what has changed.
    pub fn tell(&self) {
        let revision = self.revision.revision();
        for change in &self.changes {
            let change = change.as_str();
            info!(revision, change, "the node file has changed the site");
        }
    }
}

/// Says in the log which site revision the node runs by and whose it is. For the node file that is the digest of its bytes, so
/// a person can find the file among those that they have kept. Nobody else is named.
//
// Not that the node runs by it: whoever waits for the line `the node runs` would take this one for it.
pub fn tell_head(said: &SaidByTheHead) {
    let revision = said.head().revision();
    let (published_by, file) = match said.published_by() {
        ChangedBy::NodeFile(file) => ("the node file", Some(display(file))),
        ChangedBy::SomebodyElse => ("somebody else", None),
        ChangedBy::NobodyCanSay => {
            return warn!(
                revision,
                "this site revision is in force, and nobody can say who has published it, because the record of that is \
                 not as the node has stored it; the site is what the revision says all the same, so put back no copy of the \
                 store; if nobody has changed the store by hand, look for errors of the disk in the log of the operating system"
            );
        }
    };
    info!(
        revision,
        published_by, file, "this site revision is in force"
    );
}

/// What it means that the time zone of the node file is not used, and what a person does about it.
const ZONE_STAYS: &str = "the site keeps its time zone, and the one of the node file is not used; if that of the site is right, take \
     `time_zone` out of the file";

/// Says in the log that the time zone of the node file is not used, and why. `changed` is what
/// [`who_set_the_zone`](super::who_set_the_zone) has said. Whoever has just corrected the key learns from it whether the next
/// start can take it.
pub fn tell_ignored_zone(ignored: &IgnoredZone, changed: &Result<Option<LastChange>, NobodySays>) {
    let (of_the_file, of_the_site) = (ignored.of_the_file.as_str(), ignored.of_the_site.as_str());
    let why = why_ignored(changed);
    warn!(of_the_file, of_the_site, why, "{ZONE_STAYS}");
}

/// The same in one line, for whoever asks before a start.
#[must_use]
pub fn ignored_zone_in_words(
    ignored: &IgnoredZone,
    changed: &Result<Option<LastChange>, NobodySays>,
) -> String {
    let (of_the_file, of_the_site) = (ignored.of_the_file.as_str(), ignored.of_the_site.as_str());
    let why = why_ignored(changed);
    format!("{ZONE_STAYS}. The file names {of_the_file:?} and the site has {of_the_site:?}: {why}")
}

fn why_ignored(changed: &Result<Option<LastChange>, NobodySays>) -> String {
    match ZoneStays::of(changed) {
        Some(why @ ZoneStays::NoAnswer(_)) => format!("{why}. The next start asks again"),
        Some(why) => why.to_string(),
        None => "nobody can say who has set that of the site".to_owned(),
    }
}

/// Says in the log that open drafts of the node file could not be [discarded](super::Cleared::of), when there are any.
///
/// Nothing runs worse because of one: nobody can add to it or publish it, and each start fills a new one. Only more than
/// [so many](kelva_model::draft::MOST_OPEN_OF_A_SERVICE) of them refuse a start. So nobody has to do anything about them, and
/// least of all to put back a copy of the store. What has altered them is another matter.
pub fn tell_altered_drafts(all: AllDiscarded) {
    let drafts = all.altered;
    if drafts > 0 {
        warn!(
            drafts,
            "open drafts of the node file are not as the node has stored them, so they stay; the node uses nothing of them \
             and runs as it does without them, so do nothing about them and put back no copy of the store; if nobody has \
             changed the store by hand, look for errors of the disk in the log of the operating system"
        );
    }
}

/// Says in the log for how many rows of the rule and its inputs the node file of this start stands in the record for somebody
/// else, and why. `decided` is what [`who_decided`](super::SaidByTheHead::who_decided) has said.
pub fn tell_who_decided(decided: &Result<Option<BTreeMap<RowId, LastChange>>, NobodySays>) {
    let tell = |rows: Option<usize>, why: &str| {
        warn!(
            rows,
            why,
            "the store gets the node file of this start as the one that has decided what feeds the fault rule; the rule runs \
             by it all the same, so nobody has to do anything"
        );
    };
    let decided = match decided {
        Ok(None) => return,
        Ok(Some(decided)) => decided,
        Err(why) => return tell(None, &format!("nobody can say who has: {why}")),
    };
    let nobody = format!("nobody can say who has, because {ALTERED}");
    for (by, why) in [
        (
            ChangedBy::SomebodyElse,
            "somebody else has, and the node file says the same",
        ),
        (ChangedBy::NobodyCanSay, &nobody),
    ] {
        let rows = decided.values().filter(|last| last.by == by).count();
        if rows > 0 {
            tell(Some(rows), why);
        }
    }
}
