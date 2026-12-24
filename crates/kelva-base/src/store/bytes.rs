//! How many bytes the store puts on the disk.
//!
//! There are two figures, and nobody adds them up. What the stored changes have added to the write-ahead log is counted: the
//! pages of each commit, each with its header. What a checkpoint writes into the database is at most the pages of the log
//! that it has dealt with, because one page can be there many times and is written once.
//!
//! # When the log begins anew
//!
//! SQLite tells after each commit how many pages the log has. Once all of them are in the database, the next commit may
//! write from the beginning of the log again, and with as many pages or more the number does not show it. But SQLite gives
//! the header of the log two new numbers then, its salts, before it writes a page. So this reads them after each commit.
//!
//! # A large change
//!
//! SQLite keeps the pages of a change in memory until its commit. When there is no more room it writes some of them into the
//! log before that, and again in the same place when the change comes back to them. After the commit nobody can tell how
//! often. So from the first change with more than [`IN_MEMORY`] pages on, the number is [`Found::Estimated`], for the store
//! and for the writer of that change. The truth can be several times as much.
//!
//! # A change that is taken back
//!
//! It adds nothing to the number, but it can have written all the same, and then the number is estimated from there on too.
//! That is so for each one that the guard has ended, that the disk has failed or that had changed a row. Few of the last
//! kind are large. Nobody can tell which, so the number is meant to say too often that it is not exact, and never too seldom.
//! Two things can write pages and count no row: a statement of several rows that is refused at one of them, and an index
//! over a table that has rows. No change of the node does either.
//!
//! What another program does with the file is not told apart. The pages that it has added count with the next change of the
//! node.

use std::fs::File;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::Connection;

use super::files::{Files, LOG_HEADER, PAGE_HEADER, pages_of};
use crate::meter::{Found, Reason, Written};

/// The most pages of a change that are all in memory until its commit, for pages of 4 KiB as the store has them. SQLite
/// begins to write some before when 90 % of its cache of 2 MB have been changed, which is a little over 430.
pub(super) const IN_MEMORY: u64 = 400;

/// Where the salts are in the header of the log.
const SALTS_AT: u64 = 16;

/// What the header of the log has, and a new one has others.
type Salts = [u8; 8];

/// What the store has written since it was opened.
#[derive(Debug)]
pub(super) struct Bytes {
    /// The log, to read its header. SQLite has no lock on this file, so to close it takes none away. `None` when it could
    /// not be opened, and then nothing is known.
    log: Option<File>,
    page_size: u64,
    pub(super) into_the_log: Written,
    pub(super) into_the_database: Written,
    /// The log after the last commit. `None` when nobody knows how long it was.
    last: Mutex<Option<Length>>,
}

#[derive(Clone, Copy, Debug)]
struct Length {
    /// They mean nothing while there are no pages.
    salts: Salts,
    pages: u64,
}

/// How far the checkpoints of one log have come.
#[derive(Debug)]
pub(super) struct Moved {
    salts: Salts,
    pages: u64,
}

impl Bytes {
    /// Those of the store with these files. The log has as many `pages` now, of `page_size` bytes, and nobody writes yet.
    ///
    /// It never fails, because the store does its work without them too.
    pub(super) fn of(files: &Files, pages: u64, page_size: u64) -> Self {
        let is_its = |log: &File| {
            let found = log.metadata();
            found.is_ok_and(|found| (found.dev(), found.ino()) == files.number_of_log())
        };
        let bytes = Self {
            log: File::open(files.log()).ok().filter(is_its),
            page_size,
            into_the_log: Written::of(Found::Counted),
            into_the_database: Written::of(Found::AtMost),
            last: Mutex::default(),
        };
        let salts = bytes.salts();
        if bytes.log.is_none() || (pages > 0 && salts.is_none()) {
            bytes.into_the_log.is_lost(Reason::NotRead);
        } else {
            let salts = salts.unwrap_or_default();
            *bytes.last() = Some(Length { salts, pages });
        }
        bytes
    }

    /// The change that `writer` begins now.
    pub(super) const fn attempt<'store>(
        &'store self,
        writer: Option<&'store Written>,
    ) -> Attempt<'store> {
        Attempt {
            writers: [Some(&self.into_the_log), writer],
            is_counted: false,
        }
    }

    /// Counts a commit after which the log has `pages`, for `writer` as well when it has a number of its own. Whoever
    /// calls this has the turn to write, so no other commit of the node comes between.
    pub(super) fn committed(&self, pages: u64, writer: Option<&Written>) {
        let writers = [Some(&self.into_the_log), writer];
        let writers = writers.into_iter().flatten();
        // There is a page behind the header, so it was there, and without one the disk has not given it.
        let now = self.salts().map(|salts| Length { salts, pages });
        let last = std::mem::replace(&mut *self.last(), now);
        // The commit after such a one has nothing to begin from either.
        let (Some(now), Some(last)) = (now, last) else {
            writers.for_each(|writer| writer.is_lost(Reason::NotRead));
            return;
        };
        let is_new = last.pages == 0 || last.salts != now.salts;
        let (header, before) = if is_new {
            (LOG_HEADER, 0)
        } else {
            (0, last.pages)
        };
        let added = pages.saturating_sub(before);
        let bytes = header + added * (PAGE_HEADER + self.page_size);
        writers.for_each(|writer| {
            if added > IN_MEMORY {
                writer.is_estimated();
            }
            writer.add(bytes);
        });
    }

    /// Counts a checkpoint on `connection` that has succeeded. The log had `pages` when it ran, and `done` of them are in the
    /// database. `before` are the salts from before it.
    pub(super) fn moved(
        &self,
        connection: &Connection,
        before: Option<Salts>,
        (pages, done): (u64, u64),
        last: &mut Option<Moved>,
    ) {
        // A commit can begin the log anew before the checkpoint has read what is done, which is 0 then. The log is still the
        // same when it has not become shorter, and has the same salts after that.
        let is_shorter = !pages_of(connection).is_ok_and(|(now, _)| now >= pages);
        let same = before.filter(|before| !is_shorter && self.salts() == Some(*before));
        let Some(salts) = same else {
            *last = None;
            self.moved_at_most(pages);
            return;
        };
        let done_before = last.take().filter(|last| last.salts == salts);
        self.moved_at_most(done.saturating_sub(done_before.map_or(0, |last| last.pages)));
        *last = Some(Moved { salts, pages: done });
    }

    /// Counts a checkpoint on `connection` that has failed after it may have moved any page of the log. `before` are the
    /// salts from before it.
    pub(super) fn has_failed_to_move(&self, connection: &Connection, before: Option<Salts>) {
        match pages_of(connection) {
            // It only grows until it begins anew.
            Ok((pages, _)) if before.is_some() && self.salts() == before => {
                self.moved_at_most(pages);
            }
            _ => self.has_moved_any(),
        }
    }

    /// Counts what may have been any page that was ever in the log.
    fn has_moved_any(&self) {
        // The file keeps its length when the log begins anew, so there were never more.
        let length = self.log.as_ref().and_then(|log| log.metadata().ok());
        match length {
            Some(log) => self.moved_at_most(log.len() / (PAGE_HEADER + self.page_size)),
            None => self.into_the_database.is_lost(Reason::NotRead),
        }
    }

    /// Counts what is left to move when `connection` closes as the last one.
    pub(super) fn closes(&self, connection: &Connection) {
        match pages_of(connection) {
            Ok((pages, done)) => self.moved_at_most(pages.saturating_sub(done)),
            Err(_) => self.has_moved_any(),
        }
    }

    fn moved_at_most(&self, pages: u64) {
        self.into_the_database.add(pages * self.page_size);
    }

    /// `None` when the log has no header, or when the disk does not give it.
    pub(super) fn salts(&self) -> Option<Salts> {
        let mut salts = Salts::default();
        let log = self.log.as_ref()?;
        log.read_exact_at(&mut salts, SALTS_AT).ok()?;
        Some(salts)
    }

    fn last(&self) -> MutexGuard<'_, Option<Length>> {
        // It is set in one step.
        self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A change that runs. When this is dropped the numbers are estimated, unless it is known that they have everything.
#[derive(Debug)]
pub(super) struct Attempt<'store> {
    writers: [Option<&'store Written>; 2],
    /// Whether the change is stored, or was taken back and has written nothing. A panic leaves this as it was.
    pub(super) is_counted: bool,
}

impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        if !self.is_counted {
            let writers = self.writers.into_iter().flatten();
            writers.for_each(Written::is_estimated);
        }
    }
}
