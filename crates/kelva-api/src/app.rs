//! What the operations do. Each one is a function here that takes and gives plain types and knows nothing of
//! HTTP, so that every other way into the node can call the same one.

use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_base::id::{EquipmentId, PointId};
use kelva_faults::event::StoredEvent;
use kelva_faults::reader::EventReader;
use kelva_faults::recorder::Monitor;
use kelva_faults::store::StoreError;
use kelva_points::table::LatestValues;
use tokio::sync::{Mutex, Semaphore, watch};
use tokio::task::spawn_blocking;
use tokio::time::timeout;

use crate::answer::fault::{EventPage, FaultEvent, RuleAnswer, StoreTrouble};
use crate::answer::point::{PointAnswer, PointPage};
use crate::event_id::EventId;
use crate::limits::Limits;
use crate::problem::{Code, Problem};
use crate::stream::news::News;

/// The parts of the node that the API serves. Whoever starts the node makes them; the API starts none.
#[derive(Debug)]
pub struct State {
    /// The clock that everything here was read with.
    pub clock: Clock,
    /// The latest value of every point.
    pub points: LatestValues,
    /// The fault events. Open it after the recorder has opened the file, and for the API alone.
    pub events: EventReader,
    /// Every fault rule that is recorded into the file of `events`.
    pub rules: Vec<WatchedRule>,
}

/// A fault rule on a piece of equipment, with what says how it stands now. The monitor itself does not say
/// whose it is.
#[derive(Clone, Debug)]
pub struct WatchedRule {
    /// The id of the rule's bundle, such as `AHU-0039`. It must be the one that the events have.
    pub rule: String,
    /// The equipment that the rule watches. It must be the one that the events have.
    pub equipment: EquipmentId,
    /// The monitor of its recording.
    pub monitor: Monitor,
}

impl WatchedRule {
    /// What the rule says now, and not what it said last.
    pub(crate) fn now(&self) -> RuleAnswer {
        RuleAnswer::new(&self.rule, self.equipment, &self.monitor.status())
    }
}

/// What every request shares.
#[derive(Debug)]
pub(crate) struct App {
    pub(crate) clock: Clock,
    pub(crate) points: LatestValues,
    pub(crate) events: EventStore,
    pub(crate) rules: Vec<WatchedRule>,
    pub(crate) limits: Limits,
    /// One permit for each stream that may be open.
    pub(crate) streams: Arc<Semaphore>,
    /// What the streams are told, once a second.
    pub(crate) news: News,
    /// True once the node stops.
    pub(crate) stopping: watch::Receiver<bool>,
}

/// Which entries of a list are asked for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Page<After> {
    pub(crate) after: After,
    pub(crate) limit: NonZeroUsize,
}

/// Where a list of events begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum After {
    /// After the event with this number, whichever event that is.
    Number(u64),
    /// After this very event.
    Event(EventId),
}

impl App {
    /// The points after the one with the id `after`, which need not be there.
    pub(crate) fn list_points(&self, page: Page<Option<PointId>>) -> PointPage {
        let limit = page.limit.get();
        let after = self.points.points().filter(|id| page.after < Some(*id));
        // One more than asked for, to know whether there is one.
        let mut ids: Vec<PointId> = after.take(limit.saturating_add(1)).collect();
        let has_more = ids.len() > limit;
        ids.truncate(limit);
        let next = ids.last().filter(|_| has_more).map(ToString::to_string);
        let readings = self.points.read_many(ids);
        // It comes after the points were read, so no age is of a later moment.
        let at = self.clock.now().civil();
        let points = readings
            .iter()
            .flatten()
            .map(|reading| PointAnswer::new(reading, at))
            .collect();
        PointPage { points, next }
    }

    pub(crate) fn read_point(&self, point: PointId) -> Result<PointAnswer, Problem> {
        let reading = self.points.read(point).map_err(|_| {
            Problem::new(
                Code::UnknownPoint,
                "The id has the right form, and no point has it.",
            )
        })?;
        Ok(PointAnswer::new(&reading, self.clock.now().civil()))
    }

    pub(crate) async fn list_events(&self, page: Page<After>) -> Result<EventPage, Problem> {
        let unknown = || {
            Problem::new(
                Code::UnknownEvent,
                "The events here are not those that the number or id is from. Start again from 0: the events would never come otherwise.",
            )
        };
        let Page { after, limit } = page;
        let found = self
            .events
            .ask(move |events| match after {
                After::Number(sequence) => {
                    let page = events.after(sequence, limit)?;
                    Ok((page.newest >= sequence).then_some(page))
                }
                After::Event(id) => id.those_after(events, limit),
            })
            .await?;
        let found = found.ok_or_else(unknown)?;
        let last = found.events.last().map(|stored| stored.sequence);
        Ok(EventPage {
            more: last.is_some_and(|last| last < found.newest),
            newest: found.newest,
            events: found.events.iter().map(FaultEvent::new).collect(),
            rules: self.rules.iter().map(WatchedRule::now).collect(),
        })
    }

    /// Those of the `last` events that are of the session that runs. One of an earlier session says nothing
    /// about what a rule says now.
    pub(crate) fn of_this_session(&self, last: &[StoredEvent]) -> Vec<FaultEvent> {
        let is_of_this_session = |stored: &&StoredEvent| {
            let event = &stored.event;
            self.rules.iter().any(|watched| {
                watched.rule == event.subject.rule
                    && watched.equipment == event.subject.equipment
                    && watched.monitor.status().session == event.session
            })
        };
        let last = last.iter().filter(is_of_this_session);
        last.map(FaultEvent::new).collect()
    }
}

/// The one reader of the events. Every question takes its turn, and waits for the disk on a thread for that
/// and never on one that serves requests.
#[derive(Debug)]
pub(crate) struct EventStore {
    reader: Arc<Mutex<EventReader>>,
    longest: Duration,
}

/// Why a question to the event store has no answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum NoAnswer {
    /// The next event is there and cannot be read. This is its number.
    Unreadable(u64),
    /// The store cannot be read at the moment.
    Trouble(StoreTrouble),
}

impl EventStore {
    pub(crate) fn new(reader: EventReader, longest: Duration) -> Self {
        Self {
            reader: Arc::new(Mutex::new(reader)),
            longest,
        }
    }

    /// Asks the store. When that takes too long the caller gets its answer and the question runs on, with
    /// the turn: a disk that hangs holds one thread and not one for each request.
    pub(crate) async fn ask<T: Send + 'static>(
        &self,
        question: impl FnOnce(&EventReader) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, NoAnswer> {
        let reader = Arc::clone(&self.reader);
        let answer = async {
            let reader = reader.lock_owned().await;
            spawn_blocking(move || question(&reader)).await
        };
        match timeout(self.longest, answer).await {
            Ok(Ok(Ok(answer))) => Ok(answer),
            Ok(Ok(Err(StoreError::Unreadable { sequence, .. }))) => {
                Err(NoAnswer::Unreadable(sequence))
            }
            Ok(Ok(Err(error))) => Err(NoAnswer::Trouble((&error).into())),
            // The question panicked.
            Ok(Err(_)) => Err(NoAnswer::Trouble(StoreTrouble::Failed)),
            Err(_) => Err(NoAnswer::Trouble(StoreTrouble::TookTooLong)),
        }
    }

    /// Takes the turn and keeps it, as a question does that hangs on a disk.
    #[cfg(test)]
    pub(crate) async fn hang(&self) -> tokio::sync::OwnedMutexGuard<EventReader> {
        Arc::clone(&self.reader).lock_owned().await
    }

    /// Waits until no question runs.
    pub(crate) async fn is_free(&self) {
        drop(self.reader.lock().await);
    }
}

impl From<NoAnswer> for Problem {
    fn from(no_answer: NoAnswer) -> Self {
        let trouble = match no_answer {
            NoAnswer::Unreadable(sequence) => return Self::unreadable_event(sequence),
            NoAnswer::Trouble(trouble) => trouble,
        };
        let why = match trouble {
            StoreTrouble::Busy => "Something else keeps the file of the events busy.",
            StoreTrouble::DiskFull => "The disk with the events is full.",
            StoreTrouble::ReadOnly => "The file of the events may not be written to.",
            StoreTrouble::Gone => "The file of the events is no longer at its place.",
            StoreTrouble::WrongFile => {
                "The file of the events is not one of this version of the node."
            }
            StoreTrouble::TookTooLong => "The store of the events did not answer in time.",
            StoreTrouble::Failed => "The store of the events failed.",
        };
        Self::new(Code::EventsUnavailable, why)
    }
}
