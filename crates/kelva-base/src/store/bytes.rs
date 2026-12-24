//! How many bytes the store puts on the disk.
//!
//! There are two figures, and nobody adds them up. What goes into the write-ahead log is counted: the pages that each
//! commit has added to it, each with its header. What a checkpoint writes into the database is at most the pages of the log
//! that it has dealt with, because one page can be there many times and is written once.
//!
//! # When the log begins anew
//!
//! SQLite tells after each commit how many pages the log has. Once all of them are in the database, the next commit may
//! write from the beginning of the log again, and with as many pages or more the number does not show it. But SQLite gives
//! the header of the log two new numbers then, its salts, before it writes a page. So this reads them after each commit.
//!
//! # What is not counted
//!
//! - A change of more pages than SQLite keeps in memory, about 450 of 4 KiB, writes some of them into the log before its
//!   end. When it writes one of those again, SQLite does so in the same place, and here it counts once.
//! - What such a change has written before it was taken back. A smaller one has written nothing then.
//! - What another program does with the file. The pages that it has added count with the next change of the node.

use std::fs::File;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::Connection;

use super::StoreError;
use super::files::{Files, LOG_HEADER, PAGE_HEADER, pages_of};
use crate::meter::{Found, Reason, Written};

/// Where the salts are in the header of the log.
const SALTS_AT: u64 = 16;

/// What the header of the log has, and a new one has others.
type Salts = [u8; 8];

/// What the store has written since it was opened.
#[derive(Debug)]
pub(super) struct Bytes {
    /// The log, to read its header. SQLite has no lock on this file, so to close it takes none away.
    log: File,
    page_size: u64,
    pub(super) into_the_log: Written,
    pub(super) into_the_database: Written,
    /// The log after the last commit.
    last: Mutex<Length>,
}

#[derive(Debug)]
struct Length {
    /// `None` while the log is empty.
    salts: Option<Salts>,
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
    pub(super) fn of(files: &Files, pages: u64, page_size: u64) -> Result<Self, StoreError> {
        let log = File::open(files.log())?;
        let found = log.metadata()?;
        if (found.dev(), found.ino()) != files.number_of_log() {
            return Err(StoreError::Gone);
        }
        let bytes = Self {
            log,
            page_size,
            into_the_log: Written::of(Found::Counted),
            into_the_database: Written::of(Found::AtMost),
            last: Mutex::new(Length { salts: None, pages }),
        };
        let salts = bytes.salts();
        if pages > 0 && salts.is_none() {
            bytes.into_the_log.is_lost(Reason::NotRead);
        }
        bytes.last().salts = salts;
        Ok(bytes)
    }

    /// Counts a commit after which the log has `pages`, for `writer` as well when it has a number of its own. Whoever
    /// calls this has the turn to write, so no other commit of the node comes between.
    pub(super) fn committed(&self, pages: u64, writer: Option<&Written>) {
        let writers = [Some(&self.into_the_log), writer];
        let writers = writers.into_iter().flatten();
        let Some(salts) = self.salts() else {
            // There is a page behind the header, so it was there and the disk has not given it.
            writers.for_each(|writer| writer.is_lost(Reason::NotRead));
            return;
        };
        let mut last = self.last();
        let is_new = last.pages == 0 || last.salts != Some(salts);
        let before = if is_new { 0 } else { last.pages };
        *last = Length {
            salts: Some(salts),
            pages,
        };
        drop(last);
        let header = if is_new { LOG_HEADER } else { 0 };
        let added = pages.saturating_sub(before);
        let bytes = header + added * (PAGE_HEADER + self.page_size);
        writers.for_each(|writer| writer.add(bytes));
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

    /// Counts a checkpoint that has failed after it may have moved any page of the log.
    pub(super) fn has_failed_to_move(&self) {
        match self.log.metadata() {
            // The file keeps its length when the log begins anew, so there were never more.
            Ok(log) => self.moved_at_most(log.len() / (PAGE_HEADER + self.page_size)),
            Err(_) => self.into_the_database.is_lost(Reason::NotRead),
        }
    }

    /// Counts what is left to move when `connection` closes as the last one.
    pub(super) fn closes(&self, connection: &Connection) {
        match pages_of(connection) {
            Ok((pages, done)) => self.moved_at_most(pages.saturating_sub(done)),
            Err(_) => self.has_failed_to_move(),
        }
    }

    fn moved_at_most(&self, pages: u64) {
        self.into_the_database.add(pages * self.page_size);
    }

    /// `None` when the log has no header, or when the disk does not give it.
    pub(super) fn salts(&self) -> Option<Salts> {
        let mut salts = Salts::default();
        let read = self.log.read_exact_at(&mut salts, SALTS_AT);
        read.ok().map(|()| salts)
    }

    fn last(&self) -> MutexGuard<'_, Length> {
        // It is set in one step.
        self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
