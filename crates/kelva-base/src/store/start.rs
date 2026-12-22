//! The start counter: which start of the node a record belongs to.
//!
//! The node [raises](raise) it once at each start, before anything uses the number, and nobody else does. So of
//! two records of one store with different numbers the one with the higher number is the later one, whatever the
//! wall clock said. It is not the operating system's boot id, by which times on the boot clock are compared: a node can
//! start many times in one boot.
//!
//! The table is `base_start`, an append-only log with a row for each start that was counted. A row holds its
//! number and nothing else. When a start was and what it ran is in its entry in the [node journal](crate::journal),
//! which the node writes in the same change.
//!
//! # When a number comes again
//!
//! The store is all that remembers the numbers. So there are two limits:
//!
//! - A store that was restored from a copy goes on from the number of the copy. The original and the copy can give
//!   the same number to two starts.
//! - When somebody deletes the rows and also what SQLite keeps of their numbers, it begins at 1. While one of the
//!   two is there, it goes on from that.
//!
//! # A number is good once its change is stored
//!
//! When the [change](super::Writer::change) that raised the counter was not stored, or nobody knows whether it
//! was, the number may be given again at the next start. So a node does not run with it.

use std::error::Error;
use std::fmt;

use rusqlite::Transaction;

use super::{Shape, StoreError};

/// The table of the start counter.
pub const SHAPE: Shape = Shape {
    name: "base_start",
    table: TABLE,
    indexes: &[],
};

/// With `AUTOINCREMENT` SQLite also keeps the highest number that the table ever had, in a table of its own.
const TABLE: &str = "\
CREATE TABLE base_start (
    start INTEGER PRIMARY KEY AUTOINCREMENT CHECK (start > 0)
) STRICT";

/// The highest number that was ever given, and 0 when none was. Each of the two places makes up for a row that
/// somebody deleted in the other. An error about the column has its name, which would be all of this without one.
const LAST: &str = "\
SELECT max(
    ifnull((SELECT max(start) FROM base_start), 0),
    ifnull((SELECT max(seq) FROM sqlite_sequence WHERE name = 'base_start'), 0)
) AS last_start";

/// Counts one more start inside `change`, and gives its number: 1 for the first, and then always a higher one
/// than this store [remembers](self#when-a-number-comes-again).
///
/// The writer of the change has the table of [`SHAPE`]. What else belongs to the start can be written in the
/// same change. Use the number for nothing outside of it until the change is
/// [stored](super::Writer::change).
///
/// # Errors
///
/// [`NotRaised`]. The change is to be given up then.
pub fn raise(change: &Transaction<'_>) -> Result<u64, NotRaised> {
    let last = change.query_row(LAST, [], |row| row.get::<_, i64>(0));
    let last = last.map_err(StoreError::from)?;
    let start = last.checked_add(1).ok_or(NotRaised::NoNumberLeft)?;
    let counted = change.execute("INSERT INTO base_start (start) VALUES (?)", [start]);
    counted.map_err(StoreError::from)?;
    // It is above 0, because `last` is not below it.
    Ok(start.unsigned_abs())
}

/// Why the start counter was not raised.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotRaised {
    /// The store itself, also when what it has for the last number is no number.
    Store(StoreError),
    /// The counter has the highest number that the store can hold. No node gets there by starting, so somebody
    /// has written it. A number never comes a second time, so this store takes no start any more.
    NoNumberLeft,
}

impl From<StoreError> for NotRaised {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl fmt::Display for NotRaised {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => error.fmt(f),
            Self::NoNumberLeft => f.write_str(
                "the start counter of the node store has its highest number, and none is given twice",
            ),
        }
    }
}

impl Error for NotRaised {}
