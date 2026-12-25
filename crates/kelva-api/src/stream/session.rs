//! One stream, from its first message to its last.
//!
//! What it says has two sources. The news of points and rules come once a second, and are compared with what was
//! said last. The events come from the [`trail`](super::trail). Neither waits for the other: when there is
//! room for another message, the two take turns, and what to say is worked out then and not before.

use std::future::pending;
use std::mem;
use std::sync::Arc;

use axum::body::Bytes;
use kelva_base::clock::Moment;
use kelva_points::table::{PointState, Quality, Reading};
use kelva_points::text::FieldText;
use tokio::sync::mpsc::{OwnedPermit, Receiver, Sender, channel};
use tokio::sync::{OwnedSemaphorePermit, watch};
use tokio::time::{Instant, sleep_until, timeout};

use super::message::{
    Changes, Closing, ClosingCode, EventLogNews, Heartbeat, Message, Reset, Snapshot,
    StreamedEvent, UnreadableEvent,
};
use super::news::{Newest, Tick};
use super::trail::{Item, Start, Trail};
use crate::answer::Utc;
use crate::answer::fault::{FaultEvent, RuleAnswer};
use crate::answer::point::PointAnswer;
use crate::answer::recording::{EventLog, StoreTrouble};
use crate::app::App;
use crate::event_id::EventId;
use crate::problem::{Code, Problem};
use crate::serve::patient::Line;

/// Opens a stream. `last_event_id` is what the client sent as its last event id, whatever that is, and `line`
/// tells whether it takes what it is sent.
///
/// What it says comes out of the receiver, one or more whole messages at a time. Dropping it ends the stream.
pub(crate) async fn open(
    app: &Arc<App>,
    last_event_id: Option<&[u8]>,
    line: Line,
) -> Result<Receiver<Bytes>, Problem> {
    let most = app.limits.stream_points;
    if app.points.points().count() > most {
        let detail = format!("A stream carries every point of the node, and no more than {most}.");
        return Err(Problem::new(Code::TooManyPoints, detail));
    }
    let permit = Arc::clone(&app.streams).try_acquire_owned();
    let permit = permit.map_err(|_| {
        let detail = format!(
            "{} streams are open, which is the most.",
            app.limits.streams
        );
        Problem::new(Code::TooManyStreams, detail)
    })?;

    // Right after the start of the node the first answer of the store is on its way. It is worth a moment, and
    // no longer: the points do not wait for the store.
    let mut log = app.news.log.clone();
    let _ = timeout(app.limits.tick, log.wait_for(|log| log.newest.is_some())).await;
    let log = log.borrow().clone();
    let start = match (last_event_id, &log.newest) {
        (Some(id), _) => Start::After(str::from_utf8(id).ok().and_then(EventId::parse)),
        (None, Some(newest)) => Start::From(newest.place),
        (None, None) => Start::Unknown,
    };

    // Room for what is said at one time, and for the last word beside it.
    let (client, messages) = channel(2);
    let last_word = client
        .clone()
        .try_reserve_owned()
        .map_err(|_| Problem::new(Code::Internal, "A new stream has no room for a message."))?;
    let (items, next_items) = channel(1);
    let session = Session {
        app: Arc::clone(app),
        ticks: app.news.ticks.clone(),
        client,
        line,
        items: next_items,
        next_item: None,
        item_has_turn: false,
        id: match start {
            Start::From(place) => Some(place.landmark),
            // The client keeps the id that it came with until the store knows it.
            Start::After(_) | Start::Unknown => None,
        },
        trouble: log.trouble.map(|trouble| trouble.cause),
        reset_to: None,
        told: None,
        #[expect(
            clippy::disallowed_methods,
            reason = "when the next heartbeat of the connection is due, on Tokio's clock"
        )]
        next_heartbeat: Instant::now() + app.limits.heartbeat,
    };
    let trail = Trail::new(Arc::clone(app), items);
    session.line.carries_a_stream(true);
    tokio::spawn(session.run(
        log.newest,
        trail,
        start,
        app.stopping.clone(),
        last_word,
        permit,
    ));
    Ok(messages)
}

struct Session {
    app: Arc<App>,
    ticks: watch::Receiver<Arc<Tick>>,
    /// It has room for one thing to say. There is room when the connection took the one before.
    client: Sender<Bytes>,
    line: Line,
    items: Receiver<Item>,
    /// It came from the trail and was not said yet.
    next_item: Option<Item>,
    /// Whether an item goes before the news of points and rules the next time. Without turns, one of them
    /// would never be said to a client that takes a message a second.
    item_has_turn: bool,
    /// The last event that was sent, or the one that the stream began after. `None` while nobody knows it.
    id: Option<EventId>,
    /// What is wrong with the event store.
    trouble: Option<StoreTrouble>,
    /// The newest event at the last reset: when it was found, and its number. The desk of the news can be a
    /// moment behind that.
    reset_to: Option<(Instant, u64)>,
    /// What the client knows of. `None` until the snapshot.
    told: Option<Told>,
    next_heartbeat: Instant,
}

/// What a client was told last.
struct Told {
    tick: Arc<Tick>,
    event_log: EventLog,
}

impl Session {
    async fn run(
        mut self,
        newest: Option<Arc<Newest>>,
        trail: Trail,
        start: Start,
        mut stopping: watch::Receiver<bool>,
        last_word: OwnedPermit<Bytes>,
        _permit: OwnedSemaphorePermit,
    ) {
        let (client, line) = (self.client.clone(), self.line.clone());
        let end = tokio::select! {
            biased;
            () = client.closed() => None,
            _ = stopping.wait_for(|is_stopping| *is_stopping) => Some(ClosingCode::Stopping),
            code = self.tell(newest) => Some(code),
            // It ends only with the session.
            _ = trail.run(start) => None,
        };
        line.carries_a_stream(false);
        if let Some(code) = end {
            let mut words = Vec::new();
            Closing { code }.write(None, &mut words);
            last_word.send(words.into());
        }
    }

    /// Says one thing after the other, until the stream has to end for this reason.
    async fn tell(&mut self, newest: Option<Arc<Newest>>) -> ClosingCode {
        loop {
            let Some(room) = self.room().await else {
                return ClosingCode::TooSlow;
            };
            // It counts from the last reading, whatever this stream was busy with since then.
            let silent_at = self.ticks.borrow().read + self.app.limits.silent_after;
            #[expect(
                clippy::disallowed_methods,
                reason = "the end of the wait for the next reading, on Tokio's clock"
            )]
            if Instant::now() >= silent_at {
                return ClosingCode::PointsStopped;
            }
            let words = self.next_words(newest.as_deref());
            if !words.is_empty() {
                room.send(self.app.footprint.message(words));
                continue;
            }
            drop(room);
            tokio::select! {
                tick = self.ticks.changed() => {
                    if tick.is_err() {
                        // Nobody reads the points any more.
                        return ClosingCode::PointsStopped;
                    }
                }
                item = self.items.recv(), if self.next_item.is_none() => self.next_item = item,
                () = sleep_until(silent_at) => {}
            }
        }
    }

    /// Waits until the client has taken what was said last. `None` when it takes too long for that.
    async fn room(&self) -> Option<OwnedPermit<Bytes>> {
        let longest = self.app.limits.slow_reader;
        if self.line.stuck_for() >= longest {
            return None;
        }
        match timeout(longest, self.client.clone().reserve_owned()).await {
            Ok(Ok(room)) => Some(room),
            // The client is gone, and so is this in a moment.
            Ok(Err(_)) => pending().await,
            Err(_) => None,
        }
    }

    /// What there is to say now: nothing, or some whole messages.
    fn next_words(&mut self, newest: Option<&Newest>) -> Vec<u8> {
        let mut words = Vec::new();
        let tick = Arc::clone(&self.ticks.borrow_and_update());
        let now = self.app.clock.now().monotonic();
        let age = now.checked_duration_since(tick.at.monotonic());
        if age.is_none_or(|age| age > self.app.limits.tick * 2) {
            // It is too old to tell anybody how things stand. The next one is, or none comes.
            return words;
        }
        if self.told.is_none() {
            self.snapshot(&tick, newest, &mut words);
            return words;
        }
        if self.next_item.is_none() {
            self.next_item = self.items.try_recv().ok();
        }
        // An event that is newer than the reading waits for the next one. What the rule says now would be from
        // before the event otherwise, and a new fault would stand there as clear.
        let is_ready = |item: &mut Item| item.found().is_none_or(|found| tick.read >= found);
        let has_turn = mem::take(&mut self.item_has_turn);
        let item = self.next_item.take_if(is_ready);
        if !(has_turn && item.is_some()) {
            self.news(&tick, &mut words);
        }
        if !words.is_empty() {
            self.item_has_turn = true;
            self.next_item = self.next_item.take().or(item);
        } else if let Some(item) = item {
            self.say(item, &tick, &mut words);
        }
        words
    }

    fn snapshot(&mut self, tick: &Arc<Tick>, newest: Option<&Newest>, words: &mut Vec<u8>) {
        let at = tick.at.civil();
        let event_log = EventLog::new(self.trouble, &tick.rules);
        let last_events = newest.filter(|_| self.trouble.is_none());
        let last_events = last_events.and_then(|newest| newest.last_events.as_ref());
        let snapshot = Snapshot {
            at: Utc(at),
            points: tick
                .points
                .iter()
                .map(|point| PointAnswer::new(point, at))
                .collect(),
            rules: tick.rules.clone(),
            last_events: last_events.map(|last| {
                let last = last
                    .iter()
                    .filter(|event| self.app.is_of_this_session(event));
                last.map(FaultEvent::new).collect()
            }),
            event_log,
            newest: self.newest(),
        };
        snapshot.write(self.id, words);
        self.told = Some(Told {
            tick: Arc::clone(tick),
            event_log,
        });
    }

    /// The number of the newest event, unless the store cannot be read.
    fn newest(&self) -> Option<u64> {
        if self.trouble.is_some() {
            return None;
        }
        let log = self.app.news.log.borrow();
        let newest = log.newest.as_deref();
        let newest = newest.map(|newest| (newest.found, newest.place.number));
        newest.max(self.reset_to).map(|(_, number)| number)
    }

    /// What stands otherwise than the client was told, and that all the rest stands as before when it is time
    /// for that.
    fn news(&mut self, tick: &Arc<Tick>, words: &mut Vec<u8>) {
        let event_log = EventLog::new(self.trouble, &tick.rules);
        let newest = self.newest();
        let Some(told) = &mut self.told else {
            return;
        };
        let at = tick.at.civil();
        if event_log != mem::replace(&mut told.event_log, event_log) {
            let news = EventLogNews {
                at: Utc(at),
                event_log,
                newest,
            };
            news.write(self.id, words);
        }
        let before = mem::replace(&mut told.tick, Arc::clone(tick));
        if !Arc::ptr_eq(&before, tick) {
            // The set of points and that of rules are those of the node, in one order.
            let points = before.points.iter().zip(&tick.points);
            let points = points.filter(|(told, now)| Standing::of(told) != Standing::of(now));
            let rules = before.rules.iter().zip(&tick.rules);
            let rules = rules.filter(|(told, now)| !now.says_the_same_as(told));
            let changes = Changes {
                at: Utc(at),
                points: points.map(|(_, now)| PointAnswer::new(now, at)).collect(),
                rules: rules.map(|(_, now)| now.clone()).collect(),
            };
            if !(changes.points.is_empty() && changes.rules.is_empty()) {
                changes.write(None, words);
            }
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "whether a heartbeat of the connection is due, on Tokio's clock"
        )]
        let now = Instant::now();
        if now >= self.next_heartbeat {
            self.next_heartbeat = now + self.app.limits.heartbeat;
            Heartbeat { at: Utc(at) }.write(None, words);
        }
    }

    /// What the trail brought. It can be nothing new to the client.
    fn say(&mut self, item: Item, tick: &Arc<Tick>, words: &mut Vec<u8>) {
        match item {
            Item::Event { stored, .. } => {
                let event = FaultEvent::new(&stored);
                let now = RuleAnswer::now_of(&event, &tick.rules);
                let at = Utc(tick.at.civil());
                self.id = Some(EventId::of(&stored));
                StreamedEvent { at, now, event }.write(self.id, words);
            }
            // Without an id: a client that comes back is told again.
            Item::Unreadable(sequence) => UnreadableEvent { sequence }.write(None, words),
            Item::Readable(id) => {
                self.id = Some(id);
                self.trouble = None;
                self.news(tick, words);
            }
            Item::Trouble(trouble) => {
                self.trouble = Some(trouble);
                self.news(tick, words);
            }
            Item::Reset { because, newest } => {
                self.id = Some(newest.place.landmark);
                self.reset_to = Some((newest.found, newest.place.number));
                self.trouble = None;
                Reset { because }.write(None, words);
                self.snapshot(tick, Some(&newest), words);
            }
        }
    }
}

/// What makes a point worth another message: all but its age.
#[derive(PartialEq)]
struct Standing<'a> {
    quality: Quality,
    /// The start of the node that took its last sample in, and the number of that sample.
    sample: Option<(u64, u64)>,
    /// A down mark can be replaced by another one, with its own reason.
    down: Option<(&'a FieldText, Moment)>,
}

impl<'a> Standing<'a> {
    fn of(reading: &'a Reading) -> Self {
        Self {
            quality: reading.quality(),
            sample: reading
                .arrival()
                .map(|arrival| (arrival.stamp.start, arrival.stamp.sequence)),
            down: match reading.state() {
                PointState::Down { reason, at, .. } => Some((reason, at)),
                _ => None,
            },
        }
    }
}
