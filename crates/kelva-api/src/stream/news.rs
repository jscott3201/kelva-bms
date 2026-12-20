//! One reading of everything a second, for all the streams.

use std::sync::Arc;

use kelva_base::clock::{Clock, Moment};
use kelva_faults::event::StoredEvent;
use kelva_faults::reader::EventReader;
use kelva_faults::store::StoreError;
use kelva_points::table::{LatestValues, Reading};
use tokio::sync::watch;
use tokio::time::{Instant, MissedTickBehavior, interval};

use super::inspection::Inspection;
use crate::answer::fault::RuleAnswer;
use crate::answer::recording::StoreTrouble;
use crate::app::{App, WatchedRule, read_points};
use crate::place::Place;

/// What the streams wait for.
#[derive(Clone, Debug)]
pub(crate) struct News {
    pub(crate) ticks: watch::Receiver<Arc<Tick>>,
    pub(crate) log: watch::Receiver<Log>,
}

/// Where [`News`] come from. When it is gone no news come any more, and the streams say so.
#[derive(Debug)]
pub(crate) struct NewsDesk {
    ticks: watch::Sender<Arc<Tick>>,
    log: watch::Sender<Log>,
}

/// Every point and every rule, read together.
#[derive(Debug)]
pub(crate) struct Tick {
    /// When, by [`read_points`].
    pub(crate) at: Moment,
    /// The same on the clock that the streams wait by. A stream ends when this is too long ago, whatever else
    /// it did meanwhile.
    pub(crate) read: Instant,
    /// In the order of the ids. The set of points does not change while the node runs.
    pub(crate) points: Vec<Reading>,
    pub(crate) rules: Vec<RuleAnswer>,
}

/// How the event store stands.
#[derive(Clone, Debug)]
pub(crate) struct Log {
    /// The newest events when the store last answered. `None` until its first answer. Whoever sees them here
    /// gets a tick that was read after them.
    pub(crate) newest: Option<Arc<Newest>>,
    /// How many events are known to be unreadable.
    pub(crate) unreadable: u64,
    /// What was wrong at the last question, if anything.
    pub(crate) trouble: Option<StoreTrouble>,
}

/// The end of the list of events, read at one go.
#[derive(Debug)]
pub(crate) struct Newest {
    pub(crate) place: Place,
    /// The last event of each rule and equipment. `None` when one of them cannot be read.
    pub(crate) last_events: Option<Vec<StoredEvent>>,
    /// They were in the store by then. What the rules say now has to be read later than this, or it is from
    /// before these events.
    pub(crate) found: Instant,
}

impl News {
    /// News of nothing yet, and the desk that brings the first.
    pub(crate) fn new(nothing: Tick) -> (NewsDesk, Self) {
        let (tick_sender, ticks) = watch::channel(Arc::new(nothing));
        let (log_sender, log) = watch::channel(Log {
            newest: None,
            unreadable: 0,
            // Nobody has had an answer. A stream waits for the first one before it says so.
            trouble: Some(StoreTrouble::TookTooLong),
        });
        let desk = NewsDesk {
            ticks: tick_sender,
            log: log_sender,
        };
        (desk, Self { ticks, log })
    }
}

impl Tick {
    pub(crate) fn read(clock: &Clock, points: &LatestValues, rules: &[WatchedRule]) -> Self {
        let read = Instant::now();
        let (at, points) = read_points(clock, points, points.points());
        Self {
            at,
            read,
            points,
            rules: rules.iter().map(WatchedRule::now).collect(),
        }
    }
}

impl Newest {
    pub(crate) fn read(events: &EventReader) -> Result<Self, StoreError> {
        let place = Place::newest(events)?;
        // They come after the place. So an event that is stored between the two comes twice, and none is left out.
        let last_events = match events.latest() {
            Ok(last) => Some(last),
            Err(StoreError::Unreadable { .. }) => None,
            Err(error) => return Err(error),
        };
        Ok(Self {
            place,
            last_events,
            found: Instant::now(),
        })
    }
}

impl NewsDesk {
    /// Brings news until it is dropped. The two sides do not wait for each other, so a disk that hangs keeps
    /// no value of a point from a stream. New events bring a reading of their own, so that they need not wait
    /// for the next one to be told.
    pub(crate) async fn run(self, app: Arc<App>) {
        let Self { ticks, log } = self;
        let every = || {
            let mut every = interval(app.limits.tick);
            every.set_missed_tick_behavior(MissedTickBehavior::Delay);
            every
        };
        let read = || {
            let tick = Tick::read(&app.clock, &app.points, &app.rules);
            ticks.send_replace(Arc::new(tick));
        };
        let read_points = async {
            let mut every = every();
            loop {
                every.tick().await;
                read();
            }
        };
        let ask_for_events = async {
            let mut every = every();
            let mut inspection = Inspection::default();
            loop {
                every.tick().await;
                let known = log.borrow().newest.as_ref().map(|newest| newest.place);
                let mut next = inspection.clone();
                let of_the_node = Arc::clone(&app);
                let question = move |events: &EventReader| {
                    let newest = if known == Some(Place::newest(events)?) {
                        None
                    } else {
                        Some(Newest::read(events)?)
                    };
                    next.go_on(events, |stored| !of_the_node.is_of_this_session(stored))?;
                    Ok((newest, next))
                };
                let answer = app.events.ask(question).await;
                if let Ok((Some(_), _)) = answer {
                    // Before anybody hears of them.
                    read();
                }
                // It is news also when it is the same. A stream that had no answer of its own asks again then.
                log.send_modify(|log| match answer {
                    Ok((newest, next)) => {
                        log.trouble = None;
                        log.unreadable = next.unreadable();
                        inspection = next;
                        if let Some(newest) = newest {
                            log.newest = Some(Arc::new(newest));
                        }
                    }
                    Err(no_answer) => log.trouble = Some(no_answer.into()),
                });
            }
        };
        tokio::join!(read_points, ask_for_events);
    }
}
