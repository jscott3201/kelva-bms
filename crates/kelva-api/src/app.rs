//! What the operations do. Each one is a function here that takes and gives plain types and knows nothing of
//! HTTP, so that every other way into the node can call the same one.

use std::num::{NonZeroU32, NonZeroUsize};
use std::sync::Arc;
use std::time::Duration;

use kelva_base::clock::{Clock, Moment};
use kelva_base::id::{EquipmentId, PointId};
use kelva_faults::event::StoredEvent;
use kelva_faults::reader::EventReader;
use kelva_faults::recorder::Monitor;
use kelva_faults::store::StoreError;
use kelva_points::command::{BootId, Commands};
use kelva_points::table::{LatestValues, Reading};
use tokio::sync::{Mutex, Semaphore, watch};
use tokio::task::spawn_blocking;
use tokio::time::timeout;

use crate::answer::fault::{EventPage, FaultEvent, RuleAnswer};
use crate::answer::point::{PointAnswer, PointPage};
use crate::answer::recording::{EventLog, StoreTrouble};
use crate::changes::Changes;
use crate::event_id::EventId;
use crate::limits::Limits;
use crate::place::Place;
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
    /// The way to the command path. Whoever starts the node runs the path, and goes on running it until
    /// [`serve`](crate::serve()) has ended.
    pub commands: Commands,
    /// The run of the boot clock, the same as in the settings of the command path.
    pub boot: BootId,
    /// How many commands the node takes in a minute, from all callers together.
    /// [`COMMANDS_PER_MINUTE`](crate::COMMANDS_PER_MINUTE) unless the settings of the node say otherwise. A release
    /// counts for none.
    pub commands_per_minute: NonZeroU32,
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
    pub(crate) changes: Changes,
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

/// Reads points, and says when. Those that the node does not have are left out.
///
/// The clock is read first. Whoever adds the time since then to the age of a value makes it too old by a moment,
/// and never too young.
pub(crate) fn read_points(
    clock: &Clock,
    points: &LatestValues,
    ids: impl IntoIterator<Item = PointId>,
) -> (Moment, Vec<Reading>) {
    let at = clock.now();
    let readings = points.read_many(ids);
    (at, readings.into_iter().flatten().collect())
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
        let (at, readings) = read_points(&self.clock, &self.points, ids);
        let points = readings.iter();
        let points = points.map(|reading| PointAnswer::new(reading, at.civil()));
        let points = points.collect();
        PointPage { points, next }
    }

    pub(crate) fn read_point(&self, point: PointId) -> Result<PointAnswer, Problem> {
        let (at, readings) = read_points(&self.clock, &self.points, [point]);
        let reading = readings.first().ok_or_else(|| {
            Problem::new(
                Code::UnknownPoint,
                "The id has the right form, and no point has it.",
            )
        })?;
        Ok(PointAnswer::new(reading, at.civil()))
    }

    pub(crate) async fn list_events(&self, page: Page<After>) -> Result<EventPage, Problem> {
        let unknown = || {
            Problem::new(
                Code::UnknownEvent,
                "The events here are not those that the number or id is from. Start again from 0: the events would never come otherwise.",
            )
        };
        let Page { after, limit } = page;
        let rules = || -> Vec<_> { self.rules.iter().map(WatchedRule::now).collect() };
        let before = EventLog::new(None, &rules());
        let found = self
            .events
            .ask(move |events| match after {
                After::Number(sequence) => {
                    let page = events.after(sequence, limit)?;
                    Ok((page.newest >= sequence).then_some(page))
                }
                After::Event(id) => Place::after(id).those_after(events, limit),
            })
            .await?;
        let found = found.ok_or_else(unknown)?;
        let last = found.events.last().map(|stored| stored.sequence);
        let more = last.is_some_and(|last| last < found.newest);
        // After the events, so that none of them is newer than what its rule says here.
        let rules = rules();
        // One that waited before the page was read and is stored by now may not be in the page. One that came
        // since then is not in it either.
        let event_log = match before {
            EventLog::AllStored => EventLog::new(None, &rules),
            before => before,
        };
        Ok(EventPage {
            more,
            // A page that is not full has no more after it otherwise.
            ends_before_unreadable: more && found.events.len() < limit.get(),
            newest: found.newest,
            events: found.events.iter().map(FaultEvent::new).collect(),
            event_log,
            rules,
        })
    }

    /// Whether the event is of a session that runs. One of an earlier session says nothing about what a rule
    /// says now.
    pub(crate) fn is_of_this_session(&self, stored: &StoredEvent) -> bool {
        let event = &stored.event;
        self.rules.iter().any(|watched| {
            watched.rule == event.subject.rule
                && watched.equipment == event.subject.equipment
                && watched.monitor.status().session == event.session
        })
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

impl From<NoAnswer> for StoreTrouble {
    fn from(no_answer: NoAnswer) -> Self {
        match no_answer {
            NoAnswer::Trouble(trouble) => trouble,
            // For a question that is not for this event.
            NoAnswer::Unreadable(_) => Self::Failed,
        }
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
