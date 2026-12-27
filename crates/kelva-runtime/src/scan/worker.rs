//! What one scan thread does: it waits until a frame is due and runs it, and it looks at its requests in
//! between.
//!
//! It has no thread and no queue of its own. Whoever runs it hands it the way to wait, which is the queue
//! of requests on a real thread, and simulated time in a test.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::time::Duration;

use kelva_base::clock::trust::ClockTrust;
use kelva_base::clock::{Clock, MonotonicTime};
use kelva_base::supervision::Heartbeat;
use kelva_points::table::LatestValues;
use tracing::warn;

use super::meter::ThreadMeter;
use super::overruns::Overruns;
use super::placement::Place;
use crate::boundary::contain;
use crate::frame::Frame;
use crate::instance::Instance;
use crate::period::Period;
use crate::sink::FrameSink;
use crate::state_writer::Captures;

/// The longest wait before the clock is read again. The operating system's timers need not count the
/// time in which the machine was suspended, and the node's clock does. So after a suspend a frame is at
/// most this much later than it has to be.
const LONGEST_WAIT: Duration = Duration::from_secs(1);

/// How many requests wait for one thread at most. It takes as many between two frames.
pub(super) const REQUESTS: usize = 16;

/// What somebody asks of a thread.
pub(super) enum Request {
    /// To run this instance from now on.
    Run(Box<Entry>),
    /// To give the instance with this number back. When it has none the sender is dropped.
    GiveBack {
        number: u64,
        /// It has room for the instance, so the thread does not wait for whoever takes it.
        to: SyncSender<Instance>,
    },
}

/// What ended a wait.
pub(super) enum Heard {
    /// Its time is over.
    Nothing,
    Request(Request),
    /// Nobody can ask for anything any more, and nobody waits to: the thread is to stop.
    Stop,
}

/// An instance on its thread.
pub(super) struct Entry {
    /// It rises with each instance that is added. Of two whose frames are due at once, the lower is first.
    pub(super) number: u64,
    pub(super) instance: Instance,
    pub(super) sink: Box<dyn FrameSink>,
    /// When it was handed over. What it lost before is not the thread's doing.
    pub(super) since: MonotonicTime,
    pub(super) place: Place,
}

impl Entry {
    /// The entry with the lowest has the next frame.
    fn turn(&self) -> (MonotonicTime, u64) {
        (self.instance.next_due(), self.number)
    }
}

/// The work of one scan thread.
pub(super) struct Worker {
    latest: LatestValues,
    clock: Clock,
    trust: ClockTrust,
    meter: ThreadMeter,
    overruns: Overruns,
    /// By their turn, and the next one is the last. Nothing is allocated when a frame has run.
    #[expect(
        clippy::vec_box,
        reason = "each frame moves the entries behind its own, and one is over a kilobyte"
    )]
    entries: Vec<Box<Entry>>,
    /// When the last wait ended. The thread is at work since.
    woke: MonotonicTime,
    /// Whether the thread is to stop. It is set before `hear` says so, which waits for those who still ask.
    stops: Arc<AtomicBool>,
    heartbeat: Heartbeat,
}

impl Worker {
    /// The work of the thread with this name, without an instance yet. It counts in `meter`, and runs no
    /// frame any more when `stops` is set. It marks `heartbeat`, which no other thread does.
    pub(super) fn new(
        thread: String,
        latest: LatestValues,
        clock: Clock,
        trust: ClockTrust,
        meter: ThreadMeter,
        stops: Arc<AtomicBool>,
        heartbeat: Heartbeat,
    ) -> Self {
        Self {
            woke: clock.now().monotonic(),
            overruns: Overruns::on(thread, meter.clone()),
            latest,
            clock,
            trust,
            meter,
            entries: Vec::new(),
            stops,
            heartbeat,
        }
    }

    /// Works until `hear` says to stop, and gives itself back with the instances that it has then. `hear` waits for a
    /// request, for no longer than it is told, and does not wait at all when that is zero.
    pub(super) fn work(mut self, mut hear: impl FnMut(Duration) -> Heard) -> Self {
        while self.listens(&mut hear) {
            self.heartbeat.mark();
            if self.stops.load(Ordering::Acquire) {
                self.answer_the_rest(&mut hear);
                break;
            }
            self.run_next();
        }
        self.overruns.stop();
        self
    }

    /// Has `look` look at the clock, and captures the state of each instance after that. No frame may come after it.
    ///
    /// It captures nothing when `look` panics or could not look: time can have been lost before the last frame then, and
    /// nobody has told the instances.
    pub(super) fn capture(&self, look: impl FnOnce() -> bool, captures: &Captures) {
        if contain(look) != Ok(true) {
            let rules = self.entries.len();
            warn!(
                rules,
                "nobody could look at the clock after the last frames of a scan thread, so its fault rules start fresh the next time"
            );
            return;
        }
        for entry in &self.entries {
            let instance = &entry.instance;
            if let Some(it) = instance.captured(captures.start(), || self.clock.now()) {
                captures.put(it);
            }
        }
    }

    /// Does what is asked until nobody can ask any more. Those who waited for room get their answer too.
    fn answer_the_rest(&mut self, hear: &mut impl FnMut(Duration) -> Heard) {
        loop {
            match hear(LONGEST_WAIT) {
                Heard::Nothing => {}
                Heard::Request(request) => self.answer(request),
                Heard::Stop => return,
            }
        }
    }

    /// Waits until a frame is due or somebody asks for something, and does what is asked. False when the
    /// thread is to stop.
    fn listens(&mut self, hear: &mut impl FnMut(Duration) -> Heard) -> bool {
        let mut wait = self.until_next();
        if !wait.is_zero() {
            self.overruns.end();
        }
        // There is an end to it, so that nobody holds up the frames by asking.
        for _ in 0..=REQUESTS {
            let heard = hear(wait);
            if !wait.is_zero() {
                self.woke = self.now();
                wait = Duration::ZERO;
            }
            match heard {
                Heard::Nothing => break,
                Heard::Request(request) => self.answer(request),
                Heard::Stop => return false,
            }
        }
        true
    }

    /// How long there is nothing to do, for all that the thread knows. Zero when a frame is due.
    fn until_next(&self) -> Duration {
        let next = self.entries.last().map(|it| it.instance.next_due());
        next.map_or(LONGEST_WAIT, |due| {
            let until_due = due.checked_duration_since(self.now());
            until_due.unwrap_or_default().min(LONGEST_WAIT)
        })
    }

    fn answer(&mut self, request: Request) {
        match request {
            Request::Run(entry) => self.put(entry),
            Request::GiveBack { number, to } => {
                let at = self.entries.iter().position(|it| it.number == number);
                if let Some(at) = at {
                    let Entry {
                        instance,
                        sink,
                        place,
                        ..
                    } = *self.entries.remove(at);
                    // Whoever has the instance finds its place free and its queue closed.
                    drop(place);
                    drop(sink);
                    // When nobody wants it any more it ends here.
                    let _ = to.try_send(instance);
                }
            }
        }
    }

    fn put(&mut self, entry: Box<Entry>) {
        let turn = entry.turn();
        let at = self.entries.partition_point(|it| it.turn() > turn);
        self.entries.insert(at, entry);
    }

    /// Runs the next frame, if it is due.
    fn run_next(&mut self) {
        let now = self.now();
        let next = self.entries.pop_if(|it| it.instance.next_due() <= now);
        let Some(mut entry) = next else {
            return;
        };
        let was_due = entry.instance.next_due();
        let reading = || self.trust.read(&self.clock);
        if let Some(frame) = entry.instance.step(reading, &self.latest) {
            self.meter
                .count_start(frame.late_by(), entry.instance.period());
            // Before this time nothing was the thread's doing: it slept, or it did not have the instance yet.
            let at_work_since = self.woke.max(entry.since);
            let lost = lost_since(at_work_since, &frame, entry.instance.period());
            let read_at = frame.read_at.monotonic();
            let delay = read_at.checked_duration_since(was_due.max(at_work_since));
            self.overruns
                .frame(read_at, delay.unwrap_or_default(), lost);
            entry.sink.deliver(frame);
        }
        self.put(entry);
    }

    fn now(&self) -> MonotonicTime {
        self.clock.now().monotonic()
    }
}

/// How many of the instants that `frame` skipped were lost after `since`. An instant is lost when the one after
/// it comes, and one that comes at `since` itself came before the thread was at work.
fn lost_since(since: MonotonicTime, frame: &Frame, period: Period) -> u64 {
    let Some(until_due) = frame.due.checked_duration_since(since) else {
        return 0;
    };
    // Those that came after `since`, up to the frame's own. There is one for each period that has begun.
    let period = Duration::from_secs(period.seconds());
    let came = until_due.as_nanos().div_ceil(period.as_nanos());
    frame.skipped.min(u64::try_from(came).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests;
