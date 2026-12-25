//! Stores the changes of the parts, the overruns of the scan threads and what becomes of the clock in the [journal](super::journal), on a thread of
//! its own.
//!
//! The supervisor puts an entry into a bounded queue and goes on. The thread tries once to store each of them. One that
//! the store does not take, or that found no room in the queue, is gone, and the next entry of a part that is stored says
//! how many of the parts before it are missing. The supervisor sees that it was refused, and [a minute
//! later](super::supervisor) there is another one of the same part or scan thread. The log has a line when an entry of a
//! part is refused and one when the store has the next one of it, and none for those in between. When the thread is gone,
//! there is one more line for each part that changes, and none for the tries after it.
//!
//! An entry has the time when it was put into the queue. As each is tried once, its own try never makes one late. One that
//! waited while a try for an entry before it failed is late, and a moment in the queue makes none late.
//!
//! The last entry of the node is that of its stop, so the thread gives the journal back then. It goes on for as long as
//! the store takes what waits, and begins no try later than [a second](LAST_TRY) after the stop was called. A try that
//! fails then is its last. What still waits is counted, and the log says how many are missing. The step of the journal
//! has the time for this second, for a try at a busy store that began in it, and for the entry of the stop.

use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError, channel, sync_channel};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kelva_base::clock::{Clock, MonotonicTime};
use kelva_base::journal::{Body, Stamp, Stamps};
use kelva_runtime::journal::ScanOverran;
use kelva_runtime::scan::Overran;
use tracing::{error, info};

use super::Part;
use super::journal::{Journal, PartChanged, Stopped};
use super::supervisor::Change;
use super::timekeeping::entries::{self as clock, ClockStepped, ClockTrustChanged, Steps};
use super::untold::{Message, News, Untold};

/// How many entries wait for the store. A scan thread has one, the clock has two, or three at a stop, and most parts have
/// one or two. Only one that fails, and can be parked for it, has [more](MOST_OF_ONE_PART). So there is room for all of them.
const ROOM: usize = 64;

/// How many entries of one part wait at most. A part that fails every few minutes has one for each failure, and the store
/// may say nothing for hours. The next one finds no room then, so that the other parts, the scan threads and the clock do.
const MOST_OF_ONE_PART: usize = 8;

/// How long after the call of the stop a try may still begin. A disk that is only slow takes what waits in that time.
pub(super) const LAST_TRY: Duration = Duration::from_secs(1);

/// An entry that is to be stored.
pub(super) enum Telling {
    /// Of the changes of a part.
    Part(Message<Change>),
    /// Of the overruns of the scan thread with this name.
    Scan(String, Message<Overran>),
    /// Of the steps of the clock.
    Steps(Message<Steps>),
    /// Of the changes of the trust in the clock.
    Trust(Message<clock::Change>),
}

/// An entry that waits for the store.
struct Waiting {
    /// When it was made.
    stamp: Stamp,
    telling: Telling,
    /// How many of the parts found no room since the one before it.
    no_room_before: u64,
    /// How many tries had failed when it was made.
    failed_before: u64,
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
    /// How many of the parts found no room since the last one that did.
    no_room: u64,
    /// How many tries have failed. The thread counts them.
    failed: Arc<AtomicU64>,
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
        let failed = Arc::<AtomicU64>::default();
        let counts = Arc::clone(&failed);
        let keeps = move || {
            let mut keeper = Keeper {
                journal: journal.recv().ok()?,
                missing: 0,
                failed: counts,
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
            failed,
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
    pub(super) fn put(&mut self, telling: Telling) {
        let Some(stamps) = &self.stamps else {
            return;
        };
        let waiting = Waiting {
            stamp: stamps.now(),
            telling,
            no_room_before: self.no_room,
            failed_before: self.failed.load(Ordering::Acquire),
        };
        let has_its_share = matches!(
            &waiting.telling,
            Telling::Part(message) if message.before_it() >= MOST_OF_ONE_PART
        );
        let sent = match has_its_share {
            true => Err(TrySendError::Full(waiting)),
            false => self.queue.try_send(waiting),
        };
        let (refused, is_full) = match sent {
            Ok(()) => {
                self.no_room = 0;
                return;
            }
            Err(TrySendError::Full(refused)) => (refused, true),
            Err(TrySendError::Disconnected(refused)) => (refused, false),
        };
        let why = match is_full {
            true => "too many entries wait",
            false => "nobody stores the entries any more",
        };
        let message = match refused.telling {
            Telling::Part(message) => message,
            Telling::Scan(thread, message) => {
                misses_overruns(&thread, &message.untold(), why);
                return;
            }
            Telling::Steps(message) => return misses_the_clock(STEPS, &message.untold(), why),
            Telling::Trust(message) => return misses_the_clock(TRUST, &message.untold(), why),
        };
        self.no_room += 1;
        let Change { part, after, .. } = message.untold().news;
        if is_full {
            if !message.is_known_to_miss_one() {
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

/// The line for the first entry of the overruns of a thread that is not stored, and for none after it.
fn misses_overruns(thread: &str, untold: &Untold<Overran>, error: &str) {
    if untold.refused == 0 {
        let Overran { runs, frames, .. } = untold.news;
        error!(
            thread,
            runs, frames, error, "the journal misses the overruns of a scan thread"
        );
    }
}

/// What the log calls the two kinds of entries of the clock.
const STEPS: &str = "the steps of the clock";
const TRUST: &str = "the trust in the clock";

/// The line for an entry of the clock that is not stored, and for none that has nothing new.
fn misses_the_clock<N: News>(of: &str, untold: &Untold<N>, error: &str) {
    if untold.is_untried {
        error!(of, error, "the journal misses an entry of the clock");
    }
}

/// The end of the queue where the entries are stored.
struct Keeper {
    journal: Journal,
    /// How many entries of the parts were not stored since the last one that was. None says so yet.
    missing: u64,
    /// How many tries have failed.
    failed: Arc<AtomicU64>,
}

impl Keeper {
    /// Stores each entry as it comes, and after the last try counts them only.
    fn run(&mut self, waiting: &Receiver<Waiting>, stop: &Stop) {
        let mut is_over = false;
        while let Ok(next) = waiting.recv() {
            is_over |= stop.is_past_the_last_try();
            if is_over {
                let is_of_a_part = matches!(next.telling, Telling::Part(_));
                self.missing += next.no_room_before + u64::from(is_of_a_part);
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
            telling,
            no_room_before,
            failed_before,
        } = waiting;
        self.missing += no_room_before;
        let is_late = self.failed.load(Ordering::Relaxed) > failed_before;
        match telling {
            Telling::Part(message) => self.store_change(stamp, is_late, message),
            Telling::Scan(thread, message) => self.store_overran(stamp, is_late, thread, message),
            Telling::Steps(message) => {
                let body = ClockStepped::from(&message.untold());
                self.store_of_the_clock(STEPS, stamp, is_late, message, body)
            }
            Telling::Trust(message) => {
                let body = ClockTrustChanged::from(&message.untold());
                self.store_of_the_clock(TRUST, stamp, is_late, message, body)
            }
        }
    }

    fn store_change(&mut self, stamp: Stamp, is_late: bool, message: Message<Change>) -> bool {
        // Those before it went through here, or found no room.
        let untold = message.untold();
        let (change, refused) = (untold.news, untold.refused);
        let (part, after, held_back) = (change.part, change.after, untold.held_back());
        let body = PartChanged::of(change, held_back, self.missing);
        if let Err(error) = self.write(stamp, is_late, body) {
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

    fn store_overran(
        &mut self,
        stamp: Stamp,
        is_late: bool,
        thread: String,
        message: Message<Overran>,
    ) -> bool {
        let untold = message.untold();
        let body = ScanOverran::of(thread.clone(), &untold.news, stamp.monotonic());
        if let Err(error) = self.write(stamp, is_late, body) {
            misses_overruns(&thread, &untold, &error);
            return false;
        }
        message.confirm();
        let (frames, refused) = (untold.news.frames, untold.refused);
        if refused > 0 {
            info!(
                thread,
                frames, refused, "the journal has the overruns of a scan thread again"
            );
        }
        true
    }

    fn store_of_the_clock<N: News>(
        &mut self,
        of: &str,
        stamp: Stamp,
        is_late: bool,
        message: Message<N>,
        body: impl Body,
    ) -> bool {
        let untold = message.untold();
        if let Err(error) = self.write(stamp, is_late, body) {
            misses_the_clock(of, &untold, &error);
            return false;
        }
        message.confirm();
        let refused = untold.refused;
        if refused > 0 {
            info!(of, refused, "the journal has an entry of the clock again");
        }
        true
    }

    fn write(&mut self, stamp: Stamp, is_late: bool, body: impl Body) -> Result<(), String> {
        let written = self.journal.write(stamp, is_late, body);
        if written.is_err() {
            // Before anybody hears that this one was refused. An entry that is made after that has not waited for it.
            self.failed.fetch_add(1, Ordering::Release);
        }
        written
    }
}

#[cfg(test)]
pub(super) mod tests;
