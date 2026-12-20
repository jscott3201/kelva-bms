//! One reading of everything a second, for all the streams.

use std::sync::Arc;

use kelva_base::clock::{Clock, Moment};
use kelva_points::table::{LatestValues, Reading};
use tokio::sync::watch;
use tokio::time::{MissedTickBehavior, interval};

use crate::answer::fault::{RuleAnswer, StoreTrouble};
use crate::app::{App, NoAnswer, WatchedRule};
use crate::event_id::newest;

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
    /// When. The clock was read after the points, so that no age is of a later moment.
    pub(crate) at: Moment,
    /// In the order of the ids. The set of points does not change while the node runs.
    pub(crate) points: Vec<Reading>,
    pub(crate) rules: Vec<RuleAnswer>,
}

/// How the event store stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Log {
    /// This is the number of the newest event.
    Newest(u64),
    /// It cannot be read.
    Trouble(StoreTrouble),
}

impl News {
    /// News of nothing yet, and the desk that brings the first.
    pub(crate) fn new(nothing: Tick) -> (NewsDesk, Self) {
        let (tick_sender, ticks) = watch::channel(Arc::new(nothing));
        let (log_sender, log) = watch::channel(Log::Newest(0));
        let desk = NewsDesk {
            ticks: tick_sender,
            log: log_sender,
        };
        (desk, Self { ticks, log })
    }
}

impl Tick {
    pub(crate) fn read(clock: &Clock, points: &LatestValues, rules: &[WatchedRule]) -> Self {
        let points = points.read_many(points.points());
        let rules = rules.iter().map(WatchedRule::now).collect();
        Self {
            at: clock.now(),
            points: points.into_iter().flatten().collect(),
            rules,
        }
    }
}

impl NewsDesk {
    /// Brings news until it is dropped. The two sides do not wait for each other, so a disk that hangs keeps
    /// no value of a point from a stream.
    pub(crate) async fn run(self, app: Arc<App>) {
        let Self { ticks, log } = self;
        let every = || {
            let mut every = interval(app.limits.tick);
            every.set_missed_tick_behavior(MissedTickBehavior::Delay);
            every
        };
        let read_points = async {
            let mut every = every();
            loop {
                every.tick().await;
                ticks.send_replace(Arc::new(Tick::read(&app.clock, &app.points, &app.rules)));
            }
        };
        let ask_for_events = async {
            let mut every = every();
            loop {
                every.tick().await;
                let now = match app.events.ask(newest).await {
                    Ok(newest) => Log::Newest(newest),
                    Err(NoAnswer::Trouble(trouble)) => Log::Trouble(trouble),
                    // Only the count was asked for.
                    Err(NoAnswer::Unreadable(_)) => Log::Trouble(StoreTrouble::Failed),
                };
                log.send_if_modified(|before| {
                    let is_new = *before != now;
                    *before = now;
                    is_new
                });
            }
        };
        tokio::join!(read_points, ask_for_events);
    }
}
