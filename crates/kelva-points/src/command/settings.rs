//! What the command path has to be told before it starts.

use std::error::Error;
use std::fmt;

use kelva_base::clock::BootId;
use kelva_base::clock::trust::ClockTrust;
use kelva_base::id::PointId;
use kelva_base::store::StoreError;

use super::level::LevelTable;
use crate::point::Point;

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

/// Which run of the boot clock this is, and what says whether the civil clock can be trusted.
#[derive(Clone, Debug)]
pub struct Boot {
    /// The run.
    pub id: BootId,
    /// Asked at each act that hangs on it. A claim that is made while the civil clock is not trusted does not outlive
    /// this run. While it [waits](kelva_base::clock::trust::BootWait) for the clock, no claim from an earlier run ends for
    /// the sake of time, but for ten minutes at most.
    pub clock: ClockTrust,
}

/// Why the command path did not start. Nothing was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartRefused {
    /// The same point is twice on the list of those that may be written.
    AllowedTwice(PointId),
    /// A point on the list is not one that can be written: it holds text, it is disabled, or its range is
    /// missing, empty or not finite.
    NotWritable(PointId),
    /// The ledger could not be opened or read as a whole. One claim that cannot be read is no reason.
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
    /// A row holds something that the node does not write, and nobody has altered the table. It is not left out
    /// silently, and nothing is put in its place.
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
