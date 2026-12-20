//! What the command path has to be told before it starts.

use std::error::Error;
use std::fmt;

use kelva_base::id::PointId;
use kelva_base::store::StoreError;

use super::claim::BootId;
use super::level::LevelTable;
use crate::point::{Accepts, Point};

/// What the command path has to be told before it starts. Nothing of it changes while it runs.
#[derive(Clone, Debug)]
pub struct CommandSettings {
    /// The site's level table. Nothing is written until somebody has confirmed it. What the ledger holds
    /// from before is released all the same.
    pub table: LevelTable,
    /// The points that may be written, and no others. Empty by default at every site.
    ///
    /// The driver has to collect each of them: it knows where a point is only then. A number and a state
    /// need a declared range, because a value is refused by nothing else.
    pub allowed: Vec<Point>,
    /// The run of the boot clock.
    pub boot: Boot,
}

/// Which run of the boot clock this is, and whether the civil clock can be trusted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Boot {
    /// The run.
    pub id: BootId,
    /// Whether the civil clock is known to be right. `false` until something can tell. A claim that is
    /// made while it is not does not outlive this run.
    pub clock_is_trusted: bool,
}

/// Why the command path did not start. Nothing was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartRefused {
    /// The same point is twice on the list of those that may be written.
    AllowedTwice(PointId),
    /// A point on the list is not one that can be written: it holds text, it is disabled, or its range is
    /// missing, empty or not finite.
    NotWritable(PointId),
    /// The ledger could not be opened or read.
    Ledger(LedgerError),
}

impl fmt::Display for StartRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AllowedTwice(point) => write!(f, "the point {point} is allowed twice"),
            Self::NotWritable(point) => write!(f, "the point {point} cannot be written"),
            Self::Ledger(error) => error.fmt(f),
        }
    }
}

impl Error for StartRefused {}

/// Why the ledger could not be read or written to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LedgerError {
    /// The node store itself.
    Store(StoreError),
    /// A row holds something that the node does not write. It is not left out silently, and nothing is put
    /// in its place.
    Unreadable {
        /// The number of the row.
        sequence: i64,
        /// The name of the column.
        column: &'static str,
    },
}

impl fmt::Display for LedgerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => error.fmt(f),
            Self::Unreadable { sequence, column } => {
                write!(
                    f,
                    "the claim {sequence} in the ledger cannot be read: {column}"
                )
            }
        }
    }
}

impl Error for LedgerError {}

impl From<StoreError> for LedgerError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

/// Whether something can be written to `point`, by what is declared of it.
pub(super) fn is_writable(point: &Point) -> bool {
    let takes_some = match &point.accepts {
        Accepts::Number { range, .. } => range.as_ref().is_some_and(|range| {
            range.start().is_finite() && range.end().is_finite() && !range.is_empty()
        }),
        Accepts::Multistate { range } => range.as_ref().is_some_and(|range| !range.is_empty()),
        Accepts::Boolean => true,
        Accepts::Text => false,
    };
    takes_some && point.enabled
}
