//! Gives the events back, in their order.
//!
//! To follow the events, keep the number of the last one and ask for those [after](EventReader::after) it
//! again. There is no notice of new ones: ask once a second.
//!
//! ```no_run
//! use std::num::NonZeroUsize;
//! use std::path::Path;
//!
//! use kelva_faults::reader::EventReader;
//! use kelva_runtime::frame::Answer;
//!
//! let reader = EventReader::open(Path::new("node.db"))?;
//! let page = reader.after(0, NonZeroUsize::MAX)?;
//! for stored in &page.events {
//!     let subject = &stored.event.subject;
//!     match &stored.event.answer {
//!         Answer::Fault => println!("{} finds a fault of {}", subject.rule, subject.equipment),
//!         Answer::Clear => println!("{} finds none", subject.rule),
//!         Answer::NotEvaluated(reason) => println!("{} cannot say: {reason}", subject.rule),
//!     }
//! }
//! # Ok::<(), kelva_faults::store::StoreError>(())
//! ```

use std::num::NonZeroUsize;
use std::path::Path;

pub use kelva_base::journal::PageEnd;
use kelva_base::journal::{self, Body, PageOfKind, StoredEntry};
use kelva_base::store::Reader;
use rusqlite::Transaction;

use crate::event::StoredEvent;
use crate::journal::{RuleAnswered, read};
use crate::store::{self, Newest, StoreError};

const KIND: &str = RuleAnswered::KIND.name();

/// Reads the events while a recorder writes them, and changes nothing. Neither waits for the other.
///
/// The events are entries of the node journal, among those of every other kind, and their numbers are those of the journal.
/// So the number of one event can be far above that of the event before it, and nothing is missing between them. An entry
/// whose kind somebody has altered is no event any more, and neither is one that somebody has taken away. Nothing here tells
/// of either: the check of the whole journal does.
///
/// One thread at a time can use it. Open one for each that reads.
#[derive(Debug)]
pub struct EventReader(Reader);

/// Some events that follow one another, oldest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    /// The events.
    pub events: Vec<StoredEvent>,
    /// The highest number that any event had when this was read, and 0 when there was none. The journal can have higher
    /// ones, of other kinds.
    ///
    /// When it is higher than that of the last event here, there are more: ask again at once. When it is
    /// lower than the number that was asked for, the file is not the one that the number is from. Start
    /// again from 0: the events in it would never come otherwise.
    pub newest: u64,
    /// Why there are no more events here. At [`PageEnd::Damage`] the next one cannot be read, and asking for it is the error.
    pub end: PageEnd,
}

impl EventReader {
    /// The most events in one [`Page`].
    pub const LONGEST_PAGE: usize = journal::Reader::LONGEST_PAGE;

    /// Opens the file at `path`.
    ///
    /// # Errors
    ///
    /// [`StoreError`], such as [`StoreError::NoTable`] when no recorder has opened the file yet. A file
    /// that is not there is not made.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        store::open_to_read(path).map(Self)
    }

    #[cfg(test)]
    pub(crate) const fn reader_mut(&mut self) -> &mut Reader {
        &mut self.0
    }

    /// The events with a higher number than `sequence`, oldest first. With 0 they are those from the
    /// beginning.
    ///
    /// There are `limit` at most, and never more than [`LONGEST_PAGE`](Self::LONGEST_PAGE) or than about a megabyte.
    ///
    /// # Errors
    ///
    /// [`StoreError`]. A page ends before an event that cannot be read. When that is the next one, this is
    /// [`StoreError::Unreadable`] with its number: ask for those after it to go on without it.
    pub fn after(&self, sequence: u64, limit: NonZeroUsize) -> Result<Page, StoreError> {
        // Everything is of one moment.
        let page = |moment: &Transaction<'_>| journal::page_of_kind(moment, KIND, sequence, limit);
        let PageOfKind {
            entries,
            newest,
            mut end,
        } = self.0.read(page)?;
        let mut events = Vec::with_capacity(entries.len());
        for entry in &entries {
            match event(entry) {
                Ok(event) => events.push(event),
                Err(error) if events.is_empty() => return Err(error),
                Err(_) => {
                    end = PageEnd::Damage;
                    break;
                }
            }
        }
        Ok(Page {
            events,
            newest,
            end,
        })
    }

    /// The number of the newest event, also when that cannot be read, and 0 when there is none.
    ///
    /// # Errors
    ///
    /// [`StoreError`].
    pub fn newest(&self) -> Result<u64, StoreError> {
        // Nothing comes after it, and the page says all the same which one is the newest.
        let (last, one) = (u64::MAX, NonZeroUsize::MIN);
        let page = |moment: &Transaction<'_>| journal::page_of_kind(moment, KIND, last, one);
        Ok(self.0.read(page)?.newest)
    }

    /// The last event with a number that is not above `sequence`. `None` when there is none, so whoever goes back from event
    /// to event has come to the beginning.
    ///
    /// # Errors
    ///
    /// [`StoreError`]. When that event cannot be read this is [`StoreError::Unreadable`] with its number: ask from the number
    /// before it to go on without it.
    pub fn up_to(&self, sequence: u64) -> Result<Option<StoredEvent>, StoreError> {
        let last = |moment: &Transaction<'_>| journal::last_of_kind(moment, KIND, sequence);
        let entry = self.0.read(last)?;
        entry.as_ref().map(event).transpose()
    }

    /// The last event of every rule and equipment, in the order of their ids.
    ///
    /// It is the last thing that was stored and not what holds now: the node may have been down since, the
    /// rule may have stopped, and an event may wait for the disk. Ask the
    /// [`Monitor`](crate::recorder::Monitor) for that.
    ///
    /// # Errors
    ///
    /// [`StoreError`], and nothing of the list. It is [`StoreError::Unreadable`] when one of the events is damaged, missing or
    /// another one than the file says that it is.
    pub fn latest(&self) -> Result<Vec<StoredEvent>, StoreError> {
        self.0.read(|moment| {
            let rows = Newest::all(moment)?.into_iter();
            rows.map(|row| latest(moment, row)).collect()
        })
    }
}

/// The event that the row of a rule and equipment names.
fn latest(
    moment: &Transaction<'_>,
    (rule, equipment, newest): (String, String, Newest),
) -> Result<StoredEvent, StoreError> {
    let stored = event(&journal::entry_of_kind(moment, KIND, newest.entry)?)?;
    let subject = &stored.event.subject;
    let is_it = subject.rule == rule && subject.equipment.to_string() == equipment;
    if is_it && newest.is(&stored.event) {
        return Ok(stored);
    }
    Err(StoreError::Unreadable {
        sequence: newest.entry,
        what: "row",
    })
}

fn event(entry: &StoredEntry) -> Result<StoredEvent, StoreError> {
    let sequence = entry.sequence;
    read(entry).map_err(|what| StoreError::Unreadable { sequence, what })
}
