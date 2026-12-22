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

use rusqlite::{Connection, Params, Transaction, params};

use crate::event::StoredEvent;
use crate::store::{self, COLUMNS, SHAPE, StoreError};

/// Reads the events while a recorder writes them, and changes nothing. Neither waits for the other.
///
/// One thread at a time can use it. Open one for each that reads.
#[derive(Debug)]
pub struct EventReader(Connection);

/// Some events that follow one another, oldest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    /// The events.
    pub events: Vec<StoredEvent>,
    /// The highest number that any event had when this was read, and 0 when there was none.
    ///
    /// When it is higher than that of the last event here, there are more: ask again at once. When it is
    /// lower than the number that was asked for, the file is not the one that the number is from. Start
    /// again from 0: the events in it would never come otherwise.
    pub newest: u64,
}

impl EventReader {
    /// The most events in one [`Page`].
    pub const LONGEST_PAGE: usize = 1000;

    /// Opens the file at `path`.
    ///
    /// # Errors
    ///
    /// [`StoreError`], such as [`StoreError::NoTable`] when no recorder has opened the file yet. A file
    /// that is not there is not made.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        store::open_to_read(path).map(Self)
    }

    /// The events with a higher number than `sequence`, oldest first. With 0 they are those from the
    /// beginning.
    ///
    /// There are `limit` at most, and never more than [`LONGEST_PAGE`](Self::LONGEST_PAGE).
    ///
    /// # Errors
    ///
    /// [`StoreError`]. A page ends before an event that cannot be read. When that is the next one, this is
    /// [`StoreError::Unreadable`] with its number: ask for those after it to go on without it.
    pub fn after(&self, sequence: u64, limit: NonZeroUsize) -> Result<Page, StoreError> {
        // SQLite's numbers end before those of the type. No event is beyond them.
        let sequence = i64::try_from(sequence).unwrap_or(i64::MAX);
        let limit = limit.get().min(Self::LONGEST_PAGE);
        // Both are of one moment.
        let moment = self.0.unchecked_transaction()?;
        let (events, stopped_by) = events(
            &moment,
            "WHERE sequence > ? ORDER BY sequence LIMIT ?",
            params![sequence, i64::try_from(limit).unwrap_or(i64::MAX)],
        )?;
        if let Some(error) = stopped_by
            && events.is_empty()
        {
            return Err(error);
        }
        let newest: Option<i64> =
            moment.query_row("SELECT max(sequence) FROM faults_event", [], |row| {
                row.get(0)
            })?;
        Ok(Page {
            events,
            newest: newest.map_or(0, i64::unsigned_abs),
        })
    }

    /// The last event of every rule and equipment, in the order of their ids.
    ///
    /// It is the last thing that was stored and not what holds now: the node may have been down since, the
    /// rule may have stopped, and an event may wait for the disk. Ask the
    /// [`Monitor`](crate::recorder::Monitor) for that.
    ///
    /// # Errors
    ///
    /// [`StoreError`], and nothing of the list.
    pub fn latest(&self) -> Result<Vec<StoredEvent>, StoreError> {
        let moment = self.0.unchecked_transaction()?;
        let (events, stopped_by) = events(
            &moment,
            "WHERE sequence IN (SELECT max(sequence) FROM faults_event GROUP BY rule, equipment) \
             ORDER BY rule, equipment",
            [],
        )?;
        stopped_by.map_or(Ok(events), Err)
    }
}

/// The events up to the first one that cannot be read, and the error of that one.
fn events(
    moment: &Transaction,
    which: &str,
    parameters: impl Params,
) -> Result<(Vec<StoredEvent>, Option<StoreError>), StoreError> {
    let why = |error| store::why(moment, error);
    let statement = moment.prepare(&format!("SELECT {COLUMNS} FROM faults_event {which}"));
    let mut statement = statement.map_err(why)?;
    let mut rows = statement.query(parameters).map_err(why)?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().map_err(why)? {
        match store::read(row) {
            Ok(event) => events.push(event),
            // The row may be as the node wrote it. Whoever went on after it would never get the event.
            Err(_) if SHAPE.is_altered(moment) => return Err(StoreError::OtherShape(SHAPE.name)),
            Err(error) => return Ok((events, Some(error))),
        }
    }
    Ok((events, None))
}
