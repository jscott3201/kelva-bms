//! The other open drafts that change a row of a plan.
//!
//! The changes of a draft have no index by their row, because the lock of the store would be held longer for every call
//! that adds some. So this reads through the changes of the other drafts, and only a [plan](super::plan_of) does so, which
//! holds no lock. How much it reads has a bound, and the plan says what it left out.

use std::collections::BTreeSet;
use std::fmt;

use kelva_base::id::DraftId;
use rusqlite::Transaction;

use super::PlannedRow;
use crate::check::Listed;
use crate::draft::{self, DraftRefused, MOST_IN_A_DRAFT};
use crate::rows::RowId;

/// The most open drafts that are looked through for one plan. They are the newest ones.
pub const MOST_DRAFTS: usize = 1_000;

/// The most changes that are looked through for one plan, in all those drafts together: those of five full ones.
pub const MOST_CHANGES: usize = 5 * MOST_IN_A_DRAFT;

/// The other open drafts that change a row which the plan changes. They block nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OtherDrafts {
    /// Those that were found, the newest first.
    pub drafts: Listed<OtherDraft>,
    /// How many open drafts nobody has looked through, because there are more than [`MOST_DRAFTS`] or they have more than
    /// [`MOST_CHANGES`]. They can change one of the rows as well.
    pub not_looked_through: usize,
}

/// Another open draft that changes a row of the plan. Its debug form does not show the title.
#[derive(Clone, PartialEq, Eq)]
pub struct OtherDraft {
    /// Its id.
    pub draft: DraftId,
    /// Its title. `None` when nobody can read the draft: it is altered, or its index has lost it and it is not found by its
    /// id. Nobody else has to wait for that.
    pub title: Option<String>,
    /// The rows that both change.
    pub rows: Listed<RowId>,
}

/// Without the title, because this goes into the log.
impl fmt::Debug for OtherDraft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OtherDraft")
            .field("draft", &self.draft)
            .field("rows", &self.rows)
            .finish_non_exhaustive()
    }
}

/// Those that change one of `rows`, which are the rows of the plan of `draft`.
pub(super) fn find(
    moment: &Transaction<'_>,
    draft: DraftId,
    rows: &[PlannedRow],
) -> Result<OtherDrafts, DraftRefused> {
    let mut found = OtherDrafts::default();
    if rows.is_empty() {
        return Ok(found);
    }
    // They are in this order already.
    let names = rows.iter().map(|it| (&*it.row.record, &*it.row.key));
    let names: Vec<_> = names.collect();
    let (newest, count) = draft::other_open(moment, draft, MOST_DRAFTS)?;
    found.not_looked_through = count;
    let mut left = MOST_CHANGES;
    for other in newest {
        let mut shared = BTreeSet::new();
        // One more than there may be, to know that there is one.
        let looked_at = draft::numbers_and_rows(moment, other, left + 1, |_, row| {
            shared.extend(row.and_then(|row| names.binary_search(&row).ok()));
        })?;
        let Some(rest) = left.checked_sub(looked_at) else {
            break;
        };
        left = rest;
        found.not_looked_through -= 1;
        if shared.is_empty() {
            continue;
        }
        let title = match draft::read(moment, other) {
            Ok(other) => Some(other.title),
            Err(DraftRefused::Altered(_) | DraftRefused::NoSuchDraft(_)) => None,
            Err(refused) => return Err(refused),
        };
        let mut both = Listed::default();
        both.extend(shared.into_iter().map(|at| rows[at].row.clone()));
        found.drafts.extend([OtherDraft {
            draft: other,
            title,
            rows: both,
        }]);
    }
    Ok(found)
}
