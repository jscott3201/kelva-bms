//! Stores the changes of the parts in the [journal](super::journal), on a thread of its own.
//!
//! The supervisor puts an entry into a bounded queue and goes on. The thread tries once to store each of them. One that
//! the store does not take, or that found no room in the queue, is gone, and the next entry that is stored says how many
//! before it are missing. The supervisor sees that it was refused, and [a minute later](super::supervisor) there is another
//! one of the same part. The log has a line when an entry of a part is refused and one when the store has the next one of
//! it, and none for those in between. When the thread is gone, there is one more line for each part that changes, and none
//! for the tries after it.
//!
//! The last entry of the node is that of its stop, so the thread gives the journal back then. It goes on for as long as
//! the store takes what waits, and begins no try later than [a second](LAST_TRY) after the stop was called. A try that
//! fails then is its last. What still waits is counted, and the log says how many are missing. The step of the journal
//! has the time for this second, for a try at a busy store that began in it, and for the entry of the stop.

use std::io;
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError, channel, sync_channel};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kelva_base::clock::{Clock, MonotonicTime};
use kelva_base::journal::{Stamp, Stamps};
use tracing::{error, info};

use super::Part;
use super::journal::{Journal, Stopped};
use super::supervisor::Change;
use super::untold::Message;

/// How many entries wait for the store. A part has one on its way, and one more when it ends without being asked. So
/// there is room for every part.
const ROOM: usize = 64;

/// How long after the call of the stop a try may still begin. A disk that is only slow takes what waits in that time.
pub(super) const LAST_TRY: Duration = Duration::from_secs(1);

/// An entry that waits for the store.
struct Waiting {
    /// When it was made.
    stamp: Stamp,
    message: Message,
    /// How many found no room since the one before it.
    no_room_before: u64,
}

/// The call of the stop, as the thread sees it.
struct Stop {
    clock: Clock,
    called: OnceLock<MonotonicTime>,
}

impl Stop {
    fn call(&self) {
        // It is called once.
        let _ = self.called.set(self.clock.now().monotonic());
    }

    fn is_called(&self) -> bool {
        self.called.get().is_some()
    }

    /// Whether no try may begin any more.
    fn is_past_the_last_try(&self) -> bool {
        let now = self.clock.now().monotonic();
        let called = self.called.get();
        called.is_some_and(|called| now > called.saturating_add(LAST_TRY))
    }
}

/// The end of the queue where the entries are put in.
pub(super) struct Entries {
    /// Where the thread gets its journal from.
    hand_over: Sender<Journal>,
    /// There once the journal is.
    stamps: Option<Stamps>,
    queue: SyncSender<Waiting>,
    /// How many found no room since the last one that did.
    no_room: u64,
    /// The parts of which the log says that nobody stores their changes. Nobody will again, so it says that once.
    without_keeper: Vec<Part>,
    stop: Arc<Stop>,
    keeper: JoinHandle<Option<Keeper>>,
}

impl Entries {
    /// Starts the thread, which waits for its [journal](Self::keep). `clock` tells it when a stop has no more time.
    ///
    /// # Errors
    ///
    /// What the operating system says when it gives no thread.
    pub(super) fn start(clock: Clock) -> io::Result<Self> {
        let (hand_over, journal) = channel();
        let (queue, waiting) = sync_channel(ROOM);
        let stop = Arc::new(Stop {
            clock,
            called: OnceLock::new(),
        });
        let called = Arc::clone(&stop);
        let keeps = move || {
            let mut keeper = Keeper {
                journal: journal.recv().ok()?,
                missing: 0,
            };
            keeper.run(&waiting, &called);
            Some(keeper)
        };
        let name = "kelva-entries".to_owned();
        Ok(Self {
            hand_over,
            stamps: None,
            queue,
            no_room: 0,
            without_keeper: Vec::new(),
            stop,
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

    /// Takes an entry that is made now. It never waits.
    pub(super) fn put(&mut self, message: Message) {
        let Some(stamps) = &self.stamps else {
            return;
        };
        let waiting = Waiting {
            stamp: stamps.now(),
            message,
            no_room_before: self.no_room,
        };
        let (message, is_full) = match self.queue.try_send(waiting) {
            Ok(()) => {
                self.no_room = 0;
                return;
            }
            Err(TrySendError::Full(refused)) => (refused.message, true),
            Err(TrySendError::Disconnected(refused)) => (refused.message, false),
        };
        self.no_room += 1;
        let Change { part, after, .. } = message.untold().change;
        if is_full {
            if message.known_refused() == 0 {
                error!(%part, %after, "too many changes wait, and the journal misses this one");
            }
        } else if !self.without_keeper.contains(&part) {
            self.without_keeper.push(part);
            error!(%part, %after, "nobody stores the changes any more, and the journal misses this one");
        }
    }

    /// Ends the thread and writes the last entry of this start. It may block, for [a second](LAST_TRY) and two tries at
    /// the store.
    ///
    /// The error says why the last entry is not stored, or that nobody knows whether it is.
    pub(super) fn stop(self, last: Stopped) -> Result<(), String> {
        self.stop.call();
        // The thread hears that nothing more comes.
        drop((self.hand_over, self.queue));
        let Ok(Some(keeper)) = self.keeper.join() else {
            return Err("the thread that had the journal died of a panic".to_owned());
        };
        let missing = keeper.missing + self.no_room;
        if missing > 0 {
            error!(missing, "the journal misses the last entries of the parts");
        }
        keeper.journal.stop(last)
    }
}

/// The end of the queue where the entries are stored.
struct Keeper {
    journal: Journal,
    /// How many entries were not stored since the last one that was. None says so yet.
    missing: u64,
}

impl Keeper {
    /// Stores each entry as it comes, and after the last try counts them only.
    fn run(&mut self, waiting: &Receiver<Waiting>, stop: &Stop) {
        let mut is_over = false;
        while let Ok(next) = waiting.recv() {
            is_over |= stop.is_past_the_last_try();
            if is_over {
                self.missing += next.no_room_before + 1;
            } else {
                let is_stored = self.store(next);
                is_over = !is_stored && stop.is_called();
            }
        }
    }

    /// Tries once, and gives whether the store took it. One of which nobody knows whether it is stored counts as
    /// refused.
    fn store(&mut self, waiting: Waiting) -> bool {
        let Waiting {
            stamp,
            message,
            no_room_before,
        } = waiting;
        self.missing += no_room_before;
        // Those before it went through here, or found no room.
        let untold = message.untold();
        let (change, refused) = (untold.change, untold.refused);
        let (part, after, held_back) = (change.part, change.after, untold.held_back());
        let stored = self
            .journal
            .part_changed(stamp, change, held_back, self.missing);
        if let Err(error) = stored {
            self.missing += 1;
            if refused == 0 {
                error!(%part, %after, error, "the journal misses a change of a part");
            }
            return false;
        }
        self.missing = 0;
        message.confirm();
        if refused > 0 {
            info!(%part, %after, held_back, refused, "the journal has the state of a part again");
        }
        true
    }
}

#[cfg(test)]
pub(super) mod tests;
