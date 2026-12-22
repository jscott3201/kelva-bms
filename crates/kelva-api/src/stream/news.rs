//! One reading of everything a second, for all the streams.

use std::sync::Arc;

use kelva_base::clock::{Clock, Moment};
use kelva_faults::event::StoredEvent;
use kelva_faults::reader::EventReader;
use kelva_points::table::{LatestValues, Reading};
use tokio::sync::watch;
use tokio::time::{Instant, MissedTickBehavior, interval};

use crate::answer::fault::RuleAnswer;
use crate::answer::recording::{StoreCause, StoreTrouble};
use crate::app::{App, EventStore, NoAnswer, WatchedRule, read_points};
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
    /// What was wrong at the last question, if anything.
    pub(crate) trouble: Option<Trouble>,
}

/// Why a question to the store had no answer, and from when that is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Trouble {
    pub(crate) cause: StoreTrouble,
    /// Whoever had an answer of the store later than this knows better.
    pub(crate) from: Instant,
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
            // Nobody has had an answer. A stream waits for the first one before it says so.
            trouble: Some(Trouble {
                cause: StoreCause::TookTooLong.into(),
                #[expect(
                    clippy::disallowed_methods,
                    reason = "the order of the store's answers and the readings, within this \
                              process alone"
                )]
                from: Instant::now(),
            }),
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
        #[expect(
            clippy::disallowed_methods,
            reason = "where a stream's wait for the next reading begins, on Tokio's clock, and the \
                      order of the readings and the store's answers, within this process alone; \
                      the age of a value goes by `at`"
        )]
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
    /// Asks the store for them. Gives `known` back when that is still the end of the list.
    ///
    /// When the last events cannot be read the rest goes on without them: they can be old, and on a page of the
    /// file that is damaged. They are asked for again each time then.
    pub(crate) async fn ask(
        events: &EventStore,
        known: Option<Arc<Self>>,
    ) -> Result<Arc<Self>, NoAnswer> {
        let question = move |events: &EventReader| {
            let place = Place::newest(events)?;
            let is_the_end =
                |known: &Arc<Self>| known.place == place && known.last_events.is_some();
            // They come after the place. So an event that is stored between the two comes twice, and none is
            // left out.
            Ok(known
                .filter(is_the_end)
                .ok_or_else(|| (place, events.latest().ok())))
        };
        let answer = events.ask(question).await?;
        // After the answer, or an event from since then could pass for an older one.
        #[expect(
            clippy::disallowed_methods,
            reason = "the order of the store's answers and the readings, within this process \
                      alone"
        )]
        let found = Instant::now();
        Ok(answer.unwrap_or_else(|(place, last_events)| {
            Arc::new(Self {
                place,
                last_events,
                found,
            })
        }))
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
            loop {
                every.tick().await;
                let known = log.borrow().newest.clone();
                #[expect(
                    clippy::disallowed_methods,
                    reason = "the order of the store's answers and the readings, within this \
                              process alone"
                )]
                let asked = Instant::now();
                let answer = Newest::ask(&app.events, known.clone()).await;
                if let Ok(newest) = &answer
                    && known.is_none_or(|known| !Arc::ptr_eq(&known, newest))
                {
                    // Before anybody hears of them.
                    read();
                }
                // It is news also when it is the same. A stream that had no answer of its own asks again then.
                log.send_modify(|log| match answer {
                    Ok(newest) => {
                        *log = Log {
                            newest: Some(newest),
                            trouble: None,
                        }
                    }
                    Err(no_answer) => {
                        let cause = no_answer.into();
                        // Not from now: this can come late, after the store has answered somebody else.
                        let from = if cause == StoreCause::TookTooLong.into() {
                            asked + app.limits.store_time
                        } else {
                            asked
                        };
                        log.trouble = Some(Trouble { cause, from });
                    }
                });
            }
        };
        tokio::join!(read_points, ask_for_events);
    }
}
