//! What SQLite has said on this thread.
//!
//! An I/O error ends a connection, also one that the closure of a change passes over. SQLite does not tell of it
//! afterwards: it keeps the code of the last call alone, and `rusqlite` does not give that. It only shows that a
//! transaction is over, and a full disk or an interrupt ends one as well. So each error of SQLite is counted when it becomes a
//! [`StoreError`](super::StoreError), which is what every crate makes of it.

use std::cell::Cell;

use rusqlite::ffi;

use super::plain_code;

thread_local! {
    static SAID: Cell<Said> = const { Cell::new(Said { io_errors: 0, full: 0, interrupted: 0, damaged: 0, unfinished: 0 }) };
}

/// How many errors of each kind there were on this thread. They are only counted up, so whoever compares two counts is
/// in nobody's way.
#[derive(Clone, Copy, Debug)]
pub(super) struct Said {
    io_errors: u64,
    full: u64,
    interrupted: u64,
    damaged: u64,
    unfinished: u64,
}

impl Said {
    pub(super) fn so_far() -> Self {
        SAID.get()
    }

    pub(super) fn note(error: &rusqlite::Error) {
        let mut said = SAID.get();
        said.io_errors += u64::from(is_io_error(error));
        said.full += u64::from(is(error, ffi::SQLITE_FULL));
        said.interrupted += u64::from(is(error, ffi::SQLITE_INTERRUPT));
        said.damaged += u64::from(is(error, ffi::SQLITE_CORRUPT) || is(error, ffi::SQLITE_NOTADB));
        let code = error.sqlite_error().map(|error| error.extended_code.get());
        said.unfinished += u64::from(code == Some(ffi::SQLITE_READONLY_ROLLBACK));
        SAID.set(said);
    }

    /// Whether there was an I/O error since.
    pub(super) fn had_io_error(self) -> bool {
        SAID.get().io_errors > self.io_errors
    }

    /// Whether the disk was full since.
    pub(super) fn was_full(self) -> bool {
        SAID.get().full > self.full
    }

    /// Whether a statement was ended from outside since. Only the [guard](super::guard) does that.
    pub(super) fn was_interrupted(self) -> bool {
        SAID.get().interrupted > self.interrupted
    }

    /// Whether a file was damaged or no database since.
    pub(super) fn was_damaged(self) -> bool {
        SAID.get().damaged > self.damaged
    }

    /// Whether a file had the journal of a program that was killed in the middle of a change, and could only be read, since.
    pub(super) fn was_unfinished(self) -> bool {
        SAID.get().unfinished > self.unfinished
    }
}

/// Whether the disk failed, whatever it was asked for. A full one has not.
pub(super) fn is_io_error(error: &rusqlite::Error) -> bool {
    is(error, ffi::SQLITE_IOERR)
}

fn is(error: &rusqlite::Error, code: i32) -> bool {
    let error = error.sqlite_error();
    error.is_some_and(|error| plain_code(error.extended_code.get()) == code)
}
