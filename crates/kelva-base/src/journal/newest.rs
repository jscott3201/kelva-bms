//! Finds one entry from the end of the journal back, or from another entry back, and gives it whole.

use std::error::Error;
use std::fmt;

use rusqlite::Transaction;

use super::check::{Broken, Damage, Entries, NotRead, why};
use super::newest;
use super::of_kind::entries_of;
use super::reader::{LOOK_BACK as FEW, read};
use super::stored::StoredEntry;
use crate::clock::BootId;
use crate::store::StoreError;

/// How many entries back one of another boot is looked for. Whoever asks does so at the beginning of a boot, when it has
/// next to no entries. That many are read in a few milliseconds.
const LOOK_BACK: usize = 1000;

/// The numbers from the end back, each with whether the entry is of this boot. SQLite does not load a text of another length:
/// somebody can have made it longer than the memory.
const FROM_THE_END: &str = "SELECT sequence, iif(octet_length(boot) = octet_length(?1), boot = ?1, 0) \
                            FROM base_journal ORDER BY sequence DESC LIMIT ?2";

/// The newest entry of `kind` by its number, and `None` when there is none. It does not walk through the journal.
///
/// # Errors
///
/// [`NoEntry::Damaged`] when that entry was read and does not hold. An older one is not looked for then: it says how things
/// stood before. And [`NoEntry::Store`], also when the file does not give the row of that entry: the page on which it begins
/// is damaged, the row is gone, or its `start` is no number.
pub fn newest_entry(moment: &Transaction<'_>, kind: &str) -> Result<Option<StoredEntry>, NoEntry> {
    let Some(place) = newest(moment, kind)? else {
        return Ok(None);
    };
    let entry = whole(moment, place.sequence.cast_signed())?;
    if *entry.kind != *kind {
        // The index has the kind with the number of another entry.
        return Err(NoEntry::Damaged(Broken {
            sequence: place.sequence.cast_signed(),
            how: Damage::Altered,
        }));
    }
    Ok(Some(entry))
}

/// The newest entry by its number that was made in another run of the boot clock than `boot`, whatever its times say.
/// `None` when the journal has entries of this run only, or none.
///
/// # Errors
///
/// [`NoEntry::Damaged`] when that entry was read and does not hold. One whose run is no name of one counts as one of another
/// run, and is damaged. [`NoEntry::Store`], also when the page on which an entry begins is damaged. And
/// [`NoEntry::TooFarBack`] when the last thousand entries are all of this run, and there are more.
pub fn newest_of_another_boot(
    moment: &Transaction<'_>,
    boot: &BootId,
) -> Result<Option<StoredEntry>, NoEntry> {
    let why = |error| why(moment, error);
    let mut question = moment.prepare(FROM_THE_END).map_err(why)?;
    // One more shows that there are more.
    let most = (boot.as_str(), LOOK_BACK as i64 + 1);
    let mut rows = question.query(most).map_err(why)?;
    for _ in 0..LOOK_BACK {
        let Some(row) = rows.next().map_err(why)? else {
            return Ok(None);
        };
        let (sequence, is_of_this): (i64, bool) =
            (row.get(0).map_err(why)?, row.get(1).map_err(why)?);
        if !is_of_this {
            return whole(moment, sequence).map(Some);
        }
    }
    match rows.next().map_err(why)? {
        Some(_) => Err(NoEntry::TooFarBack),
        None => Ok(None),
    }
}

/// The nearest entry below the number `before` that has a [start](StoredEntry::start) and can be read: for the entry with
/// which a start begins, the last one of the run before it. What cannot be read is passed over, and so is what was written
/// while no node ran. `None` when no such entry is among the 64 numbers below it.
///
/// # Errors
///
/// [`StoreError`] when the store itself gives one. An error of the disk ends the transaction of `moment`, and nobody can read
/// on in it.
pub fn last_of_a_run(
    moment: &Transaction<'_>,
    before: u64,
) -> Result<Option<StoredEntry>, StoreError> {
    let mut entries = entries_of(moment)?;
    let last = i64::try_from(before).unwrap_or(i64::MAX) - 1;
    for sequence in (1..=last).rev().take(FEW) {
        match read(&mut entries, sequence) {
            Ok((entry, _)) if entry.start.is_some() => return Ok(Some(entry)),
            Ok(_) | Err(NotRead::Damaged(_)) => (),
            Err(NotRead::Store(error)) => return Err(why(moment, error)),
        }
    }
    Ok(None)
}

/// The entry with this number, once its hash was found right.
fn whole(moment: &Transaction<'_>, sequence: i64) -> Result<StoredEntry, NoEntry> {
    let mut entries = Entries::of(moment).map_err(|error| why(moment, error))?;
    match read(&mut entries, sequence) {
        Ok((entry, _)) => Ok(entry),
        Err(error) => Err(NoEntry::Damaged(error.at(moment, sequence)?)),
    }
}

/// Why an entry that somebody looked for is not given. It says nothing of whether there is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoEntry {
    /// The store itself.
    Store(StoreError),
    /// The entry is damaged, or there is none with the number that was asked for.
    Damaged(Broken),
    /// The entry with this number is of another kind than the one that was asked for.
    OtherKind(u64),
    /// It was not found among the newest entries, and there are older ones.
    TooFarBack,
}

impl From<StoreError> for NoEntry {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl fmt::Display for NoEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => error.fmt(f),
            Self::Damaged(broken) => broken.fmt(f),
            Self::OtherKind(number) => {
                let than = "of another kind than the one that was asked for";
                write!(f, "the entry {number} of the node journal is {than}")
            }
            Self::TooFarBack => write!(f, "the last {LOOK_BACK} entries are all of this boot"),
        }
    }
}

impl Error for NoEntry {}
