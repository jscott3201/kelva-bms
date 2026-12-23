//! The table of what each subsystem runs, and every statement on it.

use kelva_base::store::{Shape, StoreError};
use rusqlite::{Transaction, named_params};

use super::{Applied, Gap, NotTaken};
use crate::revision::micros;

/// A row for each subsystem, by its name. `revision` is what it has said that it runs, since `since_utc_us`, and nothing
/// while it runs none. `goes_back_to` is what it ran before a start, for as long as it runs none.
///
/// It is no part of the site configuration: no plan, digest or revision has any of it. Whoever removes an old revision one
/// day leaves those that a row names here, with their sections.
pub const SHAPE: Shape = Shape {
    name: "model_applied",
    table: "\
CREATE TABLE model_applied (
    subsystem TEXT NOT NULL PRIMARY KEY,
    revision INTEGER CHECK (revision > 0),
    since_utc_us INTEGER NOT NULL,
    goes_back_to INTEGER CHECK (goes_back_to > 0),
    gap_revision INTEGER CHECK (gap_revision > 0),
    gap_reason TEXT CHECK (gap_reason IN ('refused', 'no_answer', 'failed', 'not_offered')),
    gap_words TEXT,
    CHECK (revision IS NULL OR goes_back_to IS NULL),
    CHECK ((gap_revision IS NULL) = (gap_reason IS NULL)),
    CHECK ((gap_words IS NOT NULL) = (gap_reason IS 'refused'))
) STRICT, WITHOUT ROWID",
    indexes: &[],
};

/// The name of each subsystem of the last start, and the revision that it ran last.
pub(super) fn ran_last(moment: &Transaction<'_>) -> Result<Vec<(String, Option<u64>)>, StoreError> {
    let why = |error| SHAPE.why(moment, error);
    let sql = "SELECT subsystem, ifnull(revision, goes_back_to) FROM model_applied";
    let mut query = moment.prepare(sql).map_err(why)?;
    let rows = query.query_map([], |row| Ok((row.get(0)?, row.get::<_, Option<i64>>(1)?)));
    let rows = rows.map_err(why)?.map(|row| {
        let (name, revision) = row.map_err(why)?;
        Ok((name, revision.and_then(|it| u64::try_from(it).ok())))
    });
    rows.collect()
}

/// Takes every row away.
pub(super) fn clear(change: &Transaction<'_>) -> Result<(), StoreError> {
    let done = change.execute("DELETE FROM model_applied", []);
    done.map(drop).map_err(|error| SHAPE.why(change, error))
}

/// Writes the row of one subsystem, in the place of the one that there is.
pub(super) fn put(
    change: &Transaction<'_>,
    row: &Applied,
    goes_back_to: Option<u64>,
) -> Result<(), StoreError> {
    let put = "\
INSERT OR REPLACE INTO model_applied VALUES (:subsystem, :revision, :since_utc_us, :goes_back_to, :gap_revision,
    :gap_reason, :gap_words)";
    let number = |revision: u64| i64::try_from(revision).unwrap_or(i64::MAX);
    let gap = row.gap.as_ref();
    let words = gap.and_then(|gap| match &gap.why {
        NotTaken::Refused(words) => Some(words.as_str()),
        NotTaken::NoAnswer | NotTaken::Failed | NotTaken::NotOffered => None,
    });
    let columns = named_params! {
        ":subsystem": row.subsystem,
        ":revision": row.runs.map(number),
        ":since_utc_us": micros(row.since),
        ":goes_back_to": goes_back_to.map(number),
        ":gap_revision": gap.map(|gap: &Gap| number(gap.revision)),
        ":gap_reason": gap.map(|gap| gap.why.code()),
        ":gap_words": words,
    };
    let done = change.execute(put, columns);
    done.map(drop).map_err(|error| SHAPE.why(change, error))
}
