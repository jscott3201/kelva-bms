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
//!
//! # An index with a wrong record
//!
//! SQLite takes the index as it is. A record that a disk has altered can give another number, or lead a search past entries
//! that are there. So each place in the index is held against the records around it and against the journal. One wrong record
//! is an [error of the store](NoEntry::Store) for whoever comes to it, and no entry is passed over for it. Whoever reads the
//! kind in order cannot go on there: the store is damaged, and nobody knows what is missing.

use std::num::NonZeroUsize;

use rusqlite::{Connection, OptionalExtension, Rows, Transaction};

use super::check::{Damage, Entries, NotRead, why};
use super::newest::NoEntry;
use super::reader::{LARGEST_PAGE, PageEnd, Reader, read};
use super::stored::StoredEntry;
use crate::store::StoreError;

/// The numbers of the entries of a kind after one, from the lowest on. By the index of the kinds.
pub(super) const AFTER: &str =
    "SELECT sequence FROM base_journal WHERE kind = ? AND sequence > ? ORDER BY sequence";

/// The two nearest numbers of a kind up to one, and the two after that. The nearest is the first.
pub(super) const NEAREST: [&str; 2] = [
    "SELECT sequence FROM base_journal WHERE kind = ? AND sequence <= ? \
     ORDER BY sequence DESC LIMIT 2",
    "SELECT sequence FROM base_journal WHERE kind = ? AND sequence > ? ORDER BY sequence LIMIT 2",
];

/// The last record of the same index before those of a kind, and the first one behind them.
pub(super) const BESIDE: [&str; 2] = [
    "SELECT kind, sequence FROM base_journal WHERE kind < ? \
     ORDER BY kind DESC, sequence DESC LIMIT 1",
    "SELECT kind, sequence FROM base_journal WHERE kind > ? ORDER BY kind, sequence LIMIT 1",
];

/// Some entries of one kind, oldest first. No entry of the kind is missing between them, unless the index has lost its record.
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
/// [`NoEntry::Store`], also when the index is out of order: nobody can go on there. A page ends before either of them, and
/// the page after it is the error.
///
/// An error of the disk ends the transaction of `moment`. Whoever asks again in it gets an error, and needs another one.
pub fn page_of_kind(
    moment: &Transaction<'_>,
    kind: &str,
    after: u64,
    limit: NonZeroUsize,
) -> Result<PageOfKind, NoEntry> {
    let mut entries = entries_of(moment)?;
    let newest = highest(moment, &mut entries, kind, u64::MAX)?.unwrap_or_default();
    let mut page = PageOfKind {
        entries: Vec::new(),
        newest,
        end: PageEnd::Newest,
    };
    if after >= newest {
        return Ok(page);
    }
    // That the search for the next one ends where it should.
    around(moment, &mut entries, kind, number(after))?;
    let limit = limit.get().min(Reader::LONGEST_PAGE);
    let mut numbers = moment.prepare(AFTER).map_err(|error| why(moment, error))?;
    let numbers = numbers.query((kind, number(after)));
    let mut numbers = numbers.map_err(|error| why(moment, error))?;
    let (mut last, mut size) = (after, 0);
    let mut next = following(moment, &mut numbers);
    while last < newest {
        if page.entries.len() == limit {
            page.end = PageEnd::Limit;
            break;
        }
        let behind = following(moment, &mut numbers);
        let entry = in_order(last, next, &behind, newest).and_then(|number| {
            let (entry, bytes) = whole(moment, &mut entries, number)?;
            if *entry.kind == *kind {
                Ok((entry, bytes))
            } else {
                Err(out_of_order().into())
            }
        });
        let (entry, bytes) = match entry {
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
        last = entry.sequence;
        page.entries.push(entry);
        next = behind;
    }
    Ok(page)
}

/// The entry of `kind` with the highest number that is not above `up_to`. `None` when there is none.
///
/// # Errors
///
/// [`NoEntry::Store`], also when the index is out of order there, and [`NoEntry::Damaged`] when that entry cannot be read. Ask
/// again from the number before it to go on without it, in another `moment` after an error of the disk.
pub fn last_of_kind(
    moment: &Transaction<'_>,
    kind: &str,
    up_to: u64,
) -> Result<Option<StoredEntry>, NoEntry> {
    let mut entries = entries_of(moment)?;
    let found = highest(moment, &mut entries, kind, up_to)?;
    found
        .map(|found| whole(moment, &mut entries, found).map(|(entry, _)| entry))
        .transpose()
}

/// The entry with this number, for whoever knows that it is there and of `kind`.
///
/// # Errors
///
/// [`NoEntry::Store`], [`NoEntry::Damaged`] when there is no entry with this number or it cannot be read, and
/// [`NoEntry::OtherKind`].
pub fn entry_of_kind(
    moment: &Transaction<'_>,
    kind: &str,
    sequence: u64,
) -> Result<StoredEntry, NoEntry> {
    let (entry, _) = whole(moment, &mut entries_of(moment)?, sequence)?;
    if *entry.kind == *kind {
        Ok(entry)
    } else {
        Err(NoEntry::OtherKind(sequence))
    }
}

/// What reads the entries, as long as `moment` is one. After an error of the disk SQLite reads on without a transaction and
/// says nothing, and what it reads then is of another moment.
fn entries_of<'a>(moment: &'a Transaction<'_>) -> Result<Entries<'a>, StoreError> {
    if moment.is_autocommit() {
        let has_ended = "an error of the disk has ended the transaction that reads";
        return Err(StoreError::Sqlite(has_ended.to_owned()));
    }
    Entries::of(moment).map_err(|error| why(moment, error))
}

/// SQLite's numbers end before those of the type. No entry is beyond them.
fn number(sequence: u64) -> i64 {
    i64::try_from(sequence).unwrap_or(i64::MAX)
}

/// The highest number of an entry of `kind` up to this one. It is known also when that entry is on a damaged page.
fn highest(
    moment: &Connection,
    entries: &mut Entries<'_>,
    kind: &str,
    up_to: u64,
) -> Result<Option<u64>, StoreError> {
    match around(moment, entries, kind, number(up_to))? {
        // Whoever went back from there would never come to the beginning.
        Some(found) if found < 1 => Err(out_of_order()),
        found => Ok(found.map(i64::unsigned_abs)),
    }
}

/// The highest number of `kind` up to `at`, once it is known that a search in the index ends between the two right records
/// there.
///
/// A search that meets one wrong record ends beside it, or where it should. So either the numbers around that place are not in
/// their order, or one of the nearest two records says what the journal does not have. With no number on one side the place
/// is outside the kind: then it has to be as at that end of it, and the record there is one of another kind.
fn around(
    moment: &Connection,
    entries: &mut Entries<'_>,
    kind: &str,
    at: i64,
) -> Result<Option<i64>, StoreError> {
    let numbers = |question: &str, at: i64| {
        let mut question = moment.prepare(question)?;
        let numbers = question.query_map((kind, at), |row| row.get(0))?;
        numbers.collect::<Result<Vec<i64>, _>>()
    };
    let numbers = |side: usize, at| numbers(NEAREST[side], at).map_err(|error| why(moment, error));
    let (up_to, after) = (numbers(0, at)?, numbers(1, at)?);
    let mut is_right = up_to.iter().all(|number| *number <= at)
        && after.iter().all(|number| *number > at)
        && up_to.is_sorted_by(|near, far| near > far)
        && after.is_sorted_by(|near, far| near < far);
    for (side, nearest, others, end) in
        [(0, &up_to, &after, i64::MIN), (1, &after, &up_to, i64::MAX)]
    {
        if let Some(number) = nearest.first() {
            is_right = is_right && can_be(moment, entries, kind.as_bytes(), *number)?;
            continue;
        }
        is_right = is_right && numbers(1 - side, end)? == *others;
        let beside = moment.query_row(BESIDE[side], [kind], |row| {
            Ok((row.get_ref(0)?.as_bytes()?.to_vec(), row.get(1)?))
        });
        let beside = beside.optional().map_err(|error| why(moment, error))?;
        if let Some((kind, number)) = beside {
            is_right = is_right && can_be(moment, entries, &kind, number)?;
        }
    }
    if is_right {
        Ok(up_to.first().copied())
    } else {
        Err(out_of_order())
    }
}

/// Whether the journal can have an entry of this kind with this number: not when that entry is of another kind, and not when
/// the number is past the end. One that cannot be read is an error for whoever reads it, and not one of the index.
fn can_be(
    moment: &Connection,
    entries: &mut Entries<'_>,
    kind: &[u8],
    number: i64,
) -> Result<bool, StoreError> {
    const HAS_LATER: &str = "SELECT EXISTS (SELECT 1 FROM base_journal WHERE sequence > ?)";
    match read(entries, number) {
        Ok((entry, _)) => Ok(entry.kind.as_bytes() == kind),
        Err(NotRead::Damaged(Damage::Missing)) => {
            let has_later = moment.query_row(HAS_LATER, [number], |row| row.get(0));
            has_later.map_err(|error| why(moment, error))
        }
        Err(NotRead::Damaged(_)) => Ok(true),
        Err(NotRead::Store(error)) => Err(why(moment, error)),
    }
}

/// The next record of the kind in the index. `None` after the last one.
fn following(moment: &Connection, numbers: &mut Rows<'_>) -> Result<Option<u64>, StoreError> {
    let next = numbers.next().and_then(|row| {
        let number = row.map(|row| row.get::<_, i64>(0));
        number.transpose()
    });
    // One below 1 is none that is above another.
    let next = next.map_err(|error| why(moment, error))?;
    Ok(next.map(|number| u64::try_from(number).unwrap_or_default()))
}

/// The number `next`, when it is above `last` and the record behind it is above it in turn, or it is that of the newest.
///
/// A record that says too much is found out by the one behind it. Whoever took it would go on from there and pass over all
/// between the two.
fn in_order(
    last: u64,
    next: Result<Option<u64>, StoreError>,
    behind: &Result<Option<u64>, StoreError>,
    newest: u64,
) -> Result<u64, NoEntry> {
    let next = next?.ok_or_else(out_of_order)?;
    let is_followed = match behind {
        Ok(Some(behind)) => next < *behind,
        Ok(None) => next == newest,
        Err(error) => return Err(error.clone().into()),
    };
    if next > last && is_followed {
        Ok(next)
    } else {
        Err(out_of_order().into())
    }
}

fn out_of_order() -> StoreError {
    StoreError::Sqlite("the index by kind of the node journal is out of order".to_owned())
}

/// The entry with this number, once its hash was found right, and how many bytes that covers.
fn whole(
    moment: &Connection,
    entries: &mut Entries<'_>,
    sequence: u64,
) -> Result<(StoredEntry, usize), NoEntry> {
    let sequence = number(sequence);
    read(entries, sequence).map_err(|error| {
        error
            .at(moment, sequence)
            .map_or_else(NoEntry::Store, NoEntry::Damaged)
    })
}
