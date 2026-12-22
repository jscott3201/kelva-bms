//! What names the changes of a draft: the digest of all of them.

use kelva_base::digest::Digest;
use kelva_base::id::DraftId;
use rusqlite::Transaction;
use rusqlite::types::ValueRef;
use serde_json::{Map, Value};
use sha2::{Digest as _, Sha256};

use super::DraftRefused;
use super::table::{CHANGES, size};
use crate::canonical;

/// Everything that a change says, by the name of its column.
const COLUMNS: [&str; 12] = [
    "ordinal",
    "at_utc_us",
    "actor",
    "source",
    "reason",
    "record",
    "key",
    "read_in",
    "before",
    "after",
    "taken_back_utc_us",
    "taken_back_by",
];

/// The digest of every change of the draft in their order, those that were taken back too.
///
/// It is the SHA-256 of a JSON list in its [canonical] form, however long that is. Each change is an
/// object with what the store has in each [column](COLUMNS), under the name of the column: a number, or the text as a
/// text, also where that is JSON itself. So nothing that stands in one column can pass for what is in another. A column
/// without a value is left out. A draft without a change has the digest of `[]`.
///
/// It reads one change at a time, and never has two of them in memory.
///
/// # Errors
///
/// [`DraftRefused::Altered`] for something that the node does not write there, as [`size`] and a [read](super::changes)
/// find it. That a value is another one than before, only the comparison of two digests tells.
///
/// A change from June of the year 2255 or later is refused as well, although nobody has altered it: its microseconds are
/// more than the [largest number](canonical::LARGEST_NUMBER) that has a canonical form. Today only a wrong clock gives such
/// a time.
pub(crate) fn digest(moment: &Transaction<'_>, id: DraftId) -> Result<Digest, DraftRefused> {
    size(moment, id)?;
    let sql = format!(
        "SELECT {} FROM model_draft_change WHERE draft = ? ORDER BY ordinal",
        COLUMNS.join(", ")
    );
    let why = |error| CHANGES.why(moment, error);
    let mut query = moment.prepare(&sql).map_err(why)?;
    let mut rows = query.query([id.to_string()]).map_err(why)?;
    let mut hash = Sha256::new();
    let mut before = "[";
    while let Some(row) = rows.next().map_err(why)? {
        let mut change = Map::new();
        for (at, name) in COLUMNS.into_iter().enumerate() {
            let altered = || DraftRefused::Altered(name);
            let value = match row.get_ref(at).map_err(why)? {
                ValueRef::Null => continue,
                ValueRef::Integer(number) => number.into(),
                ValueRef::Text(text) => str::from_utf8(text).map_err(|_| altered())?.into(),
                ValueRef::Real(_) | ValueRef::Blob(_) => return Err(altered()),
            };
            change.insert(name.to_owned(), value);
        }
        let change = canonical::write(&Value::Object(change));
        hash.update(before);
        // Only a number can have no canonical form here: one that is beyond every time and every revision.
        hash.update(change.map_err(|_| DraftRefused::Altered("a number"))?);
        before = ",";
    }
    if before == "[" {
        hash.update(before);
    }
    hash.update("]");
    Ok(Digest::from_bytes(hash.finalize().into()))
}
