//! One stream, from its first message to its last.

use std::convert::Infallible;
use std::sync::Arc;

use axum::body::Bytes;
use kelva_base::clock::Moment;
use kelva_points::table::{PointState, Quality, Reading};
use kelva_points::text::FieldText;
use tokio::sync::mpsc::{OwnedPermit, Receiver, Sender, channel};
use tokio::sync::{OwnedSemaphorePermit, watch};
use tokio::time::{Instant, sleep_until, timeout};

use super::message::{
    Changes, Closing, ClosingCode, EventLog, Heartbeat, Message, Reset, ResetCause, Snapshot,
    UnreadableEvent,
};
use super::news::{Log, News, Tick};
use crate::answer::Utc;
use crate::answer::fault::{FaultEvent, StoreTrouble};
use crate::answer::point::PointAnswer;
use crate::app::{App, NoAnswer};
use crate::event_id::EventId;
use crate::limits::PAGE;
use crate::problem::{Code, Problem};
use crate::serve::patient::Line;

/// Opens a stream. `last_event_id` is what the client sent as its last event id, whatever that is, and `line`
/// tells whether it takes what it is sent.
///
/// The messages come out of the receiver one at a time. Dropping it ends the stream.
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

    let asked_for = last_event_id.map(|id| str::from_utf8(id).ok().and_then(EventId::parse));
    let (place, is_known) = app
        .events
        .ask(move |events| match asked_for {
            Some(Some(id)) if id.is_in(events)? => Ok((id, true)),
            Some(_) => Ok((EventId::newest(events)?, false)),
            None => Ok((EventId::newest(events)?, true)),
        })
        .await?;

    // Room for one message, and for the last word beside it.
    let (client, messages) = channel(2);
    let last_word = client
        .clone()
        .try_reserve_owned()
        .map_err(|_| Problem::new(Code::Internal, "A new stream has no room for a message."))?;
    let now = Instant::now();
    let session = Session {
        app: Arc::clone(app),
        news: app.news.clone(),
        stopping: app.stopping.clone(),
        client,
        last_word,
        line,
        place,
        told: None,
        trouble: None,
        silent_at: now + app.limits.silent_after,
        next_heartbeat: now + app.limits.heartbeat,
        _permit: permit,
    };
    session.line.carries_a_stream(true);
    tokio::spawn(session.run(is_known));
    Ok(messages)
}

struct Session {
    app: Arc<App>,
    news: News,
    stopping: watch::Receiver<bool>,
    /// It has room for one message. There is room when the connection took the one before.
    client: Sender<Bytes>,
    /// Room for the reason why the stream ends, so that a client which is too slow finds it when it reads on.
    last_word: OwnedPermit<Bytes>,
    line: Line,
    /// Every event up to this one was sent, or is from before the stream began.
    place: EventId,
    /// The reading that the client knows of. `None` until the snapshot.
    told: Option<Arc<Tick>>,
    /// What the client was told is wrong with the event store.
    trouble: Option<StoreTrouble>,
    /// When the points count as no longer read, unless another reading comes before.
    silent_at: Instant,
    next_heartbeat: Instant,
    _permit: OwnedSemaphorePermit,
}

/// Why a stream is over.
enum End {
    /// The client went away.
    Left,
    /// The node ends it.
    Closing(ClosingCode),
}

impl Session {
    async fn run(mut self, is_known: bool) {
        let Err(end) = self.tell(is_known).await;
        self.line.carries_a_stream(false);
        if let End::Closing(code) = end {
            let closing = Closing { code };
            self.last_word.send(closing.to_bytes(None));
        }
    }

    /// Ends only with the stream.
    async fn tell(&mut self, is_known: bool) -> Result<Infallible, End> {
        if !is_known {
            self.send_reset(ResetCause::UnknownEvent).await?;
        }
        self.catch_up().await?;
        self.send_snapshot().await?;
        loop {
            self.wait_for_news().await?;
            self.send_events().await?;
            self.send_changes().await?;
        }
    }

    /// Waits until something may have changed.
    async fn wait_for_news(&mut self) -> Result<(), End> {
        let points_stopped = || End::Closing(ClosingCode::PointsStopped);
        // The order counts. After a long wait for the client the time of silence can be over although
        // readings came.
        tokio::select! {
            biased;
            () = self.client.closed() => Err(End::Left),
            _ = self.stopping.wait_for(|is_stopping| *is_stopping) => {
                Err(End::Closing(ClosingCode::Stopping))
            }
            tick = self.news.ticks.changed() => {
                self.silent_at = Instant::now() + self.app.limits.silent_after;
                tick.map_err(|_| points_stopped())
            }
            () = sleep_until(self.silent_at) => Err(points_stopped()),
            log = self.news.log.changed() => log.map_err(|_| points_stopped()),
        }
    }

    /// Waits until the client has taken the last message. What to say is worked out after this and not
    /// before: it would be old.
    async fn room(&self) -> Result<OwnedPermit<Bytes>, End> {
        // A client with many events to catch up on does not hold up the end of the node.
        if *self.stopping.borrow() {
            return Err(End::Closing(ClosingCode::Stopping));
        }
        let too_slow = End::Closing(ClosingCode::TooSlow);
        if self.line.stuck_for() >= self.app.limits.slow_reader {
            return Err(too_slow);
        }
        let room = self.client.clone().reserve_owned();
        match timeout(self.app.limits.slow_reader, room).await {
            Ok(Ok(room)) => Ok(room),
            Ok(Err(_)) => Err(End::Left),
            Err(_) => Err(too_slow),
        }
    }

    async fn send(&self, message: impl Message, id: Option<EventId>) -> Result<(), End> {
        self.room().await?.send(message.to_bytes(id));
        Ok(())
    }

    async fn send_reset(&self, because: ResetCause) -> Result<(), End> {
        self.send(Reset { because }, None).await
    }

    /// Sends the events that there are news of, if any.
    async fn send_events(&mut self) -> Result<(), End> {
        let log = *self.news.log.borrow_and_update();
        match log {
            Log::Newest(newest) if newest == self.place.sequence() => {
                self.tell_of_trouble(None).await
            }
            Log::Newest(_) => self.catch_up().await,
            Log::Trouble(trouble) => self.tell_of_trouble(Some(trouble)).await,
        }
    }

    /// Sends every event after the last one that was sent. When the store cannot be read the client is told,
    /// and the events come with a later call.
    async fn catch_up(&mut self) -> Result<(), End> {
        loop {
            let place = self.place;
            let question = move |events: &_| place.those_after(events, PAGE);
            match self.app.events.ask(question).await {
                Ok(Some(page)) => {
                    self.tell_of_trouble(None).await?;
                    for stored in &page.events {
                        let id = EventId::of(stored);
                        let event = FaultEvent::new(stored);
                        self.send(event, Some(id)).await?;
                        self.place = id;
                    }
                    if self.place.sequence() >= page.newest {
                        return Ok(());
                    }
                }
                Ok(None) => return self.begin_again().await,
                Err(NoAnswer::Unreadable(sequence)) => {
                    let message = UnreadableEvent { sequence };
                    // Without an id: a client that comes back is told again.
                    self.send(message, None).await?;
                    self.place = EventId::Unreadable(sequence);
                }
                Err(NoAnswer::Trouble(trouble)) => {
                    return self.tell_of_trouble(Some(trouble)).await;
                }
            }
        }
    }

    /// The events are no longer those that this stream began with.
    async fn begin_again(&mut self) -> Result<(), End> {
        match self.app.events.ask(EventId::newest).await {
            Ok(place) => self.place = place,
            Err(NoAnswer::Trouble(trouble)) => return self.tell_of_trouble(Some(trouble)).await,
            // It asks only for the newest one, and takes that as it is.
            Err(NoAnswer::Unreadable(sequence)) => self.place = EventId::Unreadable(sequence),
        }
        self.send_reset(ResetCause::EventsReplaced).await?;
        self.send_snapshot().await
    }

    async fn tell_of_trouble(&mut self, trouble: Option<StoreTrouble>) -> Result<(), End> {
        if self.trouble == trouble {
            return Ok(());
        }
        let at = Utc(self.app.clock.now().civil());
        let log = match trouble {
            None => EventLog::Readable { at },
            Some(cause) => EventLog::Unavailable { at, cause },
        };
        self.send(log, None).await?;
        self.trouble = trouble;
        Ok(())
    }

    async fn send_snapshot(&mut self) -> Result<(), End> {
        let room = self.room().await?;
        let last = self.app.events.ask(|events| events.latest()).await;
        // The points come last, because the store can take its time.
        let tick = self.fresh_tick().await?;
        let at = tick.at.civil();
        let points = tick.points.iter();
        let snapshot = Snapshot {
            at: Utc(at),
            points: points.map(|point| PointAnswer::new(point, at)).collect(),
            rules: tick.rules.clone(),
            last_events: last.ok().map(|last| self.app.of_this_session(&last)),
        };
        room.send(snapshot.to_bytes(Some(self.place)));
        self.told = Some(tick);
        Ok(())
    }

    /// The last reading, or the next one when that is too old to begin with.
    async fn fresh_tick(&mut self) -> Result<Arc<Tick>, End> {
        let oldest = self.app.limits.tick * 2;
        loop {
            let tick = Arc::clone(&self.news.ticks.borrow_and_update());
            let now = self.app.clock.now().monotonic();
            let age = now.checked_duration_since(tick.at.monotonic());
            if age.is_some_and(|age| age <= oldest) {
                return Ok(tick);
            }
            match timeout(self.app.limits.silent_after, self.news.ticks.changed()).await {
                Ok(Ok(())) => {}
                _ => return Err(End::Closing(ClosingCode::PointsStopped)),
            }
        }
    }

    async fn send_changes(&mut self) -> Result<(), End> {
        let room = self.room().await?;
        let tick = Arc::clone(&self.news.ticks.borrow_and_update());
        let Some(told) = self.told.replace(Arc::clone(&tick)) else {
            return Ok(());
        };
        let at = tick.at.civil();
        // The set of points and that of rules are those of the node, in one order.
        let points = told.points.iter().zip(&tick.points);
        let points = points.filter(|(told, now)| Standing::of(told) != Standing::of(now));
        let rules = told.rules.iter().zip(&tick.rules);
        let rules = rules.filter(|(told, now)| !now.says_the_same_as(told));
        let changes = Changes {
            at: Utc(at),
            points: points.map(|(_, now)| PointAnswer::new(now, at)).collect(),
            rules: rules.map(|(_, now)| now.clone()).collect(),
        };
        if changes.points.is_empty() && changes.rules.is_empty() {
            drop(room);
        } else {
            room.send(changes.to_bytes(None));
        }

        let now = Instant::now();
        if now >= self.next_heartbeat {
            self.next_heartbeat = now + self.app.limits.heartbeat;
            self.send(Heartbeat { at: Utc(at) }, None).await?;
        }
        Ok(())
    }
}

/// What makes a point worth another message: all but its age.
#[derive(PartialEq)]
struct Standing<'a> {
    quality: Quality,
    /// The boot counter and number of its last sample.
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
                .map(|arrival| (arrival.stamp.boot, arrival.stamp.sequence)),
            down: match reading.state() {
                PointState::Down { reason, at, .. } => Some((reason, at)),
                _ => None,
            },
        }
    }
}
