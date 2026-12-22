//! Gives the entries back in their order, from the place up to which somebody has read.
//!
//! # Following the journal
//!
//! 1. Open a [`Reader`], and begin at its [first entry](Reader::beginning) or at the [`Cursor`] that was kept.
//! 2. Ask for the [page](Reader::page) after the cursor, do what the entries ask for, and keep the cursor of the page. It
//!    is good for the journal and not for the reader, so it goes on after a restart where it was.
//! 3. The page says [why it ended](PageEnd). At the [end of the journal](PageEnd::Newest) wait a while and ask again.
//!    There is no notice of a new entry: once a second is often enough for a person, and costs next to nothing. After any
//!    other end ask again at once.
//!
//! A page never waits for a writer, and no writer waits for a page.
//!
//! # What is damaged
//!
//! An entry is damaged when it cannot be [read](StoredEntry), or when it has not the hash of what it says. A number that
//! no entry has, while there is one with a higher number, is damaged as well. A page ends before the first of these, so
//! nothing that can be read is held back by it. The next page is the [error](NoPage::Damaged) that says what is wrong, and
//! from which cursor to go on. Whoever goes on there gets every entry that can be read, once and in order.
//!
//! The hash of an entry is worked out and the chain from one entry to the next is not followed, which is what
//! [`check_chain`](super::check_chain) does. An entry is looked for by its number. When a row is out of its place in the
//! table, SQLite may not find those beside it, and they are missing here too.
//!
//! # When the numbers are of another journal
//!
//! A store that goes back to older numbers gives them a second time, to other entries. So a cursor has the
//! [id of its journal](super::journal_id), and one of another journal is refused. One that is ahead of the newest entry
//! is refused too: then somebody has put an older copy of the file back by hand, and it has the same id. When such a copy
//! has got past the cursor before anybody asks, nothing shows it.
//!
//! Each page looks whether the files that it reads are those at the path. After [`StoreError::Gone`] open another reader,
//! and the cursor decides whether it is good there.

use std::error::Error;
use std::fmt;
use std::num::NonZeroUsize;
use std::path::Path;

use rusqlite::Transaction;

use super::check::{Broken, Damage, Entries, NEXT_ENTRY, NotRead, first_from, is_of_a_page, why};
use super::identity::{SHAPE as IDENTITY_SHAPE, found as id_of};
use super::stored::StoredEntry;
use super::{SHAPE, SUBJECT_SHAPE};
use crate::id::JournalId;
use crate::store::{BoundReader, StoreError};

/// The most bytes that the hashes of the entries of one page cover together. An entry has a few hundred, so a full page
/// of them has half of this, and only big bodies and long lists end a page here. The biggest entry has a tenth of it. So
/// what a page takes in memory, and how long it keeps the log of the store from being emptied, has a bound that does not
/// depend on what the entries say.
const LARGEST_PAGE: usize = 1024 * 1024;

/// How many numbers before a page are looked at for the start before it. A damaged page of the file has about 20 of the
/// smallest entries, so it takes three of them in a row, or that many steps of the command line tool, until none is
/// found. It has a bound because each number costs as much as an entry of the page.
const LOOK_BACK: usize = 64;

const NEWEST: &str = "SELECT max(sequence) FROM base_journal";

/// The same out of the index by the kinds, with one step for each kind. A kind that comes a second time, as in an index
/// that is out of order, ends it.
const NEWEST_BY_KIND: &str = "\
WITH RECURSIVE each (kind) AS (
    SELECT min(kind) FROM base_journal
    UNION
    SELECT (SELECT min(kind) FROM base_journal WHERE kind > each.kind) FROM each WHERE kind IS NOT NULL
)
SELECT max((SELECT max(sequence) FROM base_journal WHERE kind = each.kind)) FROM each";

/// A place in one journal: right after the entry that was read last.
///
/// Whoever keeps one keeps both fields, in the change in which it stores what came of the entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    /// The journal in which it is.
    pub journal: JournalId,
    /// The number of the last entry that was read. 0 before the first one.
    pub after: u64,
}

impl Cursor {
    /// The number of the entry that comes next.
    #[must_use]
    pub const fn next_sequence(self) -> u64 {
        self.after.saturating_add(1)
    }
}

/// Some entries that follow one another without a gap, in their order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// The entries.
    pub entries: Vec<StoredEntry>,
    /// The place after them, from which to go on.
    pub cursor: Cursor,
    /// The highest number of any entry when this was read, and 0 when there was none.
    pub newest: u64,
    /// Why there are no more entries here.
    pub end: PageEnd,
}

/// Why a [`Page`] ended where it did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageEnd {
    /// The journal has no later entry.
    Newest,
    /// There are later entries, and the page is full.
    Limit,
    /// The next entry is damaged or missing. The page after this one is the [error](NoPage::Damaged) that says how.
    Damage,
}

/// Reads the journal while others write to it, and changes nothing.
///
/// One thread at a time can use it. Open one for each that reads.
#[derive(Debug)]
pub struct Reader(BoundReader);

impl Reader {
    /// The most entries in one [`Page`]. So many usual ones are read in a few milliseconds. What a page costs beside its
    /// entries is a small part of that, so a longer one would gain nothing.
    pub const LONGEST_PAGE: usize = 1000;

    /// Opens the store at `path`. A file that is not there is not made.
    ///
    /// # Errors
    ///
    /// [`StoreError`], such as [`StoreError::NoTable`] when no node has started with this file since there is a journal
    /// with an id.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        BoundReader::open(path, &[SHAPE, SUBJECT_SHAPE, IDENTITY_SHAPE]).map(Self)
    }

    /// The place before the first entry of the journal.
    ///
    /// # Errors
    ///
    /// [`NoPage::NoId`] and [`NoPage::Store`].
    pub fn beginning(&self) -> Result<Cursor, NoPage> {
        self.0.read(|moment| {
            let journal = id_of(moment)?.ok_or(NoPage::NoId)?;
            Ok(Cursor { journal, after: 0 })
        })
    }

    /// The entries after `cursor`: at most `limit` of them, and never more than [`LONGEST_PAGE`](Self::LONGEST_PAGE) or
    /// than about a megabyte. There is at least one, unless the journal ends at the cursor.
    ///
    /// All of it is of one moment. For so long the log of the store cannot be emptied, which takes milliseconds.
    ///
    /// # Errors
    ///
    /// [`NoPage`]. The cursor stays good after [`NoPage::Store`].
    pub fn page(&self, cursor: Cursor, limit: NonZeroUsize) -> Result<Page, NoPage> {
        self.0.read(|moment| page(moment, cursor, limit.get()))
    }

    /// The connection, for a test that does something while a page is read.
    #[cfg(test)]
    pub(super) fn connection(&mut self) -> &mut rusqlite::Connection {
        self.0.connection()
    }
}

fn page(moment: &Transaction<'_>, cursor: Cursor, limit: usize) -> Result<Page, NoPage> {
    let found = id_of(moment)?.ok_or(NoPage::NoId)?;
    let Cursor { journal, after } = cursor;
    if journal != found {
        return Err(NoPage::OtherJournal { journal, found });
    }
    let last = newest(moment)?;
    let newest = last.unsigned_abs();
    if after > newest {
        return Err(NoPage::Ahead { after, newest });
    }
    let limit = limit.min(Reader::LONGEST_PAGE);
    let mut entries = Entries::of(moment).map_err(|error| why(moment, error))?;
    let mut page = Page {
        entries: Vec::new(),
        cursor,
        newest,
        end: PageEnd::Newest,
    };
    let mut size = 0;
    let mut start_before = None;
    // The cursor is not ahead, so its number is one of the store.
    for sequence in after.cast_signed()..last {
        let sequence = sequence + 1;
        if page.entries.len() == limit {
            page.end = PageEnd::Limit;
            break;
        }
        let (mut entry, bytes) = match read(&mut entries, sequence) {
            Ok(read) => read,
            Err(error) => {
                let broken = error.at(moment, sequence)?;
                if page.entries.is_empty() {
                    let after = last_without_an_entry(moment, sequence, last)?;
                    let go_on = Cursor { journal, after };
                    return Err(NoPage::Damaged { broken, go_on });
                }
                page.end = PageEnd::Damage;
                break;
            }
        };
        size += bytes;
        if size > LARGEST_PAGE && !page.entries.is_empty() {
            page.end = PageEnd::Limit;
            break;
        }
        if entry.start.is_some() {
            if start_before.is_none() {
                start_before = start_up_to(moment, &mut entries, after.cast_signed())?;
            }
            entry.is_first_of_start = entry.start != start_before;
            start_before = entry.start;
        }
        page.cursor.after = sequence.unsigned_abs();
        page.entries.push(entry);
    }
    Ok(page)
}

/// The entry with this number, and how many bytes its hash covers.
fn read(entries: &mut Entries<'_>, sequence: i64) -> Result<(StoredEntry, usize), NotRead> {
    let read = entries.read(sequence, |stored| (StoredEntry::of(stored), stored.size));
    let (entry, size) = read?.ok_or(Damage::Missing)?;
    Ok((entry.ok_or(Damage::Unreadable)?, size))
}

/// The start of the nearest entry that has one and can be read, from `last` backwards. `None` when there is none among
/// the first [`LOOK_BACK`] numbers.
fn start_up_to(
    moment: &Transaction<'_>,
    entries: &mut Entries<'_>,
    last: i64,
) -> Result<Option<u64>, StoreError> {
    for sequence in (1..=last).rev().take(LOOK_BACK) {
        match read(entries, sequence) {
            Ok((entry, _)) if entry.start.is_some() => return Ok(entry.start),
            Ok(_) | Err(NotRead::Damaged(_)) => (),
            Err(NotRead::Store(error)) => return Err(why(moment, error)),
        }
    }
    Ok(None)
}

/// The last number from `damaged` on, itself included, before the next entry that is there. When there is none, or when a
/// page of the file is damaged on which it should be, it is `damaged` itself.
fn last_without_an_entry(
    moment: &Transaction<'_>,
    damaged: i64,
    newest: i64,
) -> Result<u64, StoreError> {
    let next = match first_from(moment, NEXT_ENTRY, damaged.saturating_add(1)) {
        Err(error) if is_of_a_page(&error) => None,
        next => next.map_err(|error| why(moment, error))?,
    };
    // A table whose rows are out of order can answer with any number. Whoever went on from a lower one would come here
    // again, and from one after the newest entry nobody can go on.
    let next = next.filter(|next| *next > damaged && *next <= newest);
    Ok(next.map_or(damaged, |next| next - 1).unsigned_abs())
}

/// The highest number of any entry, and 0 when there is none.
fn newest(moment: &Transaction<'_>) -> Result<i64, StoreError> {
    let ask = |question| moment.query_row(question, [], |row| row.get::<_, Option<i64>>(0));
    let newest = match ask(NEWEST) {
        // The end of the table is on a damaged page. What is before it can be read, and the index says where to stop.
        Err(error) if is_of_a_page(&error) => ask(NEWEST_BY_KIND),
        newest => newest,
    };
    let newest = newest.map_err(|error| why(moment, error))?;
    // Somebody can have written a row with a number that no entry has.
    Ok(newest.unwrap_or(0).max(0))
}

/// Why there is no page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoPage {
    /// The store itself, and nobody knows whether there are entries. It is [`StoreError::Gone`] when the file that the
    /// reader has open is no longer the one at the path: open another reader.
    Store(StoreError),
    /// The journal has no id yet, so no cursor can be of it. It gets one when the node starts.
    NoId,
    /// The cursor is of another journal. Its number means nothing here, so begin again.
    OtherJournal {
        /// That of the cursor.
        journal: JournalId,
        /// The one that is here.
        found: JournalId,
    },
    /// The cursor is after an entry that this journal does not have. Somebody has put an older copy of the file back, or
    /// has taken the newest entries away. Which of the numbers up to here are those that were read is not known.
    Ahead {
        /// The number of the cursor.
        after: u64,
        /// The highest number of any entry.
        newest: u64,
    },
    /// The next entry is damaged or missing.
    Damaged {
        /// Its number, and what is wrong with it.
        broken: Broken,
        /// The place from which to go on. The [next number](Cursor::next_sequence) of it is the first after the damaged
        /// one from which on there is an entry again. None of those between the two is there. When no later entry is
        /// found, it is the one right after the damaged one.
        go_on: Cursor,
    },
}

impl From<StoreError> for NoPage {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl fmt::Display for NoPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => error.fmt(f),
            Self::NoId => {
                f.write_str("the node journal has no id yet, and gets one when the node starts")
            }
            Self::OtherJournal { journal, found } => write!(
                f,
                "the cursor is of the node journal {journal}, and this one is {found}"
            ),
            Self::Ahead { after, newest } => write!(
                f,
                "the cursor is after the entry {after}, and the newest of the node journal is {newest}"
            ),
            Self::Damaged { broken, go_on } => {
                write!(f, "{broken}. Go on from {}", go_on.next_sequence())
            }
        }
    }
}

impl Error for NoPage {}
