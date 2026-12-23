//! Finds one entry from the end of the journal back, and gives it whole.

use std::error::Error;
use std::fmt;

use rusqlite::Transaction;

use super::check::{Broken, Entries, why};
use super::newest;
use super::reader::read;
use super::stored::StoredEntry;
use crate::clock::BootId;
use crate::store::StoreError;

/// How many entries back one of another boot is looked for. Whoever asks does so at the beginning of a boot, when it has
/// next to no entries. That many are read in a few milliseconds.
const LOOK_BACK: usize = 1000;

const FROM_THE_END: &str = "SELECT sequence, boot FROM base_journal ORDER BY sequence DESC LIMIT ?";

/// The newest entry of `kind` by its number, and `None` when there is none. It does not walk through the journal.
///
/// # Errors
///
/// [`NoEntry::Store`], and [`NoEntry::Damaged`] when that entry is there and cannot be read. An older one is not looked
/// for then: it says how things stood before.
pub fn newest_entry(moment: &Transaction<'_>, kind: &str) -> Result<Option<StoredEntry>, NoEntry> {
    let place = newest(moment, kind)?;
    place
        .map(|place| whole(moment, place.sequence.cast_signed()))
        .transpose()
}

/// The newest entry by its number that was made in another run of the boot clock than `boot`, whatever its times say.
/// `None` when the journal has entries of this run only, or none.
///
/// # Errors
///
/// As for [`newest_entry`], and [`NoEntry::TooFarBack`] when the last thousand entries are all of this run.
pub fn newest_of_another_boot(
    moment: &Transaction<'_>,
    boot: &BootId,
) -> Result<Option<StoredEntry>, NoEntry> {
    let why = |error| why(moment, error);
    let mut question = moment.prepare(FROM_THE_END).map_err(why)?;
    let mut rows = question.query([LOOK_BACK as i64]).map_err(why)?;
    let mut looked_at = 0;
    while let Some(row) = rows.next().map_err(why)? {
        let (sequence, of): (i64, String) = (row.get(0).map_err(why)?, row.get(1).map_err(why)?);
        if of != boot.as_str() {
            return whole(moment, sequence).map(Some);
        }
        looked_at += 1;
    }
    if looked_at == LOOK_BACK {
        return Err(NoEntry::TooFarBack);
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
    /// The entry is there and is damaged.
    Damaged(Broken),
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
            Self::TooFarBack => write!(f, "the last {LOOK_BACK} entries are all of this boot"),
        }
    }
}

impl Error for NoEntry {}
