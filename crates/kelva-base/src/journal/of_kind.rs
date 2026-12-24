//! The entries of one kind in their order, whatever lies between them.
//!
//! For a crate that reads back what it has written into the journal. Whoever follows all of it has a
//! [`Reader`]. Nothing here walks through the entries of other kinds: which entries are of a kind is asked of the index
//! by the kinds, and then each is read by its number and its hash is worked out.
//!
//! # What is not found here
//!
//! An entry whose kind somebody has altered is none of its kind any more, and one that somebody has taken away is not
//! there. Nothing here tells of either: the numbers of a kind have gaps anyway. [`check_chain`](super::check_chain)
//! finds both. An index that has lost a record passes over that entry in the same way, and `PRAGMA integrity_check` of
//! SQLite finds that.

use std::num::NonZeroUsize;

use rusqlite::{Connection, OptionalExtension, Rows, Transaction};

use super::check::{Broken, Damage, Entries, why};
use super::newest::NoEntry;
use super::reader::{LARGEST_PAGE, PageEnd, Reader, read};
use super::stored::StoredEntry;
use crate::store::StoreError;

/// The numbers of the entries of a kind after one, from the lowest on. By the index of the kinds.
pub(super) const AFTER: &str =
    "SELECT sequence FROM base_journal WHERE kind = ? AND sequence > ? ORDER BY sequence";

/// The highest number of an entry of a kind that is not above one. By the same index.
pub(super) const UP_TO: &str = "SELECT sequence FROM base_journal WHERE kind = ? AND sequence <= ? \
                                ORDER BY sequence DESC LIMIT 1";

/// Some entries of one kind, oldest first, with none of the kind missing between them that the index knows of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageOfKind {
    /// The entries. [`is_first_of_start`](StoredEntry::is_first_of_start) is not looked at here and is false.
    pub entries: Vec<StoredEntry>,
    /// The highest number of any entry of the kind when this was read, and 0 when there was none.
    pub newest: u64,
    /// Why there are no more entries here.
    pub end: PageEnd,
}

/// The entries of `kind` with a higher number than `after`: at most `limit` of them, and never more than
/// [`LONGEST_PAGE`](Reader::LONGEST_PAGE) or than about a megabyte. There is at least one, unless the kind ends there.
///
/// # Errors
///
/// [`NoEntry::Damaged`] when the next entry cannot be read. Ask for those after its number to go on without it. And
/// [`NoEntry::Store`]. A page ends before either of them, and the page after it is the error.
pub fn page_of_kind(
    moment: &Transaction<'_>,
    kind: &str,
    after: u64,
    limit: NonZeroUsize,
) -> Result<PageOfKind, NoEntry> {
    let why = |error| why(moment, error);
    let newest = highest(moment, kind, i64::MAX)?.unwrap_or_default();
    let mut page = PageOfKind {
        entries: Vec::new(),
        newest,
        end: PageEnd::Newest,
    };
    let limit = limit.get().min(Reader::LONGEST_PAGE);
    let mut entries = Entries::of(moment).map_err(why)?;
    let mut numbers = moment.prepare(AFTER).map_err(why)?;
    let mut numbers = numbers.query((kind, number(after))).map_err(why)?;
    let (mut last, mut size) = (after, 0);
    while last < newest {
        if page.entries.len() == limit {
            page.end = PageEnd::Limit;
            break;
        }
        let next = next(moment, &mut numbers, last, newest);
        let entry = next.and_then(|next| Ok((next, whole(moment, &mut entries, kind, next)?)));
        let (next, (entry, bytes)) = match entry {
            Ok(entry) => entry,
            // Whatever the error is, what was read before it is given.
            Err(_) if !page.entries.is_empty() => {
                page.end = PageEnd::Damage;
                break;
            }
            Err(error) => return Err(error),
        };
        size += bytes;
        if size > LARGEST_PAGE && !page.entries.is_empty() {
            page.end = PageEnd::Limit;
            break;
        }
        page.entries.push(entry);
        last = next;
    }
    Ok(page)
}

/// The entry of `kind` with the highest number that is not above `up_to`. `None` when there is none.
///
/// # Errors
///
/// [`NoEntry::Store`], and [`NoEntry::Damaged`] when that entry is there and cannot be read. Ask again from the number
/// before it to go on without it.
pub fn last_of_kind(
    moment: &Transaction<'_>,
    kind: &str,
    up_to: u64,
) -> Result<Option<StoredEntry>, NoEntry> {
    let found = highest(moment, kind, number(up_to))?;
    found
        .map(|found| entry_of_kind(moment, kind, found))
        .transpose()
}

/// The entry with this number, for whoever knows that it is there and of `kind`.
///
/// # Errors
///
/// [`NoEntry::Store`], and [`NoEntry::Damaged`] when there is no such entry, when it cannot be read or when it is of
/// another kind.
pub fn entry_of_kind(
    moment: &Transaction<'_>,
    kind: &str,
    sequence: u64,
) -> Result<StoredEntry, NoEntry> {
    let mut entries = Entries::of(moment).map_err(|error| why(moment, error))?;
    whole(moment, &mut entries, kind, sequence).map(|(entry, _)| entry)
}

/// SQLite's numbers end before those of the type. No entry is beyond them.
fn number(sequence: u64) -> i64 {
    i64::try_from(sequence).unwrap_or(i64::MAX)
}

/// The highest number of an entry of `kind` up to this one. The index alone says it, so it is known also when that entry is on
/// a damaged page.
fn highest(moment: &Connection, kind: &str, up_to: i64) -> Result<Option<u64>, StoreError> {
    let found = moment.query_row(UP_TO, (kind, up_to), |row| row.get::<_, i64>(0));
    let found = found.optional().map_err(|error| why(moment, error))?;
    // Whoever went back from a higher one would never come to the beginning.
    let is_right = |found: &i64| (1..=up_to).contains(found);
    match found {
        Some(found) if !is_right(&found) => Err(out_of_order()),
        found => Ok(found.map(i64::unsigned_abs)),
    }
}

/// The next number, which is above `last` and not above `newest`, the last one of the kind.
///
/// One damaged record of an index gives another number than the one that it is sorted by. Whoever went on from a lower one
/// would come here again and again.
fn next(
    moment: &Connection,
    numbers: &mut Rows<'_>,
    last: u64,
    newest: u64,
) -> Result<u64, NoEntry> {
    let next = numbers.next().and_then(|row| match row {
        Some(row) => row.get::<_, i64>(0).map(Some),
        None => Ok(None),
    });
    let next = next.map_err(|error| why(moment, error))?;
    let next = next.and_then(|next| u64::try_from(next).ok());
    let is_next = |next: &u64| (last + 1..=newest).contains(next);
    next.filter(is_next).ok_or_else(|| out_of_order().into())
}

fn out_of_order() -> StoreError {
    StoreError::Sqlite("the index by kind of the node journal is out of order".to_owned())
}

/// The entry with this number, once its hash was found right and it is of `kind`, and how many bytes its hash covers.
fn whole(
    moment: &Connection,
    entries: &mut Entries<'_>,
    kind: &str,
    sequence: u64,
) -> Result<(StoredEntry, usize), NoEntry> {
    let sequence = number(sequence);
    match read(entries, sequence) {
        Ok((entry, bytes)) if *entry.kind == *kind => Ok((entry, bytes)),
        // The index has the kind with the number of another entry, or whoever asks has a wrong number.
        Ok(_) => Err(NoEntry::Damaged(Broken {
            sequence,
            how: Damage::Altered,
        })),
        Err(error) => Err(NoEntry::Damaged(error.at(moment, sequence)?)),
    }
}
