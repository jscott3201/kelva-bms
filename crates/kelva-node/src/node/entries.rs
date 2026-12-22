//! Stores the changes of the parts in the [journal](super::journal), on a thread of its own.
//!
//! The supervisor puts a change into a bounded queue and goes on. The thread tries once to store each of them. One that
//! the store does not take, or that found no room in the queue, has a line in the log, and the next entry that is stored
//! says how many before it are missing.
//!
//! The last entry of the node is that of its stop, so the thread gives the journal back then. The try that runs at that
//! moment, or else one more, is its last. What still waits after it is counted, and the log says how many are missing.
//! A try takes 5 s at most, and so does that for the entry of the stop. The step of the journal has the time for both.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError, channel, sync_channel};
use std::thread::{self, JoinHandle};

use kelva_base::journal::{Stamp, Stamps};
use tracing::error;

use super::journal::{Journal, Stopped};
use super::supervisor::Change;

/// How many changes wait for the store. A part has one entry a minute, so there is room for some minutes of a disk that
/// hangs, also when every part keeps changing.
const ROOM: usize = 64;

/// A change that waits for the store.
struct Waiting {
    /// When it was.
    stamp: Stamp,
    change: Change,
    /// How many of the part before it were [held back](super::supervisor).
    held_back: u64,
    /// How many found no room since the one before it.
    no_room_before: u64,
}

/// The end of the queue where the changes are put in.
pub(super) struct Entries {
    /// Where the thread gets its journal from.
    hand_over: Sender<Journal>,
    /// There once the journal is.
    stamps: Option<Stamps>,
    queue: SyncSender<Waiting>,
    /// How many found no room since the last one that did.
    no_room: u64,
    is_ending: Arc<AtomicBool>,
    keeper: JoinHandle<Option<Keeper>>,
}

impl Entries {
    /// Starts the thread, which waits for its [journal](Self::keep).
    ///
    /// # Errors
    ///
    /// What the operating system says when it gives no thread.
    pub(super) fn start() -> io::Result<Self> {
        let (hand_over, journal) = channel();
        let (queue, waiting) = sync_channel(ROOM);
        let is_ending = Arc::new(AtomicBool::new(false));
        let ends = Arc::clone(&is_ending);
        let keeps = move || {
            let mut keeper = Keeper {
                journal: journal.recv().ok()?,
                missing: 0,
            };
            keeper.run(&waiting, &ends);
            Some(keeper)
        };
        let name = "kelva-entries".to_owned();
        Ok(Self {
            hand_over,
            stamps: None,
            queue,
            no_room: 0,
            is_ending,
            keeper: thread::Builder::new().name(name).spawn(keeps)?,
        })
    }

    /// Gives the journal of this start, before the first part runs that can fail.
    pub(super) fn keep(&mut self, journal: Journal) {
        self.stamps = Some(journal.stamps());
        // The thread waits for it, and has never ended before.
        let _ = self.hand_over.send(journal);
    }

    /// Whether there is a journal.
    pub(super) fn has_journal(&self) -> bool {
        self.stamps.is_some()
    }

    /// Takes a change that happens now. It never waits.
    pub(super) fn put(&mut self, change: Change, held_back: u64) {
        let Some(stamps) = &self.stamps else {
            return;
        };
        let waiting = Waiting {
            stamp: stamps.now(),
            change,
            held_back,
            no_room_before: self.no_room,
        };
        let (part, after) = (change.part, change.after);
        match self.queue.try_send(waiting) {
            Ok(()) => {
                self.no_room = 0;
                return;
            }
            Err(TrySendError::Full(_)) => {
                error!(%part, %after, "too many changes wait, and the journal misses this one");
            }
            Err(TrySendError::Disconnected(_)) => {
                error!(%part, %after, "nobody stores the changes any more, and the journal misses this one");
            }
        }
        self.no_room += 1;
    }

    /// Ends the thread and writes the last entry of this start. It may block, for two tries at the store.
    ///
    /// The error says why the last entry is not stored, or that nobody knows whether it is.
    pub(super) fn stop(self, last: Stopped) -> Result<(), String> {
        self.is_ending.store(true, Ordering::Release);
        // The thread hears that nothing more comes.
        drop((self.hand_over, self.queue));
        let Ok(Some(keeper)) = self.keeper.join() else {
            return Err("the thread that had the journal died of a panic".to_owned());
        };
        let missing = keeper.missing + self.no_room;
        if missing > 0 {
            error!(missing, "the journal misses the last changes of the parts");
        }
        keeper.journal.stop(last)
    }
}

/// The end of the queue where the changes are stored.
struct Keeper {
    journal: Journal,
    /// How many changes were not stored since the last one that was. No entry says so yet.
    missing: u64,
}

impl Keeper {
    fn run(&mut self, waiting: &Receiver<Waiting>, is_ending: &AtomicBool) {
        while let Ok(next) = waiting.recv() {
            self.store(next);
            if is_ending.load(Ordering::Acquire) {
                let rest = waiting.try_iter().map(|it| it.no_room_before + 1);
                self.missing += rest.sum::<u64>();
                return;
            }
        }
    }

    /// Tries once. Of a change of which nobody knows whether it is stored, the next entry says that it is not.
    fn store(&mut self, waiting: Waiting) {
        let Waiting {
            stamp,
            change,
            held_back,
            no_room_before,
        } = waiting;
        self.missing += no_room_before;
        let missing = self.missing;
        match self.journal.part_changed(stamp, change, held_back, missing) {
            Ok(()) => self.missing = 0,
            Err(error) => {
                self.missing += 1;
                let (part, after) = (change.part, change.after);
                error!(%part, %after, error, "the journal misses a change of a part");
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
