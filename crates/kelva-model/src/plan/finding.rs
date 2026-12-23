//! Why a draft is not published as it is.

use std::fmt;

use rusqlite::Transaction;

use crate::check::RowFinding;
use crate::draft::filling::Filling;
use crate::draft::{self, Draft, DraftRefused};

/// Something for which a draft is not published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finding {
    /// The draft is [still being filled](crate::draft::filling), or whoever filled it was stopped before it was whole. It
    /// is about no row, and comes before all that are.
    BeingFilled {
        /// How many changes are there.
        here: usize,
        /// What fills it, and how many changes it has when it is whole.
        filling: Filling,
    },
    /// Something is wrong with a row.
    Row(RowFinding),
}

impl Finding {
    /// That of a draft which is not whole yet. A publish asks for it as a plan does.
    pub(super) fn of_filling(
        moment: &Transaction<'_>,
        draft: &Draft,
    ) -> Result<Option<Self>, DraftRefused> {
        let Some(filling) = draft.filling else {
            return Ok(None);
        };
        let (here, _) = draft::size(moment, draft.at.id)?;
        Ok(Some(Self::BeingFilled { here, filling }))
    }

    /// Its one spelling in the store, the API and the exports.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::BeingFilled { .. } => "being_filled",
            Self::Row(finding) => finding.problem.code(),
        }
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BeingFilled { here, filling } => write!(
                f,
                "the draft is still being filled by {}, and {here} of {} changes are here. If nothing fills it any more, \
                 discard it and begin again ({})",
                filling.by,
                filling.changes,
                self.code()
            ),
            Self::Row(finding) => finding.fmt(f),
        }
    }
}
