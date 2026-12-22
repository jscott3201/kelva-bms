//! The id of the journal, by which a place in it is told from one in another.

use rusqlite::types::Type;
use rusqlite::{Connection, Error, OptionalExtension, Transaction};

use crate::id::JournalId;
use crate::store::{Shape, StoreError};

/// The table of the journal's id: an entity table with one row. Its key can only be 1, so there is no second row, and
/// the id needs no index. Nothing in it is configured, so no site revision has it.
pub const SHAPE: Shape = Shape {
    name: "base_journal_identity",
    table: "\
CREATE TABLE base_journal_identity (
    only_row INTEGER PRIMARY KEY CHECK (only_row = 1),
    id TEXT NOT NULL
) STRICT",
    indexes: &[],
};

/// The id of the journal, read inside `change`. When it has none yet, `fresh` is it from now on. `fresh` was minted for
/// this call.
///
/// The node asks at each start, before the first entry of it, so no node writes an entry into a journal without an id.
/// The journal of a store from before there were ids gets one at the next start, and so does one whose id somebody took
/// away. No [cursor](super::Cursor) from before is good after that.
///
/// The writer of the change has the table of [`SHAPE`].
///
/// # Errors
///
/// [`StoreError`], also when what the store has for the id is none: the error names the table then. The change is to be
/// given up.
pub fn journal_id(change: &Transaction<'_>, fresh: JournalId) -> Result<JournalId, StoreError> {
    if let Some(id) = found(change)? {
        return Ok(id);
    }
    let make = "INSERT INTO base_journal_identity (only_row, id) VALUES (1, ?)";
    let made = change.execute(make, [fresh.to_string()]);
    made.map_err(|error| SHAPE.why(change, error))?;
    Ok(fresh)
}

/// The id that the journal has. `None` when it has none.
pub(super) fn found(moment: &Connection) -> Result<Option<JournalId>, StoreError> {
    let find = "SELECT id FROM base_journal_identity";
    let found = moment.query_row(find, [], |row| {
        // What is no text is no id either. The error goes into the message of a start that is refused.
        let id = row.get_ref(0)?.as_str().unwrap_or_default();
        id.parse::<JournalId>().map_err(|error| {
            let error = format!("the table {} has no id of a journal: {error}", SHAPE.name);
            Error::FromSqlConversionFailure(0, Type::Text, error.into())
        })
    });
    found.optional().map_err(|error| SHAPE.why(moment, error))
}
