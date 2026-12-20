//! The way of samples and down marks from a driver to whoever collects them.
//!
//! A driver never waits for its reader. The stream holds at most one sample and one down mark of
//! each point: a newer sample takes the place of everything that still waits for the same point, and
//! is counted as superseded. So a reader that is slow gets the latest of every point and not the
//! steps between, and one that stopped for good costs no more than its points do.

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kelva_base::clock::Moment;
use kelva_base::id::PointId;
use tokio::sync::Notify;

use super::sample::Sample;

/// One thing a driver found out about a point.
#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    /// The device answered.
    Sample(Sample),
    /// The point cannot be read. What is known of it no longer counts as current, until the next
    /// sample. It is told once for as long as the kind of the reason stays the same.
    Down(Down),
}

impl Update {
    /// The point it is about.
    #[must_use]
    pub const fn point(&self) -> PointId {
        match self {
            Self::Sample(sample) => sample.point,
            Self::Down(down) => down.point,
        }
    }
}

/// A point that cannot be read, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Down {
    /// The point.
    pub point: PointId,
    /// Why it cannot be read.
    pub reason: DownReason,
    /// Whether the device answers for other points. `false` when the whole device is lost or the
    /// driver does not run.
    pub is_alone: bool,
    /// When the driver found that out. All points that went down together have the same time.
    pub at: Moment,
}

impl fmt::Display for Down {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.reason.fmt(f)?;
        if self.is_alone {
            f.write_str(", for this point alone")?;
        }
        Ok(())
    }
}

/// Why a point cannot be read. The text of one is the driver's own and quotes no device.
///
/// The numbers count all requests to the device, or, for a point that is down alone, only those that
/// asked for that point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DownReason {
    /// The device left this many requests in a row unanswered.
    NoAnswer {
        /// How many.
        missed: u32,
    },
    /// The device turned this many requests in a row down as a whole.
    Refused {
        /// How many.
        missed: u32,
    },
    /// This many answers in a row could not be read, or did not say which device gave them.
    Unreadable {
        /// How many.
        missed: u32,
    },
    /// A router on the way to the device refuses the requests, or the node knows no way to it.
    NoRoute,
    /// Another device answered at the address, and the one configured has not answered since.
    Replaced,
    /// The driver failed, or its link did, and it starts again.
    DriverFailed,
    /// The driver was stopped.
    DriverStopped,
}

impl fmt::Display for DownReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAnswer { missed: 1 } => f.write_str("the device did not answer a request"),
            Self::NoAnswer { missed } => {
                write!(f, "the device did not answer {missed} requests in a row")
            }
            Self::Refused { missed: 1 } => f.write_str("the device refused a request"),
            Self::Refused { missed } => {
                write!(f, "the device refused {missed} requests in a row")
            }
            Self::Unreadable { missed: 1 } => {
                f.write_str("the device gave an answer that cannot be read")
            }
            Self::Unreadable { missed } => {
                write!(
                    f,
                    "the device gave {missed} answers in a row that cannot be read"
                )
            }
            Self::NoRoute => f.write_str("there is no route to the device"),
            Self::Replaced => f.write_str("another device was found at the device's address"),
            Self::DriverFailed => f.write_str("the driver failed and starts again"),
            Self::DriverStopped => f.write_str("the driver was stopped"),
        }
    }
}

/// The stream of updates of the points of one [`watch`](super::ReadHalf::watch) call.
///
/// Drop it to end the collection of those points.
#[derive(Debug)]
pub struct Updates(Arc<Mailbox>);

/// The driver's end of [`Updates`]. Dropping it ends the stream, once what waits is read.
#[derive(Debug)]
pub struct UpdateSink(Arc<Mailbox>);

#[derive(Debug, Default)]
struct Mailbox {
    waiting: Mutex<Waiting>,
    arrived: Notify,
}

#[derive(Debug, Default)]
struct Waiting {
    /// The points with something to deliver, the one that waits longest first.
    order: VecDeque<PointId>,
    of_point: BTreeMap<PointId, Undelivered>,
    superseded: u64,
    reader_left: bool,
    driver_left: bool,
}

/// What waits for one point. A down mark is never from before the sample beside it.
#[derive(Debug, Default)]
struct Undelivered {
    sample: Option<Sample>,
    down: Option<Down>,
}

impl Updates {
    /// The two ends of a new stream. Every driver makes one for each
    /// [`watch`](super::ReadHalf::watch) call.
    #[must_use]
    pub fn channel() -> (UpdateSink, Self) {
        let mailbox = Arc::new(Mailbox::default());
        (UpdateSink(Arc::clone(&mailbox)), Self(mailbox))
    }

    /// The next update, as soon as there is one. `None` when there will be none any more: the driver
    /// has stopped, or no point of the stream is watched any longer.
    ///
    /// A call that is dropped before it is done loses nothing.
    pub async fn next(&mut self) -> Option<Update> {
        loop {
            // Asked for before the look, so that an update between the two is not slept through.
            let arrived = self.0.arrived.notified();
            {
                let mut waiting = self.0.waiting();
                if let Some(update) = waiting.take() {
                    return Some(update);
                }
                if waiting.driver_left {
                    return None;
                }
            }
            arrived.await;
        }
    }

    /// How many updates were dropped unread because the point had a newer sample.
    #[must_use]
    pub fn superseded(&self) -> u64 {
        self.0.waiting().superseded
    }
}

impl Drop for Updates {
    fn drop(&mut self) {
        let mut waiting = self.0.waiting();
        waiting.reader_left = true;
        waiting.order.clear();
        waiting.of_point.clear();
    }
}

impl UpdateSink {
    /// Puts an update on its way. It never waits. `false` when nobody reads the stream any more.
    pub fn send(&self, update: Update) -> bool {
        let mut waiting = self.0.waiting();
        if waiting.reader_left {
            return false;
        }
        waiting.put(update);
        drop(waiting);
        self.0.arrived.notify_one();
        true
    }

    /// Takes back what waits for a point that is no longer watched.
    pub fn forget(&self, point: PointId) {
        let mut waiting = self.0.waiting();
        if waiting.of_point.remove(&point).is_some() {
            waiting.order.retain(|other| *other != point);
        }
    }

    /// Whether anybody still reads the stream.
    #[must_use]
    pub fn has_reader(&self) -> bool {
        !self.0.waiting().reader_left
    }

    /// How many updates were dropped unread because the point had a newer sample.
    #[must_use]
    pub fn superseded(&self) -> u64 {
        self.0.waiting().superseded
    }
}

impl Drop for UpdateSink {
    fn drop(&mut self) {
        self.0.waiting().driver_left = true;
        self.0.arrived.notify_one();
    }
}

impl Mailbox {
    fn waiting(&self) -> MutexGuard<'_, Waiting> {
        // No code that can panic runs between two changes that belong together.
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Waiting {
    fn put(&mut self, update: Update) {
        let point = update.point();
        let before = self.of_point.entry(point).or_insert_with(|| {
            self.order.push_back(point);
            Undelivered::default()
        });
        let dropped = match update {
            Update::Sample(sample) => {
                let down = before.down.take().is_some();
                u64::from(before.sample.replace(sample).is_some()) + u64::from(down)
            }
            // The sample before it stays: it is the last thing the device said.
            Update::Down(down) => u64::from(before.down.replace(down).is_some()),
        };
        self.superseded += dropped;
    }

    fn take(&mut self) -> Option<Update> {
        let point = *self.order.front()?;
        let undelivered = self.of_point.get_mut(&point)?;
        let sample = undelivered.sample.take().map(Update::Sample);
        let update = sample.or_else(|| undelivered.down.take().map(Update::Down));
        if undelivered.down.is_none() {
            self.of_point.remove(&point);
            self.order.pop_front();
        }
        update
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::time::{Duration, UNIX_EPOCH};

    use kelva_base::clock::SimulatedClock;
    use tokio::time::timeout;

    use super::*;
    use crate::contract::sample::{Value, Via};

    struct Feed {
        clock: SimulatedClock,
        sink: UpdateSink,
        updates: Updates,
    }

    impl Feed {
        fn new() -> Self {
            let (sink, updates) = Updates::channel();
            Self {
                clock: SimulatedClock::starting_at(UNIX_EPOCH),
                sink,
                updates,
            }
        }

        fn sample(&self, point: u8, number: f64) -> Update {
            Update::Sample(Sample {
                point: id(point),
                value: Ok(Value::Number(number)),
                unit: Ok(None),
                flags: None,
                arrived: self.clock.clock().now(),
                device_time: None,
                via: Via::Poll,
            })
        }

        fn down(&self, point: u8) -> Update {
            Update::Down(Down {
                point: id(point),
                reason: DownReason::NoAnswer { missed: 3 },
                is_alone: false,
                at: self.clock.clock().now(),
            })
        }
    }

    fn id(number: u8) -> PointId {
        PointId::mint(UNIX_EPOCH, [number; 10]).unwrap()
    }

    #[tokio::test]
    async fn a_reader_that_keeps_up_gets_every_update_in_order() {
        let mut feed = Feed::new();
        for update in [feed.sample(1, 1.0), feed.sample(2, 2.0), feed.down(1)] {
            assert!(feed.sink.send(update.clone()));
            assert_eq!(feed.updates.next().await, Some(update));
        }
        assert_eq!(feed.updates.superseded(), 0);
    }

    #[tokio::test]
    async fn a_slow_reader_gets_the_latest_sample_of_each_point_and_the_count_of_the_others() {
        let mut feed = Feed::new();
        for number in 0..1000 {
            feed.sink.send(feed.sample(1, f64::from(number)));
            feed.sink.send(feed.sample(2, f64::from(-number)));
        }
        assert_eq!(feed.updates.next().await, Some(feed.sample(1, 999.0)));
        assert_eq!(feed.updates.next().await, Some(feed.sample(2, -999.0)));
        assert_eq!(feed.updates.superseded(), 1998);
        let nothing = timeout(Duration::from_millis(1), feed.updates.next()).await;
        assert!(nothing.is_err());
    }

    #[tokio::test]
    async fn a_down_mark_comes_after_the_last_sample_and_only_a_newer_sample_ends_it() {
        let mut feed = Feed::new();
        feed.sink.send(feed.sample(1, 1.0));
        feed.sink.send(feed.down(1));
        assert_eq!(feed.updates.next().await, Some(feed.sample(1, 1.0)));
        assert_eq!(feed.updates.next().await, Some(feed.down(1)));

        feed.sink.send(feed.sample(1, 1.0));
        feed.sink.send(feed.down(1));
        feed.sink.send(feed.sample(1, 2.0));
        assert_eq!(feed.updates.next().await, Some(feed.sample(1, 2.0)));
        assert_eq!(feed.updates.superseded(), 2);
    }

    #[tokio::test]
    async fn a_sample_between_two_reads_does_not_jump_the_down_mark_before_it() {
        let mut feed = Feed::new();
        feed.sink.send(feed.sample(1, 1.0));
        feed.sink.send(feed.down(1));
        assert_eq!(feed.updates.next().await, Some(feed.sample(1, 1.0)));
        // The down mark still waits. A newer sample says more than it does.
        feed.sink.send(feed.sample(1, 2.0));
        assert_eq!(feed.updates.next().await, Some(feed.sample(1, 2.0)));
        assert_eq!(feed.updates.superseded(), 1);
    }

    #[tokio::test]
    async fn a_stream_ends_when_the_driver_lets_go_and_what_waited_was_read() {
        let mut feed = Feed::new();
        feed.sink.send(feed.down(1));
        let down = feed.down(1);
        drop(feed.sink);
        assert_eq!(feed.updates.next().await, Some(down));
        assert_eq!(feed.updates.next().await, None);
        assert_eq!(feed.updates.next().await, None);
    }

    #[tokio::test]
    async fn a_driver_learns_that_nobody_reads_any_more() {
        let feed = Feed::new();
        assert!(feed.sink.has_reader());
        drop(feed.updates);
        assert!(!feed.sink.has_reader());
        let late = Update::Down(Down {
            point: id(1),
            reason: DownReason::NoRoute,
            is_alone: false,
            at: feed.clock.clock().now(),
        });
        assert!(!feed.sink.send(late));
    }

    #[tokio::test]
    async fn a_forgotten_point_leaves_nothing_behind() {
        let mut feed = Feed::new();
        feed.sink.send(feed.sample(1, 1.0));
        feed.sink.send(feed.sample(2, 2.0));
        feed.sink.forget(id(1));
        feed.sink.forget(id(3));
        assert_eq!(feed.updates.next().await, Some(feed.sample(2, 2.0)));
        feed.sink.send(feed.sample(1, 3.0));
        assert_eq!(feed.updates.next().await, Some(feed.sample(1, 3.0)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_reader_that_waits_is_woken_by_an_update_and_by_the_end() {
        let mut feed = Feed::new();
        let sample = feed.sample(1, 1.0);
        let reader = tokio::spawn(async move {
            let first = feed.updates.next().await;
            (first, feed.updates.next().await)
        });
        tokio::time::sleep(Duration::from_secs(1)).await;
        feed.sink.send(sample.clone());
        tokio::time::sleep(Duration::from_secs(1)).await;
        drop(feed.sink);
        assert_eq!(reader.await.unwrap(), (Some(sample), None));
    }
}
