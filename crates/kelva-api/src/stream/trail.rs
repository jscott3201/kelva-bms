//! The events for one stream, in their order.
//!
//! It asks the store and hands over one thing at a time. It runs beside the part of the stream that tells of
//! the points and never holds that up, however long the store takes.

use std::convert::Infallible;
use std::future::pending;
use std::sync::Arc;

use kelva_faults::event::StoredEvent;
use kelva_faults::reader::EventReader;
use kelva_faults::store::StoreError;
use tokio::sync::mpsc::Sender;
use tokio::sync::watch;
use tokio::time::Instant;

use super::message::ResetCause;
use super::news::{Log, Newest};
use crate::answer::recording::StoreTrouble;
use crate::app::{App, NoAnswer};
use crate::event_id::EventId;
use crate::limits::PAGE;
use crate::place::{LookBack, Place, look_back};

/// Where a stream begins.
#[derive(Clone, Copy, Debug)]
pub(super) enum Start {
    /// After the newest event that the node knew of.
    From(Place),
    /// After the event that the client named. `None` when that was no id.
    After(Option<EventId>),
    /// With now, and the store has not answered yet. No event since the start of the node may be left out
    /// then, because nobody knows which one was the newest. A recorder that was replaced has found some of them.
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
    /// When the store last answered this stream. A trouble from before that is over, whenever it is heard of.
    answered: Option<Instant>,
}

impl Trail {
    pub(super) fn new(app: Arc<App>, items: Sender<Item>) -> Self {
        Self {
            log: app.news.log.clone(),
            app,
            items,
            said: None,
            is_known: false,
            answered: None,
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
            Start::Unknown => self.before_this_start().await?,
        };
        loop {
            // It counts as seen before the question, so that what comes meanwhile is asked for as well.
            let log = self.log.borrow_and_update().clone();
            if let Some(trouble) = log.trouble {
                // One that is over is not told. The events still wait for the next look, which brings the number of
                // the newest one.
                if self.answered.is_none_or(|answered| answered < trouble.from) {
                    self.cannot_read(trouble.cause).await?;
                }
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
                let answer = self.ask(question).await;
                #[expect(
                    clippy::disallowed_methods,
                    reason = "the order of the store's answers and the readings, within this \
                              process alone"
                )]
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
                    self.answered = Some(newest.found);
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

    /// The place right before the first event of this start of the node, once the store can be read.
    async fn before_this_start(&mut self) -> Option<Place> {
        let mut from = self.app.began;
        loop {
            match self.ask(move |events| look_back(events, from)).await {
                Ok(LookBack::Found(id)) => return Some(Place::after(id)),
                Ok(LookBack::Further(number)) => from = number,
                Err(no_answer) => self.try_later(no_answer).await?,
            }
        }
    }

    /// Asks the store, and keeps in mind when it answered.
    async fn ask<T: Send + 'static>(
        &mut self,
        question: impl FnOnce(&EventReader) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, NoAnswer> {
        let answer = self.app.events.ask(question).await;
        if !matches!(answer, Err(NoAnswer::Trouble(_))) {
            #[expect(
                clippy::disallowed_methods,
                reason = "the order of the store's answers and the readings, within this process \
                          alone"
            )]
            let now = Instant::now();
            self.answered = Some(now);
        }
        answer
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::sync::mpsc::{Receiver, channel};
    use tokio::time::{sleep, timeout};

    use super::super::news::Trouble;
    use super::*;
    use crate::answer::recording::StoreCause;
    use crate::tests::support::{Api, Site};

    /// What the desk says: nothing is wrong, or this since then.
    fn desk(trouble: Option<(StoreCause, Instant)>) -> Log {
        Log {
            newest: None,
            trouble: trouble.map(|(cause, from)| Trouble {
                cause: cause.into(),
                from,
            }),
        }
    }

    /// A stream that hears what the test says in place of the desk.
    fn follow(api: &Api, start: Start, log: Log) -> (watch::Sender<Log>, Receiver<Item>) {
        let (desk, log) = watch::channel(log);
        let (items, said) = channel(1);
        let trail = Trail {
            log,
            ..Trail::new(Arc::clone(&api.app), items)
        };
        tokio::spawn(trail.run(start));
        (desk, said)
    }

    async fn says_nothing(said: &mut Receiver<Item>) {
        let nothing = timeout(Duration::from_secs(60), said.recv()).await;
        assert!(nothing.is_err(), "{nothing:?}");
    }

    async fn tells_of(said: &mut Receiver<Item>, cause: StoreCause) {
        let told = timeout(Duration::from_secs(60), said.recv()).await;
        let is_told = matches!(told, Ok(Some(Item::Trouble(it))) if it == cause.into());
        assert!(is_told, "{told:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn after_a_reset_a_trouble_is_told_only_when_it_is_from_later() {
        let mut site = Site::new();
        site.until_clear();
        let api = Api::new(&site);
        // The store is back, and the desk has not heard of it yet.
        let older = desk(Some((StoreCause::TookTooLong, Instant::now())));
        let (desk_says, mut said) = follow(&api, Start::After(None), older.clone());
        let reset = said.recv().await;
        assert!(matches!(reset, Some(Item::Reset { .. })), "{reset:?}");
        says_nothing(&mut said).await;
        desk_says.send_replace(older);
        says_nothing(&mut said).await;

        let later = desk(Some((StoreCause::TookTooLong, Instant::now())));
        desk_says.send_replace(later);
        tells_of(&mut said, StoreCause::TookTooLong).await;
        desk_says.send_replace(desk(None));
        let readable = said.recv().await;
        assert!(matches!(readable, Some(Item::Readable(_))), "{readable:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_question_for_events_counts_when_the_store_answered_it_and_not_otherwise() {
        let mut site = Site::new();
        site.until_clear();
        let api = Api::new(&site);
        let older = desk(Some((StoreCause::Failed, Instant::now())));
        let (desk_says, mut said) = follow(&api, Start::After(EventId::parse("0")), desk(None));
        let readable = said.recv().await;
        assert!(matches!(readable, Some(Item::Readable(_))), "{readable:?}");
        for _ in 0..3 {
            let event = said.recv().await;
            assert!(matches!(event, Some(Item::Event { .. })), "{event:?}");
        }
        desk_says.send_replace(older);
        says_nothing(&mut said).await;

        let _hanging = api.app.events.hang().await;
        sleep(Duration::from_secs(1)).await;
        let later = desk(Some((StoreCause::Failed, Instant::now())));
        desk_says.send_replace(desk(None));
        tells_of(&mut said, StoreCause::TookTooLong).await;
        desk_says.send_replace(later);
        tells_of(&mut said, StoreCause::Failed).await;
    }

    /// One that asked would have to say that the store does not answer.
    #[tokio::test(start_paused = true)]
    async fn while_only_other_entries_come_a_stream_asks_for_no_event() {
        let mut site = Site::new();
        site.until_clear();
        let api = Api::new(&site);
        let newest = Newest::ask(&api.app.events, None).await.unwrap();
        let says = |newest: &Arc<Newest>| Log {
            newest: Some(Arc::clone(newest)),
            trouble: None,
        };
        let (desk, mut said) = follow(&api, Start::From(newest.place), says(&newest));
        let readable = said.recv().await;
        assert!(matches!(readable, Some(Item::Readable(_))), "{readable:?}");
        for _ in 0..3 {
            site.others(10);
            let known = Some(Arc::clone(&newest));
            let same = Newest::ask(&api.app.events, known).await.unwrap();
            assert!(Arc::ptr_eq(&same, &newest));
            let _hanging = api.app.events.hang().await;
            desk.send_replace(says(&same));
            says_nothing(&mut said).await;
        }
    }

    /// The store has more of them than it gives at once, and no news comes that would make the stream ask again.
    #[tokio::test(start_paused = true)]
    async fn a_stream_that_has_missed_more_than_two_pages_of_events_gets_each_of_them_at_once() {
        let mut site = Site::new();
        site.until_clear();
        site.events_again(2 * PAGE.get(), 2_000);
        let api = Api::new(&site);
        let (_desk, mut said) = follow(&api, Start::After(EventId::parse("0")), desk(None));
        let readable = said.recv().await;
        assert!(matches!(readable, Some(Item::Readable(_))), "{readable:?}");
        for number in 1..=2 * PAGE.get() as u64 + 3 {
            let event = timeout(Duration::from_secs(60), said.recv()).await;
            let is_next =
                matches!(&event, Ok(Some(Item::Event { stored, .. })) if stored.sequence == number);
            assert!(is_next, "{number}: {event:?}");
        }
        says_nothing(&mut said).await;
    }

    /// They are of the start before this one, and more than one question passes over.
    #[tokio::test(start_paused = true)]
    async fn a_stream_that_begins_before_the_first_answer_goes_back_over_events_that_cannot_be_read()
     {
        let mut site = Site::new();
        site.until_clear();
        site.events_again(150, 2_000);
        site.spoil("sequence > 2");
        let mut site = site.restart();
        site.until_clear();
        let api = Api::new(&site);
        let (_desk, mut said) = follow(&api, Start::Unknown, desk(None));
        let readable = said.recv().await;
        let is_after = |id: &EventId| id.sequence() == 2;
        assert!(
            matches!(&readable, Some(Item::Readable(id)) if is_after(id)),
            "{readable:?}"
        );
        for number in 3..=153 {
            let next = said.recv().await;
            assert!(
                matches!(next, Some(Item::Unreadable(it)) if it == number),
                "{number}: {next:?}"
            );
        }
        // The entry of the stop is between them.
        for number in 155..158 {
            let next = said.recv().await;
            let is_next =
                matches!(&next, Some(Item::Event { stored, .. }) if stored.sequence == number);
            assert!(is_next, "{number}: {next:?}");
        }
        says_nothing(&mut said).await;
    }

    /// More entries of other kinds are behind them than one question passes over.
    #[tokio::test(start_paused = true)]
    async fn a_stream_that_begins_before_the_first_answer_begins_with_the_events_of_this_start() {
        let mut site = Site::new();
        site.until_clear();
        let mut site = site.restart();
        site.others(200);
        site.until_clear();
        site.others(200);
        let api = Api::new(&site);
        let (_desk, mut said) = follow(&api, Start::Unknown, desk(None));
        let readable = said.recv().await;
        assert!(matches!(readable, Some(Item::Readable(_))), "{readable:?}");
        for number in 205..208 {
            let event = said.recv().await;
            let is_next =
                matches!(&event, Some(Item::Event { stored, .. }) if stored.sequence == number);
            assert!(is_next, "{event:?}");
        }
        says_nothing(&mut said).await;
    }
}
