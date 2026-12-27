//! Takes the records of the frames, finds the changes and stores them.
//!
//! A [`Backlog`] is there for one rule on one piece of equipment for as long as the node runs. It has the end of the queue
//! behind the scan thread, and the events that wait for the disk. A [`Recorder`] has its [turn](Turn) at it, with a
//! connection to the store, and [a thread](Recorder::start) that empties the queue. The scan thread
//! never waits for it: what the queue has no room for is dropped there and counted.
//!
//! # A restart
//!
//! Nobody knows what happened while the node was down. So the first frame that a recorder sees is always
//! an event, also when it says what the last event of the session before it says, and its
//! [`session`](crate::event::AnswerEvent::session) is one higher.
//!
//! # A recorder that takes the place of another
//!
//! The thread can die, and it can hang at the disk. Whoever watches it then [ends its turn](Backlog::end_turn) and begins
//! [the next one](Backlog::next_turn). Neither waits for anything, also when the thread that is given up holds a lock.
//!
//! - **What waits goes on.** The next recorder stores the events that wait first, in their order and each in the session in
//!   which it was found. Then its own session begins, with a number above all of them. Its first frame is an event.
//! - **Each frame and each event is taken once.** Whatever is done with the backlog is done under its lock and with the
//!   number of the turn, and takes microseconds. A recorder whose turn is over gets nothing more out of it, and what it
//!   comes back with changes nothing there. No lock is held while the store works or while the thread waits for a frame.
//! - **A change that lands late is found.** The recorder stores a copy, and the event stays where it is until the answer is
//!   there. A hung commit can land before the next recorder has raised its
//!   [generation](kelva_base::store::ServiceWriter#its-generation), and never after that. The next one tries the same event,
//!   and hears that the store has it.
//! - **A panic loses one event at most,** which is the one that was being made of a frame. The next event counts it among
//!   those that are missing before it. One that was being stored is not lost and stays the first of those that wait. When it
//!   is what the thread dies of, every next recorder dies of it as well. Whoever begins the turns has to stop at some point.
//!
//! Between two recorders the queue fills, and the scan thread counts what it has no room for.
//!
//! # When the storage fails
//!
//! The disk can be full or fail, and another connection can keep the file locked. The thread then goes on
//! emptying the queue and finding the changes, and keeps the events in their order. About once a second it
//! tries to store the oldest again, so recording resumes by itself. After a change that
//! [the disk held up](kelva_base::store::ServiceWriter#whose-doing-it-was) the store is asked again a second later, and then
//! after pauses that are twice as long each time, up to a minute. The same holds for a generation that it does not take.
//!
//! A change that holds the store for too long because it computes is no fault of the disk but a defect of the recorder. The
//! thread ends after the first one, and [says why](Recording::own_trips). What waited is there for the next recorder.
//!
//! The recorder keeps [`MOST_WAITING`] events at
//! most: past that it gives up the oldest, because the newest say how things stand, and the next event that
//! is stored says how many are missing [before it](crate::event::Lost::events). While the storage works,
//! however slowly, it gives up none and leaves in the queue what it cannot keep.
//!
//! One try can take five seconds when the file is locked, and longer when the disk hangs. Frames wait in
//! the queue for that time, so give it room for at least ten. What it has no room for leaves a gap, and the
//! first frame after a gap is an event that [says how long it was](crate::event::Lost::frames).
//!
//! A file that may not be written to is refused when the [`Store`] opens. Taking that right away later does
//! not stop a store that is open; the next one is refused.
//!
//! A file that is deleted, moved or replaced under the recorder is [gone](Status::file_is_gone), and so is
//! one whose write-ahead log is: its events wait as for a full disk, and are stored when the very same files
//! are back at their paths. The recorder takes no other file that it finds there. Start the node again for
//! that. A file that somebody writes over is still the same file, and that is not noticed.
//!
//! Sometimes nobody can know whether an event was stored, because the file went away at that moment. It
//! waits like the others, and each try stores it only when it is not there. So no event is in the file twice. It counts as
//! stored only when the file says that it is the newest event of its rule and equipment, or that one which waits behind it
//! is.
//!
//! An event that is longer than the journal takes would never be stored. A rule that can have one
//! [does not run](crate::journal::longest_event_fits). Should there be one all the
//! same, it is given up at its turn, the ones behind it go on, and the next event counts it among those that are missing
//! before it. The log has a line at ERROR with its rule.
//!
//! # Late or not
//!
//! An event has the time at which the recorder found it, also when it is stored long after that. Its entry in the journal
//! is marked as recorded late when a try to store it has failed, when it waits behind one that had or for the
//! generation of the recorder, and when it was found by a recorder before the one that stores it. A moment in the queue is
//! not late. A second try that finds the event stored changes
//! nothing, so the mark is that of the try that has stored it.
//!
//! # A stop in order
//!
//! The last thing that a recorder does when it is [stopped](Recording::stop) is an entry of the journal that is no event. It
//! says when the rule last gave an answer, and how many frames were refused or are lost since its last event. The next
//! recorder is told that time, and not only the one in the last event.
//!
//! The releases of the claims wait for this stop. So the entry has one try, which waits a second at most for a busy store, and
//! none when [the time of the stop](STOP_LIMIT) could be over before that has ended. There is none either while an event
//! waits, and when the session is not known or has no event. The log says at INFO why. A recorder that was dropped, that has
//! ended before or whose turn is over leaves neither an entry nor a line. Without an entry the next one knows what the last
//! event says, as after a crash.
//!
//! # A store that is busy at the start
//!
//! The writer of the recorder is that of a [service](kelva_base::store::ServiceWriter). When the store does not take its
//! generation, the recorder runs all the same. It does not know its session then, and keeps the events as it does while
//! the storage fails. Once the store has taken it, they are stored as if the session had been known all the while.
//!
//! A recorder that is opened while another one runs takes its place, whatever rule and equipment they are for: the first
//! one stores nothing any more, and its thread ends.
//!
//! # The log
//!
//! Each event has one line at INFO, once it is stored. An event is a change of the answer, so an answer that stays
//! as it is has none, and neither has one that is given up for a store that fails, although it may be in the file when nobody
//! knew whether it was stored. A storage that fails is said by whoever reads the [`Status`].

mod backlog;
mod changes;
mod ending;
mod locks;
mod monitor;
mod turns;

use std::error::Error;
use std::fmt;
use std::io;
use std::iter;
use std::mem;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use kelva_base::store::{ChangeError, Done, Prepared, ServiceWriter, Store, Trips};
use kelva_base::supervision::{Heartbeat, Place, Thread};
use tracing::{error, info};

pub use self::backlog::{Backlog, Turn};
use self::backlog::{Look, Next};
use self::changes::Change;
pub use self::ending::STOP_LIMIT;
pub use self::monitor::{Monitor, Now, Status, Unknown, WriteError};
use crate::event::{AnswerEvent, Subject};
use crate::journal::answer_code;
use crate::store::{self, Newest, StoreError};

/// How many events wait at most while the storage fails.
pub const MOST_WAITING: usize = 1000;

/// How long the thread waits for a frame before it marks its heartbeat again, and tries again to store what waits.
const LONGEST_WAIT: Duration = Duration::from_secs(1);

/// How soon it looks for the next frame. The wait is twice as long each time, up to [`LOOK`]. It cannot sleep at the queue: a
/// recorder that is given up must not have the next frame in its hand.
const SOON: Duration = Duration::from_millis(1);

/// How long it waits at most between two looks for a frame, so this is how late it can find one.
const LOOK: Duration = Duration::from_millis(100);

/// Finds the changes in the frames of one rule on one piece of equipment, and stores them, for one [turn](Turn) at the
/// [`Backlog`].
#[derive(Debug)]
pub struct Recorder {
    turn: Turn,
    writer: ServiceWriter,
}

impl Recorder {
    fn open(store: &Store, turn: Turn) -> Result<Self, StoreError> {
        let writer = store::open_to_record(store)?;
        turn.takes_over();
        let mut recorder = Self { turn, writer };
        if let Some(Next::Session(subject)) = recorder.turn.act(|held| held.next()).flatten() {
            let learnt = recorder.learn_the_session(&subject);
            recorder.has_tried(Some(&learnt));
        }
        Ok(recorder)
    }

    /// Why it stores nothing yet: the store has not taken the generation of this recorder, or what it has of the sessions
    /// before cannot be read. `None` once it can. It tries again by itself.
    #[must_use]
    pub fn cannot_store(&self) -> Option<StoreError> {
        self.turn.act(|held| held.cannot_store()).flatten()
    }

    fn newest(&mut self, subject: &Subject) -> Result<Option<Newest>, StoreError> {
        self.writer.read(|moment| Newest::of(moment, subject))
    }

    /// Reads what the sessions before this one leave to know, for which the store has to have the generation.
    fn learn_the_session(&mut self, subject: &Subject) -> Result<(), StoreError> {
        let newest = self.newest(subject)?;
        let learnt = self.turn.act(|held| held.has_learnt(newest.as_ref()));
        learnt.unwrap_or(Ok(()))
    }

    /// Starts a thread that records until it is told to stop. It does nothing before it is told to
    /// [begin](Recording::begin).
    ///
    /// The thread marks `heartbeat` each time that it has looked at the queue and tried to store an event.
    ///
    /// # Errors
    ///
    /// When the operating system cannot start a thread.
    pub fn start(self, heartbeat: Heartbeat) -> io::Result<Recording> {
        let (tells, told) = channel();
        let backlog = self.turn.backlog().clone();
        let (trips, place) = (self.writer.trips(), self.writer.whereabouts());
        let worker = Worker {
            recorder: self,
            told,
            heartbeat,
            storage_fails: false,
            stops_since: None,
            has_its_last_try: false,
            longest_wait: LONGEST_WAIT,
        };
        let work = move || {
            // Without that nobody wants it any more.
            if worker.told.recv() == Ok(Told::Begin) {
                worker.run();
            }
        };
        Ok(Recording {
            thread: Thread::spawn("kelva-faults", work)?,
            tells,
            trips,
            place,
            backlog,
        })
    }

    /// Whether it stores nothing any more: its turn is over, or a change of its own doing has held the store for too long.
    fn is_done(&self) -> bool {
        self.turn.is_over() || self.writer.trips().own() > 0
    }

    /// Tries to store the oldest event that waits, or to learn the session while it is not known. `None` when there is
    /// nothing to do.
    ///
    /// It works on a copy, and no lock is held meanwhile. So it may come back when its turn is over, and then nothing
    /// becomes of what it found.
    fn store_next(&mut self) -> Option<Result<(), StoreError>> {
        let done = loop {
            match self.turn.act(|held| held.next())? {
                None => break None,
                Some(Next::Session(subject)) => break Some(self.learn_the_session(&subject)),
                Some(Next::Event(change)) => {
                    if let Some(insertion) = self.insertion(&change) {
                        break Some(self.store(&change, &insertion));
                    }
                }
            }
        };
        self.has_tried(done.as_ref());
        done
    }

    fn has_tried(&mut self, done: Option<&Result<(), StoreError>>) {
        let has_its_files = self.writer.has_its_files();
        let (file_is_gone, at) = (!has_its_files, self.turn.now());
        self.turn.act(|held| held.has_tried(done, file_is_gone, at));
    }

    /// The change that stores this event. Without one it is given up, and is no reason to keep those behind it.
    fn insertion(&self, change: &Change) -> Option<Prepared> {
        let Change {
            event,
            found,
            is_late,
            ..
        } = change;
        let insertion = store::insertion(event, found, self.turn.backlog().0.id, *is_late);
        insertion
            .inspect_err(|error| {
                if self.turn.act(|held| held.cannot_be_stored(change)).is_none() {
                    return;
                }
                let Subject {
                    rule, equipment, ..
                } = &event.subject;
                let answer = answer_code(&event.answer);
                error!(%error, rule, %equipment, answer, "a fault event cannot be stored and is given up");
            })
            .ok()
    }

    fn store(&mut self, change: &Change, insertion: &Prepared) -> Result<(), StoreError> {
        let event = &change.event;
        let number = match self.writer.change(insertion) {
            Ok(Done::Stored(number)) => number,
            Ok(Done::AlreadyThere) => {
                let newest = self.newest(&event.subject)?;
                let is_there = |newest: &Newest| self.turn.act(|held| held.is_there(event, newest));
                match newest {
                    Some(newest) if is_there(&newest).unwrap_or_default() => {
                        newest.is(event).then_some(newest.entry)
                    }
                    // Somebody has raised the row, or has taken it away since. This event may be in no entry.
                    newest => {
                        let sequence = newest.map_or(0, |newest| newest.entry);
                        return Err(StoreError::Unreadable {
                            sequence,
                            what: "row",
                        });
                    }
                }
            }
            Err(ChangeError::NotStored(error)) => {
                self.turn.act(|held| held.is_not_stored(change));
                return Err(error.into());
            }
            Err(ChangeError::NotKnown(error)) => return Err(error.into()),
        };
        // Whoever takes it off the list tells of it. After this turn that is the next recorder.
        if self.turn.act(|held| held.is_stored(change)).is_some() {
            tell(number, event);
        }
        Ok(())
    }
}

/// The one line of the log for an event, once it is stored. It has the number that the API gives the event, so whoever
/// reads the line finds the rest there.
fn tell(number: Option<u64>, event: &AnswerEvent) {
    let Subject {
        rule, equipment, ..
    } = &event.subject;
    let answer = answer_code(&event.answer);
    info!(event = number, rule, %equipment, answer, "a fault event is stored");
}

/// What the thread is told. When nobody can tell it anything any more it stops too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Told {
    Begin,
    /// To stop in order. This is when that was asked for.
    Stop(MonotonicTime),
}

/// The thread of a [`Recorder`].
///
/// Dropping this tells the thread to stop and does not wait for it. What was in the queue may then be lost
/// with the process, and the journal has [no entry](self#a-stop-in-order) of this stop.
#[derive(Debug)]
pub struct Recording {
    thread: Thread,
    tells: Sender<Told>,
    trips: Trips,
    place: Place,
    backlog: Backlog,
}

impl Recording {
    /// Lets the thread begin. It waits for nothing.
    pub fn begin(&self) {
        // One that is gone is seen as one that has ended.
        let _ = self.tells.send(Told::Begin);
    }

    /// Whether the thread has ended. Before [`stop`](Self::stop) was called, and while its turn goes on, that means that it
    /// died, that another writer has taken its place, or that it has [held the store](Self::own_trips) for too long. This
    /// waits for nothing.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        self.thread.has_ended()
    }

    /// How many of its changes were ended because they held the store for too long
    /// [by their own doing](kelva_base::store::ServiceWriter#whose-doing-it-was). The thread ends after the first one. Those
    /// that the disk held up are not among them. This waits for nothing.
    #[must_use]
    pub fn own_trips(&self) -> u64 {
        self.trips.own()
    }

    /// Whether the thread is in a call to the store now. When it is silent there, the disk holds it up. This waits for
    /// nothing.
    #[must_use]
    pub fn is_at_the_store(&self) -> bool {
        self.place.is_the_store()
    }

    /// What the rule says now, and whether its events get to the disk.
    #[must_use]
    pub fn monitor(&self) -> Monitor {
        self.backlog.monitor()
    }

    /// Stops the thread and waits for it. What is in the queue is recorded first, and everything that
    /// waits is stored, which takes as long as the disk takes.
    ///
    /// Stop the scan thread before this, so that its last frame is in the queue.
    ///
    /// When the storage fails it tries once more, also when it has just failed, and gives up. [`Stopped`] says what is
    /// lost then. When all is stored, the journal gets [one more entry](self#a-stop-in-order).
    ///
    /// Wait for [`STOP_LIMIT`] at most.
    ///
    /// # Errors
    ///
    /// [`RecorderDied`] when the thread had died of a panic. What is lost then is [left](Backlog::left).
    pub fn stop(self) -> Result<Stopped, RecorderDied> {
        let since = self.backlog.0.clock.now().monotonic();
        // One that has ended hears nothing.
        let _ = self.tells.send(Told::Stop(since));
        drop(self.tells);
        self.thread.join().map_err(|_| RecorderDied)?;
        Ok(self.backlog.left())
    }
}

/// How a recording ended, and what is lost that no event in the file tells of.
///
/// The next start of the node does not know of it. The [entry of the stop](self#a-stop-in-order) has the same numbers. When
/// there is none, this is the only place that says so. It is all zero when the events in the file tell everything.
#[must_use]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stopped {
    /// How many events could not be stored at the end, with those that had been given up before them and one
    /// of which nobody knows.
    pub unstored: u64,
    /// How many frames reached no record, because the queue was full: those after the last frame that was
    /// recorded, and those that only an unstored event tells of. A fault may have come and gone in them.
    pub frames_lost: u64,
}

/// The recording thread died of a panic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecorderDied;

impl fmt::Display for RecorderDied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the thread that records fault events died of a panic")
    }
}

impl Error for RecorderDied {}

/// What the thread has.
struct Worker {
    recorder: Recorder,
    told: Receiver<Told>,
    heartbeat: Heartbeat,
    /// Whether the last try to store an event failed. The first try is still to come for one that takes over a full list, so
    /// it gives up none of that before.
    storage_fails: bool,
    /// When somebody asked for a stop in order.
    stops_since: Option<MonotonicTime>,
    /// Whether the last try has begun: the first one after the stop that has an event to store. It waits for no pause of
    /// the store.
    has_its_last_try: bool,
    longest_wait: Duration,
}

impl Worker {
    /// Records until it is told to stop, until it [is done](Recorder::is_done), or until another writer has taken its place.
    fn run(mut self) {
        while self.goes_on() {}
    }

    /// Looks at the queue once and tries once to store an event. When there is nothing to do it waits for
    /// a frame. False when the recording is over.
    fn goes_on(&mut self) -> bool {
        self.heartbeat.mark();
        // First this and then the queue, so that nothing from before the stop is left in it.
        let told = self.told.try_recv();
        self.hears(told.ok());
        let is_stopping = self.stops_since.is_some() || told == Err(TryRecvError::Disconnected);
        let mut look = Look::Took;
        while look == Look::Took {
            let Some(next) = self.take_next() else {
                return false;
            };
            look = next;
        }
        // The store may be free by now although the writer still leaves it alone. Without an event to store, a stop has no
        // reason to wait for it.
        let has_events = self.recorder.turn.act(|held| !held.waiting.is_empty());
        let has_events = has_events.unwrap_or_default();
        if is_stopping && has_events && !mem::replace(&mut self.has_its_last_try, true) {
            self.recorder.writer.pass_over_the_pause();
        }
        let stored = self.recorder.store_next();
        if self.recorder.is_done() {
            return false;
        }
        match stored {
            Some(Ok(())) => {
                self.storage_fails = false;
                // The next one, after a look at the queue.
                return true;
            }
            Some(Err(error)) if error.is_for_good() => return false,
            Some(Err(_)) => {
                self.storage_fails = true;
                if look == Look::NoRoom {
                    // It is emptied from now on, and the oldest events are given up for it.
                    return true;
                }
            }
            None => {}
        }
        if is_stopping {
            if let Some(since) = self.stops_since {
                self.heartbeat.mark();
                self.recorder.says_how_it_ends(since);
            }
            return false;
        }
        self.wait_for_a_frame();
        true
    }

    fn hears(&mut self, told: Option<Told>) {
        if let Some(Told::Stop(since)) = told {
            self.stops_since = Some(since);
        }
    }

    /// Takes the next frame, if one is there. Only when the storage fails does it take more than it can keep. `None` when
    /// the turn is over.
    fn take_next(&self) -> Option<Look> {
        let storage_fails = self.storage_fails;
        self.recorder.turn.act(|held| held.take_next(storage_fails))
    }

    /// Waits until it has taken a frame, until it is told to stop, or for as long as it may.
    fn wait_for_a_frame(&mut self) {
        for wait in waits(self.longest_wait) {
            let told = self.told.recv_timeout(wait);
            self.hears(told.ok());
            if told != Err(RecvTimeoutError::Timeout) {
                return;
            }
            if !matches!(self.take_next(), Some(Look::Empty | Look::Closed)) {
                return;
            }
        }
    }
}

/// The waits before each look at a queue that stays empty, until `all` of the time is over.
fn waits(all: Duration) -> impl Iterator<Item = Duration> {
    let (mut left, mut next) = (all, SOON);
    iter::from_fn(move || {
        let wait = next.min(left);
        left -= wait;
        next = (next * 2).min(LOOK);
        (!wait.is_zero()).then_some(wait)
    })
}

#[cfg(test)]
mod tests;
