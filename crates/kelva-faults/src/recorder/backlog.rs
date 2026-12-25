//! What a recorder leaves to the one that comes after it.

use std::collections::VecDeque;
use std::mem;
use std::sync::Arc;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, SystemTime};

use kelva_base::clock::Clock;
use kelva_base::id::{EquipmentId, ServiceId};
use kelva_base::journal::Stamps;
use kelva_base::store::Store;
use kelva_runtime::frame::Frame;
use kelva_runtime::rule::FaultRule;
use kelva_runtime::sink::{FrameReceiver, QueueStatus};

use super::changes::{Change, Changes};
use super::ending::NoEntry;
use super::monitor::{Last, Monitor, WriteError};
use super::turns::{Number, Turns};
use super::{MOST_WAITING, Recorder, Stopped};
use crate::event::{AnswerEvent, Evaluated, Subject};
use crate::journal::bounded;
use crate::journal::stopped::SessionEnd;
use crate::store::{Newest, StoreError};

/// What outlives the thread of a recorder: the end of the queue that the frames come out of, the events that wait for the
/// disk, and what is known of the frames so far. Clones are the same one.
///
/// One recorder after the other has its [turn](Self::next_turn) at it. A turn that is over changes nothing in it any more,
/// however late its thread comes back from the disk.
#[derive(Clone, Debug)]
pub struct Backlog(pub(super) Arc<Shared>);

#[derive(Debug)]
pub(super) struct Shared {
    pub(super) turns: Turns<Held>,
    /// The recorder as a service of the node: the actor of each entry.
    pub(super) id: ServiceId,
    /// Read straight from the queue, so it counts on when nobody takes a frame out of it.
    pub(super) queue: QueueStatus,
    pub(super) clock: Clock,
    /// How old the last frame may be.
    pub(super) silent_after: Duration,
}

impl Backlog {
    /// The one for what `rule` says of `equipment`, before the first recorder.
    ///
    /// Ask [`longest_event_fits`](crate::journal::longest_event_fits) of the rule first. It is not asked here.
    ///
    /// `frames` must be those of the rule and the equipment: a frame does not say whose it is. `clock` is the clock that
    /// they were read at. `stamps` are those of this start of the node, and `id` is the one that the site has for its
    /// [event recorder](kelva_base::journal::NodeService::EventRecorder).
    #[must_use]
    pub fn of(
        rule: &FaultRule,
        equipment: EquipmentId,
        stamps: Stamps,
        id: ServiceId,
        frames: FrameReceiver,
        clock: Clock,
    ) -> Self {
        let subject = Subject {
            rule: bounded(rule.id()),
            program: rule.identity().clone(),
            equipment,
        };
        let period = Duration::from_secs(rule.period().seconds());
        let changes = Changes::new(subject, period, stamps);
        Self::with(Held::of(changes, frames), id, clock)
    }

    pub(super) fn with(held: Held, id: ServiceId, clock: Clock) -> Self {
        Self(Arc::new(Shared {
            id,
            queue: held.frames.status(),
            clock,
            silent_after: held.changes.period() * 3,
            turns: Turns::at(held),
        }))
    }

    /// Begins the turn of another recorder, and ends the one that goes on. It waits for nothing.
    #[must_use]
    pub fn next_turn(&self) -> Turn {
        Turn {
            number: self.0.turns.next(),
            backlog: self.clone(),
        }
    }

    /// Ends the turn that goes on. Its recorder takes no frame and no event any more. It waits for nothing.
    pub fn end_turn(&self) {
        self.0.turns.end();
    }

    /// What the rule says now, and whether its events get to the disk. It is the same one for every recorder.
    #[must_use]
    pub fn monitor(&self) -> Monitor {
        Monitor(Arc::clone(&self.0))
    }

    /// What is lost when nobody stores anything any more. Ask it at the end, once the scan thread has stopped.
    ///
    /// It counts what waits, what is in the queue and what a panic had in hand, also when no recorder has a turn. One that
    /// still has its turn, because it is slow or hangs, can store some of that afterwards. So the count can be too high then,
    /// and it is never too low.
    pub fn left(&self) -> Stopped {
        let mut held = self.0.turns.lock();
        // It is taken over as a recorder does it, for one that goes on after this.
        held.is_none_in_hand();
        while held.take_next(true) == Look::Took {}
        let missing = held.changes.missing();
        let mut stopped = Stopped {
            unstored: missing.events,
            frames_lost: self.0.queue.dropped_at_end() + missing.frames,
        };
        for Change { event, .. } in &held.waiting {
            stopped.unstored += event.lost.events + 1;
            stopped.frames_lost += event.lost.frames;
        }
        stopped
    }
}

/// The turn of one recorder at a [`Backlog`]. It is over when another one begins, when somebody
/// [ends](Backlog::end_turn) it, and when this is dropped, also by a panic.
#[derive(Debug)]
pub struct Turn {
    pub(super) backlog: Backlog,
    pub(super) number: Number,
}

impl Turn {
    /// Opens `store` for the recorder that has this turn. The tables are made when they are not there. What waited goes
    /// first, and what is found from here on is in another session.
    ///
    /// It waits for the disk, and up to five seconds for another connection. When the store does not take the generation of
    /// this recorder in that time, or the disk fails, the recorder is there all the same and
    /// [says why](Recorder::cannot_store).
    ///
    /// Whoever starts the next recorder must not do so while this is still under way. It looks at its turn first and takes
    /// its place at the store a moment later. When the turn ends between the two, and the next recorder opens in that moment,
    /// this one shuts it out: no event is lost or stored twice by that, but the next recorder ends, and none is left.
    ///
    /// A disk that hangs can hold this up for as long as it hangs. Then no recorder runs for that long, what is found waits in
    /// the queue, and a next one would hang at the same disk.
    ///
    /// # Errors
    ///
    /// [`StoreError::OtherShape`] when a table is not this node's, and [`StoreError::Gone`]. The file is then as it was.
    /// [`StoreError::Replaced`] when the turn is over.
    pub fn open(self, store: &Store) -> Result<Recorder, StoreError> {
        // A late one would take the place of the writer that works now.
        if self.is_over() {
            return Err(StoreError::Replaced);
        }
        Recorder::open(store, self)
    }

    pub(super) fn is_over(&self) -> bool {
        self.backlog.0.turns.is_over(self.number)
    }

    /// Does `act` with what is shared when the turn is not over. No lock is held once this is back.
    pub(super) fn act<R>(&self, act: impl FnOnce(&mut Held) -> R) -> Option<R> {
        self.backlog.0.turns.act(self.number, act)
    }

    /// Takes over what the recorder before this one has left.
    pub(super) fn takes_over(&self) {
        self.act(|held| held.is_taken_over_by(self.number));
    }

    pub(super) const fn backlog(&self) -> &Backlog {
        &self.backlog
    }

    pub(super) fn now(&self) -> SystemTime {
        self.backlog.0.clock.now().civil()
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.backlog.0.turns.leave(self.number);
    }
}

/// What there is of it at one moment. Nothing that is done with it waits, and nobody has the lock while the store works or
/// while a thread waits for a frame.
#[derive(Debug)]
pub(super) struct Held {
    /// The turn of the last recorder that has taken this over.
    pub(super) by: Option<Number>,
    pub(super) frames: FrameReceiver,
    pub(super) changes: Changes,
    /// The events that are not stored yet, oldest first. One that is only a gap can only be the last.
    pub(super) waiting: VecDeque<Change>,
    /// How many events were given up since the node started.
    pub(super) given_up: u64,
    /// Whether a try to learn the session or to store an event failed, and no event was stored since while one waited. An
    /// event that is found now waits behind that.
    pub(super) has_failed: bool,
    /// Whether a frame was taken out of the queue and is not looked at yet. After a panic it stays so.
    pub(super) is_in_hand: bool,
    /// What the last frame said that this recorder has taken in.
    pub(super) last: Option<Last>,
    pub(super) last_error: Option<WriteError>,
    /// What the last look at the files found.
    pub(super) file_is_gone: bool,
    /// Whether the scan thread is gone, so that no frame comes any more.
    pub(super) is_closed: bool,
}

/// What a look at the queue has found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// A frame, which is taken in.
    Took,
    /// Nothing for now.
    Empty,
    /// Nothing, and the scan thread is gone, so nothing comes any more.
    Closed,
    /// There may be frames, and there is no room for their events until one is stored.
    NoRoom,
}

/// What there is to do at the store.
#[derive(Debug)]
pub(super) enum Next {
    /// Nobody knows the session yet. This is whose it is.
    Session(Subject),
    /// This event waits, and none before it. It is a copy.
    Event(Box<Change>),
}

impl Held {
    pub(super) const fn of(changes: Changes, frames: FrameReceiver) -> Self {
        Self {
            by: None,
            frames,
            changes,
            waiting: VecDeque::new(),
            given_up: 0,
            has_failed: false,
            is_in_hand: false,
            last: None,
            last_error: None,
            file_is_gone: false,
            is_closed: false,
        }
    }

    /// What was found and not stored waits on, in its session.
    fn is_taken_over_by(&mut self, recorder: Number) {
        self.by = Some(recorder);
        self.last = None;
        self.changes.goes_on_in_another_session();
        self.is_none_in_hand();
        // Nobody knows how the last try has ended.
        self.are_late();
    }

    /// What a panic had in hand is lost, and the next event says so. This comes before the next frame, which is in hand
    /// itself for a moment.
    fn is_none_in_hand(&mut self) {
        if mem::take(&mut self.is_in_hand) {
            self.given_up += 1;
            self.changes.is_missing_one();
        }
    }

    fn are_late(&mut self) {
        self.waiting.iter_mut().for_each(|it| it.is_late = true);
    }

    /// The recorders before this one have left `newest` as the newest event.
    pub(super) fn has_learnt(&mut self, newest: Option<&Newest>) -> Result<(), StoreError> {
        let (session, before) = match newest {
            None => (1, Evaluated::default()),
            Some(newest) => (newest.next_session()?, newest.evaluated),
        };
        self.changes
            .is_session(session, before, self.waiting.iter_mut());
        Ok(())
    }

    /// Why nothing can be stored yet, from the last try. `None` once the session is known.
    pub(super) fn cannot_store(&self) -> Option<StoreError> {
        let error = self.last_error.as_ref().map(|it| it.error.clone());
        let error = error.filter(|_| self.changes.session().is_none());
        error.map(|error| match error {
            StoreError::NoGeneration(why) => *why,
            other => other,
        })
    }

    /// Takes the next frame out of the queue and in. Only when it `takes_more` does it take one when there is no room for
    /// its event, and gives up the oldest for it.
    pub(super) fn take_next(&mut self, takes_more: bool) -> Look {
        if !takes_more && self.waiting.len() >= MOST_WAITING {
            return Look::NoRoom;
        }
        match self.frames.try_recv() {
            Ok(frame) => {
                self.take(frame);
                Look::Took
            }
            Err(TryRecvError::Empty) => Look::Empty,
            Err(TryRecvError::Disconnected) => {
                self.is_closed = true;
                Look::Closed
            }
        }
    }

    /// Takes in a frame. What it says is told together with what follows from it.
    pub(super) fn take(&mut self, frame: Frame) {
        self.is_in_hand = true;
        let last = Last::of(&frame);
        if let Some(change) = self.changes.take(frame) {
            self.keep(change);
        }
        self.last = Some(last);
        self.is_in_hand = false;
    }

    /// Keeps the event, and gives up the oldest one when too many wait.
    pub(super) fn keep(&mut self, mut change: Change) {
        change.is_late = self.has_failed;
        // This one tells of the gap as well, and every frame between the two said the same. So there is
        // one at most however often the disk stalled.
        let is_told_by_this = |last: &mut Change| last.is_only_a_gap && !last.may_be_stored;
        if let Some(gap) = self.waiting.pop_back_if(is_told_by_this) {
            tell_also(&mut change.event, &gap.event);
        }
        self.waiting.push_back(change);
        if self.waiting.len() > MOST_WAITING {
            self.give_up_the_oldest();
        }
    }

    /// The event after it tells that it is missing, also when that is not found yet.
    fn give_up_the_oldest(&mut self) {
        let Some(Change { event, .. }) = self.waiting.pop_front() else {
            return;
        };
        self.given_up += 1;
        match self.waiting.front_mut() {
            Some(next) => {
                tell_also(&mut next.event, &event);
                next.event.lost.events += 1;
            }
            None => self.changes.is_missing(&event),
        }
    }

    /// What there is to do at the store now. From here on the oldest event may be stored, whatever becomes of the thread
    /// that tries it.
    pub(super) fn next(&mut self) -> Option<Next> {
        if self.changes.session().is_none() {
            return Some(Next::Session(self.changes.subject().clone()));
        }
        let oldest = self.waiting.front_mut()?;
        let next = Box::new(oldest.clone());
        oldest.may_be_stored = true;
        Some(Next::Event(next))
    }

    /// What there is to say once the session is over, when the queue has dropped so many frames after its last one. Or why
    /// there is nothing: this is not the end, or nobody knows of which session.
    pub(super) fn end(&self, dropped: u64) -> Result<SessionEnd, NoEntry> {
        let session = self.changes.session().ok_or(NoEntry::NoSession)?;
        if !self.waiting.is_empty() {
            return Err(NoEntry::EventWaits);
        }
        if !self.is_closed {
            return Err(NoEntry::FramesMayCome);
        }
        Ok(self.changes.end(session, dropped))
    }

    /// The oldest event, when it is this one. It is another when somebody has given it up meanwhile.
    fn oldest_if(&mut self, tried: &Change) -> Option<&mut Change> {
        // A session has no two that were due at the same time.
        let which = |it: &Change| (it.event.session, it.event.due);
        let oldest = self.waiting.front_mut();
        oldest.filter(|it| which(it) == which(tried))
    }

    /// The try has left the store without it for sure. A try before that may have stored it.
    pub(super) fn is_not_stored(&mut self, tried: &Change) {
        if let Some(oldest) = self.oldest_if(tried) {
            oldest.may_be_stored = tried.may_be_stored;
        }
    }

    pub(super) fn is_stored(&mut self, tried: &Change) {
        if self.oldest_if(tried).is_some() {
            self.waiting.pop_front();
            self.has_failed = false;
        }
    }

    /// No try would ever store it.
    pub(super) fn cannot_be_stored(&mut self, tried: &Change) {
        if self.oldest_if(tried).is_some() {
            self.give_up_the_oldest();
        }
    }

    /// Whether the store has this event when `newest` is the newest one there. They are stored in their order, so it has
    /// each that waits before the newest as well.
    pub(super) fn is_there(&self, tried: &AnswerEvent, newest: &Newest) -> bool {
        newest.is(tried) || self.waiting.iter().any(|it| newest.is(&it.event))
    }

    /// Takes over how a look at the store at `at` has ended, which can be one that had nothing to do.
    pub(super) fn has_tried(
        &mut self,
        done: Option<&Result<(), StoreError>>,
        file_is_gone: bool,
        at: SystemTime,
    ) {
        if let Some(Err(error)) = done {
            let error = error.clone();
            self.last_error = Some(WriteError { error, at });
            self.has_failed = true;
        } else if self.waiting.is_empty() {
            self.has_failed = false;
        }
        if self.has_failed {
            // Those that wait behind it as well.
            self.are_late();
        }
        // Also when nothing waits, so that it is known before there is an event to lose.
        self.file_is_gone = file_is_gone;
    }
}

/// Makes `event` tell what one before it, which is not going to be stored, told of.
fn tell_also(event: &mut AnswerEvent, before: &AnswerEvent) {
    event.refused += before.refused;
    event.lost.frames += before.lost.frames;
    event.lost.events += before.lost.events;
}
