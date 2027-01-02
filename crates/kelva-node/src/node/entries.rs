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
//! # The last entries
//!
//! The last entry of the node is that of its stop, so the thread gives the journal back then. It goes on for as long as
//! the store takes what waits, and begins no try later than [a second](LAST_TRY) after the stop was called. A try that
//! begins after the call and fails is its last. One that was already running then is not, and the next entry is still tried.
//! The step of the journal has the time for this second, for a try at a busy store that began in it, and for the entry of
//! the stop.
//!
//! Some of the last entries are made by the stop itself, of what the scan threads and the clock have told since the last
//! look. So the stop is [called](Entries::call_the_stop) before these are put into the queue, and the second counts from
//! there. That is a moment before the step of the journal begins, because nothing waits in between. An entry that is made
//! earlier in the stop, such as that of a part which is found dead while the claims are released, comes before the call. It
//! can still be refused in the pause after an error of the disk, and then it is counted like any other.
//!
//! After an error of the disk the [writer](kelva_base::store::Writer) leaves the store alone for a while and refuses every
//! change with the last error. That holds while the node runs. Nobody tries again after a stop, so two tries [ask the store
//! itself](kelva_base::store::Writer::pass_over_the_pause) then, whatever that pause says: the first that begins after the
//! call, and the one of the stop's entry.
//!
//! The entry of the stop says how many entries the journal misses, and so does the log. One counts when it was not stored
//! and no entry that was made after it and is stored has told of it. The next one of any part tells how many of the parts
//! are missing. The next one of the same scan thread, of the steps of the clock or of the trust in it has all that was
//! untold of its own. So each of these has [a count of its own](Missing), and an entry that is stored takes away only what
//! was made before it.

use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError, channel, sync_channel};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use kelva_base::clock::{Clock, MonotonicTime};
use kelva_base::journal::{Body, Stamp, Stamps};
use kelva_base::supervision::Thread;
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

impl Telling {
    /// Whose entry it is. Without a wildcard, so that whoever adds a kind says it, and the stop counts that kind too.
    fn source(&self) -> Source {
        match self {
            Self::Part(_) => Source::Parts,
            Self::Scan(thread, _) => Source::Scan(thread.clone()),
            Self::Steps(_) => Source::Steps,
            Self::Trust(_) => Source::Trust,
        }
    }
}

/// Whose entries tell of each other: each has, or counts, what the ones before it were to tell and did not.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Source {
    /// All parts together.
    Parts,
    /// The scan thread with this name.
    Scan(String),
    /// The steps of the clock.
    Steps,
    /// The trust in the clock.
    Trust,
}

/// How many entries of each source are missing and have no later one that tells of them. It counts the tries.
#[derive(Default)]
struct Missing(HashMap<Source, u64>);

impl Missing {
    fn add(&mut self, source: Source, entries: u64) {
        *self.0.entry(source).or_default() += entries;
    }

    /// Takes away those of `source`, for an entry that was made after them.
    fn take(&mut self, source: &Source) -> u64 {
        self.0.remove(source).unwrap_or(0)
    }

    /// Of all sources together.
    fn sum(&self) -> u64 {
        self.0.values().sum()
    }
}

/// An entry that waits for the store.
struct Waiting {
    /// When it was made.
    stamp: Stamp,
    telling: Telling,
    /// How many of its source found no room since the one before it.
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
    /// The first call counts.
    fn call(&self) {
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
    /// Those that found no room since the last one of their source that did, or were made before there was a journal.
    no_room: Missing,
    /// How many tries have failed. The thread counts them.
    failed: Arc<AtomicU64>,
    /// The parts of which the log says that nobody stores their changes. Nobody will again, so it says that once.
    without_keeper: Vec<Part>,
    stop: Arc<Stop>,
    thread: Thread,
    /// Has what the thread gives back as its last step. One that died, or never had a journal, gives nothing.
    keeper: Receiver<Keeper>,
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
        let (give_back, keeper) = channel();
        let keeps = move || {
            let Ok(journal) = journal.recv() else {
                return;
            };
            let mut keeper = Keeper {
                journal,
                missing: Missing::default(),
                failed: counts,
            };
            keeper.run(&waiting, &called);
            let _ = give_back.send(keeper);
        };
        Ok(Self {
            hand_over,
            stamps: None,
            queue,
            no_room: Missing::default(),
            failed,
            without_keeper: Vec::new(),
            stop,
            thread: Thread::spawn("kelva-entries", keeps)?,
            keeper,
        })
    }

    /// Gives the journal of this start, before the first part runs that can fail.
    pub(super) fn keep(&mut self, journal: Journal) {
        self.stamps = Some(journal.stamps());
        // The thread waits for it, and has never ended before.
        let _ = self.hand_over.send(journal);
    }

    /// Tells the thread that the node stops. A try that begins after this asks the store itself, and [the last
    /// second](LAST_TRY) counts from here. The supervisor calls it before it puts in what the stop has still found.
    pub(super) fn call_the_stop(&self) {
        self.stop.call();
    }

    /// Whether there is a journal.
    pub(super) fn has_journal(&self) -> bool {
        self.stamps.is_some()
    }

    /// Takes an entry that is made now. It never waits. One that is made before there is a [journal](Self::keep) is gone, and
    /// is counted like one that finds no room.
    pub(super) fn put(&mut self, telling: Telling) {
        let source = telling.source();
        let Some(stamps) = &self.stamps else {
            self.no_room.add(source, 1);
            return;
        };
        let waiting = Waiting {
            stamp: stamps.now(),
            telling,
            no_room_before: self.no_room.take(&source),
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
            Ok(()) => return,
            Err(TrySendError::Full(refused)) => (refused, true),
            Err(TrySendError::Disconnected(refused)) => (refused, false),
        };
        self.no_room.add(source, refused.no_room_before + 1);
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
    /// the store. That holds also when nobody has [called the stop](Self::call_the_stop) before, because this does it then.
    ///
    /// The error says why the last entry is not stored, or that nobody knows whether it is.
    pub(super) fn stop(self, mut last: Stopped) -> Result<(), String> {
        self.call_the_stop();
        // The thread hears that nothing more comes.
        drop((self.hand_over, self.queue));
        // When it died, it has given nothing back.
        let _ = self.thread.join();
        let Ok(keeper) = self.keeper.recv() else {
            return Err("the thread that had the journal died of a panic".to_owned());
        };
        let missing = keeper.missing.sum() + self.no_room.sum();
        if missing > 0 {
            error!(missing, "the journal misses the last entries");
        }
        last.not_stored_before = missing;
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
    /// Those that were not stored since the last one of their source that was. None says so yet.
    missing: Missing,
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
                let source = next.telling.source();
                self.missing.add(source, next.no_room_before + 1);
                continue;
            }
            // Asked before the try, because one that already runs when the stop is called is not the last.
            let begins_after_the_call = stop.is_called();
            if begins_after_the_call {
                // Only the first one can find a pause. When it is stored there is none any more, and else it is the last.
                self.journal.writer.pass_over_the_pause();
            }
            let is_stored = self.store(next);
            is_over = begins_after_the_call && !is_stored;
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
        let source = telling.source();
        let missing = self.missing.take(&source) + no_room_before;
        let is_late = self.failed.load(Ordering::Relaxed) > failed_before;
        let is_stored = match telling {
            Telling::Part(message) => self.store_change(stamp, is_late, message, missing),
            Telling::Scan(thread, message) => self.store_overran(stamp, is_late, thread, message),
            Telling::Steps(message) => {
                let body = ClockStepped::from(&message.untold());
                self.store_of_the_clock(STEPS, stamp, is_late, message, body)
            }
            Telling::Trust(message) => {
                let body = ClockTrustChanged::from(&message.untold());
                self.store_of_the_clock(TRUST, stamp, is_late, message, body)
            }
        };
        if !is_stored {
            self.missing.add(source, missing + 1);
        }
        is_stored
    }

    /// `missing` are the entries of the parts before this one that the journal misses.
    fn store_change(
        &mut self,
        stamp: Stamp,
        is_late: bool,
        message: Message<Change>,
        missing: u64,
    ) -> bool {
        // Those before it went through here, or found no room.
        let untold = message.untold();
        let (change, refused) = (untold.news, untold.refused);
        let (part, after, held_back) = (change.part, change.after, untold.held_back());
        let body = PartChanged::of(change, held_back, missing);
        if let Err(error) = self.write(stamp, is_late, body) {
            if refused == 0 {
                error!(%part, %after, error, "the journal misses a change of a part");
            }
            return false;
        }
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
