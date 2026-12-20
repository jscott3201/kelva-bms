//! The events for one stream, in their order.
//!
//! It asks the store and hands over one thing at a time. It runs beside the part of the stream that tells of
//! the points and never holds that up, however long the store takes.

use std::convert::Infallible;
use std::future::pending;
use std::sync::Arc;

use kelva_faults::event::StoredEvent;
use kelva_faults::reader::EventReader;
use tokio::sync::mpsc::Sender;
use tokio::sync::watch;
use tokio::time::Instant;

use super::message::ResetCause;
use super::news::{Log, Newest};
use crate::answer::recording::StoreTrouble;
use crate::app::{App, NoAnswer};
use crate::event_id::EventId;
use crate::limits::PAGE;
use crate::place::{LookBack, Place, look_back, newest};

/// Where a stream begins.
#[derive(Clone, Copy, Debug)]
pub(super) enum Start {
    /// After the newest event that the node knew of.
    From(Place),
    /// After the event that the client named. `None` when that was no id.
    After(Option<EventId>),
    /// With now, and the store has not answered yet. No event since the start of the node may be left out
    /// then, because nobody knows which one was the newest.
    Unknown,
}

/// What a stream is to tell of the events.
#[derive(Debug)]
pub(super) enum Item {
    Event {
        stored: Box<StoredEvent>,
        /// It was in the store by then.
        found: Instant,
    },
    /// The event with this number cannot be read.
    Unreadable(u64),
    /// The store can be read, and the client goes on from the event with this id.
    Readable(EventId),
    /// The store cannot be read.
    Trouble(StoreTrouble),
    /// The client begins again after these.
    Reset {
        because: ResetCause,
        newest: Arc<Newest>,
    },
}

impl Item {
    /// When the event was found that this tells of. What its rule says now has to be read later than that.
    pub(super) fn found(&self) -> Option<Instant> {
        match self {
            Self::Event { found, .. } => Some(*found),
            Self::Reset { newest, .. } => Some(newest.found),
            Self::Unreadable(_) | Self::Readable(_) | Self::Trouble(_) => None,
        }
    }
}

/// Follows the events for one stream.
#[derive(Debug)]
pub(super) struct Trail {
    app: Arc<App>,
    log: watch::Receiver<Log>,
    items: Sender<Item>,
    /// What was said of the store last. `None` before the first answer.
    said: Option<Result<(), StoreTrouble>>,
    /// Whether the store has known the place once. An event that is missing was there before then.
    is_known: bool,
}

impl Trail {
    pub(super) fn new(app: Arc<App>, items: Sender<Item>) -> Self {
        Self {
            log: app.news.log.clone(),
            app,
            items,
            said: None,
            is_known: false,
        }
    }

    /// Hands every event after the start over, and the new ones as they come. It ends only when nobody takes
    /// them.
    pub(super) async fn run(mut self, start: Start) -> Option<Infallible> {
        self.is_known = matches!(start, Start::From(_));
        let mut place = match start {
            Start::From(place) => place,
            Start::After(Some(id)) => Place::after(id),
            Start::After(None) => self.begin_again().await?,
            Start::Unknown => self.before_this_session().await?,
        };
        loop {
            // It counts as seen before the question, so that what comes meanwhile is asked for as well.
            let log = self.log.borrow_and_update().clone();
            if let Some(trouble) = log.trouble {
                self.cannot_read(trouble).await?;
                self.next_log().await;
                continue;
            }
            let known = log.newest.as_deref();
            if known.is_none_or(|newest| newest.place != place) {
                let end = known.map(|newest| newest.place);
                let question = move |events: &_| {
                    let page = place.those_after(events, PAGE)?;
                    // An older copy of the store gives numbers a second time. So what is known from before
                    // counts only while the store still has it.
                    let is_known = end.is_some_and(|end| end.is_in(events).unwrap_or(false));
                    Ok(page.map(|page| (page, is_known)))
                };
                let answer = self.app.events.ask(question).await;
                let answered = Instant::now();
                match answer {
                    Ok(Some((page, is_known))) => {
                        self.can_read(place).await?;
                        for stored in page.events {
                            place = Place::after(EventId::of(&stored));
                            let known = known
                                .filter(|known| is_known && known.place.number >= place.number);
                            let item = Item::Event {
                                stored: stored.into(),
                                found: known.map_or(answered, |known| known.found),
                            };
                            self.items.send(item).await.ok()?;
                        }
                        if place.number < page.newest {
                            continue;
                        }
                    }
                    Ok(None) => {
                        place = self.begin_again().await?;
                        continue;
                    }
                    Err(NoAnswer::Unreadable(number)) => {
                        self.can_read(place).await?;
                        self.items.send(Item::Unreadable(number)).await.ok()?;
                        place = place.past_unreadable(number);
                        continue;
                    }
                    Err(NoAnswer::Trouble(trouble)) => self.cannot_read(trouble).await?,
                }
            } else {
                self.can_read(place).await?;
            }
            self.next_log().await;
        }
    }

    /// The events are not those that the client knows. It gets the newest ones once they can be read.
    async fn begin_again(&mut self) -> Option<Place> {
        let because = if self.is_known {
            ResetCause::EventsReplaced
        } else {
            ResetCause::UnknownEvent
        };
        loop {
            match Newest::ask(&self.app.events, None).await {
                Ok(newest) => {
                    let place = newest.place;
                    self.said = Some(Ok(()));
                    self.is_known = true;
                    let reset = Item::Reset { because, newest };
                    self.items.send(reset).await.ok()?;
                    return Some(place);
                }
                Err(no_answer) => self.try_later(no_answer).await?,
            }
        }
    }

    /// The place right before the first event of the sessions that run, once the store can be read.
    async fn before_this_session(&mut self) -> Option<Place> {
        let mut from = None;
        loop {
            let app = Arc::clone(&self.app);
            let question = move |events: &EventReader| {
                let from = from.map_or_else(|| newest(events), Ok)?;
                look_back(events, from, |stored| !app.is_of_this_session(stored))
            };
            match self.app.events.ask(question).await {
                Ok(LookBack::Found(id)) => return Some(Place::after(id)),
                Ok(LookBack::Further(number)) => from = Some(number),
                Err(no_answer) => self.try_later(no_answer).await?,
            }
        }
    }

    async fn try_later(&mut self, no_answer: NoAnswer) -> Option<()> {
        self.cannot_read(no_answer.into()).await?;
        self.next_log().await;
        Some(())
    }

    /// Hands over that the store was read and knows the place, when that is new.
    async fn can_read(&mut self, place: Place) -> Option<()> {
        self.is_known = true;
        if self.said != Some(Ok(())) {
            self.said = Some(Ok(()));
            let readable = Item::Readable(place.landmark);
            self.items.send(readable).await.ok()?;
        }
        Some(())
    }

    /// Hands over that the store cannot be read, when that is new.
    async fn cannot_read(&mut self, trouble: StoreTrouble) -> Option<()> {
        if self.said != Some(Err(trouble)) {
            self.said = Some(Err(trouble));
            self.items.send(Item::Trouble(trouble)).await.ok()?;
        }
        Some(())
    }

    /// Waits until the store was asked for news again.
    async fn next_log(&mut self) {
        if self.log.changed().await.is_err() {
            // Nobody asks any more. The stream ends because the points are no longer read either.
            pending::<()>().await;
        }
    }
}
