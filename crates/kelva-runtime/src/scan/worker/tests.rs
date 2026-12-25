//! The work of a scan thread on simulated time. Time passes while the thread waits, and in a frame that is
//! made to take some, and at no other moment.
//!
//! These are no rows of `kelva_base::cases`: time passes between two of those, and what counts here is the
//! time that passes in a frame.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod asking;
mod looking;
mod overrunning;
mod panicking;

use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use kelva_base::clock::SimulatedClock;
use kelva_base::id::EquipmentId;

use super::*;
use crate::frame::{Answer, NotEvaluated, NotRunning, RunStart};
use crate::scan::placement::Placement;
use crate::tests::made_up_rule::{Table, engine_of, program};

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

/// The frames of every instance in the order in which they ran, each with the name of its instance.
type Seen = Arc<Mutex<Vec<(&'static str, Frame)>>>;

/// Takes the frames of one instance. The frame ends when it has been taken, so a slow one is one that is
/// taken slowly.
struct Sink<Takes> {
    name: &'static str,
    clock: SimulatedClock,
    seen: Seen,
    /// How many seconds a frame takes, by its place among those of the instance.
    takes: Takes,
    frames: usize,
}

impl<Takes: Fn(usize) -> u64 + Send> FrameSink for Sink<Takes> {
    fn deliver(&mut self, frame: Frame) {
        self.seen.lock().unwrap().push((self.name, frame));
        self.clock.advance(seconds((self.takes)(self.frames)));
        self.frames += 1;
    }
}

/// A scan thread on simulated time, which begins at 0 s.
struct Simulated {
    table: Table,
    worker: Worker,
    meter: ThreadMeter,
    placement: Placement,
    next: u64,
    seen: Seen,
}

impl Simulated {
    fn new() -> Self {
        let table = Table::new();
        table.take(20.0, None);
        let meter = ThreadMeter::default();
        let (latest, clock) = (table.latest.clone(), table.clock.clock());
        Self {
            worker: Worker::new(
                "kelva-scan-0".to_owned(),
                latest,
                clock,
                table.trust.trust(),
                meter.clone(),
                Arc::default(),
                Heartbeat::default(),
            ),
            table,
            meter,
            placement: Placement::on(1),
            next: 0,
            seen: Seen::default(),
        }
    }

    /// What asks for this instance to run. Its frames go to `sink`.
    fn entry(&mut self, instance: Instance, sink: impl FrameSink + 'static) -> Request {
        let equipment = EquipmentId::mint(UNIX_EPOCH, [1; 10]).unwrap();
        let (_, place) = self.placement.place(equipment, instance.period());
        let number = self.next;
        self.next += 1;
        Request::Run(Box::new(Entry {
            number,
            instance,
            sink: Box::new(sink),
            since: self.table.now().monotonic(),
            place,
        }))
    }

    /// Adds an instance that starts now, with its frames due once in `period` seconds. Its frame at place `n`
    /// among those that run takes `takes(n)` seconds.
    fn add(
        &mut self,
        name: &'static str,
        period: u64,
        takes: impl Fn(usize) -> u64 + Send + 'static,
    ) {
        let sink = Sink {
            name,
            clock: self.table.clock.clone(),
            seen: Arc::clone(&self.seen),
            takes,
            frames: 0,
        };
        let instance = Instance::start_due(self.table.bound_at(period), self.table.now());
        let request = self.entry(instance, sink);
        self.worker.answer(request);
    }

    /// Lets the thread work until this second. The machine is suspended from the first second of each of
    /// `asleep` to the other, where the thread waits then. Gives the frames in their order.
    fn run(self, until: u64, asleep: &[(u64, u64)]) -> Vec<(&'static str, Frame)> {
        self.run_and_tell(until, asleep, |_, _| {})
    }

    /// The same, and tells of each wait at its beginning: when that is, and when the wait will end.
    fn run_and_tell(
        self,
        until: u64,
        asleep: &[(u64, u64)],
        mut waits: impl FnMut(Duration, Duration),
    ) -> Vec<(&'static str, Frame)> {
        let Self {
            table,
            worker,
            seen,
            ..
        } = self;
        worker.work(|wait| {
            let now = table.now().monotonic().since_origin();
            let ends = now + wait;
            let mut asleep = asleep
                .iter()
                .map(|&(from, to)| (seconds(from), seconds(to)));
            let sleep = asleep.find(|&(from, to)| now < to && ends > from);
            let wakes = sleep.map_or(ends, |(_, to)| to);
            if !wait.is_zero() {
                waits(now, wakes);
            }
            table.clock.advance(wakes - now);
            if wakes >= seconds(until) {
                Heard::Stop
            } else {
                Heard::Nothing
            }
        });
        let seen = seen.lock().unwrap();
        seen.clone()
    }
}

/// The frames of one instance in a loop in which wait number `n` takes `wait(n, asked)`, over `waits` waits.
fn frames(waits: u32, wait: impl Fn(u32, Duration) -> Duration) -> Vec<Frame> {
    let mut thread = Simulated::new();
    thread.add("one", 5, |_| 0);
    frames_of(thread, waits, wait)
}

fn frames_of(
    thread: Simulated,
    waits: u32,
    wait: impl Fn(u32, Duration) -> Duration,
) -> Vec<Frame> {
    let Simulated {
        table,
        worker,
        seen,
        ..
    } = thread;
    let mut waited = 0;
    worker.work(|asked| {
        if asked.is_zero() {
            return Heard::Nothing;
        }
        waited += 1;
        assert!(asked <= LONGEST_WAIT);
        table.clock.advance(wait(waited, asked));
        table.take(20.0, None);
        if waited < waits {
            Heard::Nothing
        } else {
            Heard::Stop
        }
    });
    let mut seen = seen.lock().unwrap();
    seen.drain(..).map(|(_, frame)| frame).collect()
}

#[test]
fn each_frame_runs_when_it_is_due_and_once() {
    let frames = frames(5 * 12, |_, asked| asked);
    let seconds: Vec<u64> = frames
        .iter()
        .map(|frame| frame.engine_time.as_secs())
        .collect();
    assert_eq!(seconds, [0, 5, 10, 15, 20, 25, 30, 35, 40, 45, 50, 55]);
    assert!(frames.iter().all(|frame| frame.late_by().is_zero()));
}

#[test]
fn a_wait_that_ends_early_or_late_moves_no_frame_off_the_grid() {
    // Some waits end 1 ms early, so the loop finds nothing due and waits again; others 20 ms late.
    let frames = frames(200, |number, asked| match number % 3 {
        0 => asked.saturating_sub(Duration::from_millis(1)),
        1 => asked + Duration::from_millis(20),
        _ => asked,
    });
    assert!(frames.len() > 20);
    for (number, frame) in (0..).zip(&frames) {
        assert_eq!(frame.engine_time, Duration::from_secs(5) * number);
        assert!(frame.late_by() <= Duration::from_millis(20));
        assert_eq!((frame.run.number, frame.skipped), (1, 0));
    }
}

#[test]
fn a_machine_that_slept_through_frames_makes_none_up_and_starts_fresh_on_the_next_tick() {
    // It falls asleep at 12 s and wakes an hour later, 2 s after a tick.
    let hour = Duration::from_secs(3600);
    let frames = frames(30, |number, asked| if number == 13 { hour } else { asked });
    let fresh: Vec<&Frame> = frames.iter().filter(|frame| frame.number == 0).collect();
    let [first, woken, next] = fresh[..] else {
        panic!("{fresh:?}");
    };
    assert_eq!(first.run.cause, RunStart::Load);
    assert_eq!(woken.run.cause, RunStart::FrameMissed);
    assert_eq!(
        (woken.skipped, woken.late_by()),
        (719, Duration::from_secs(2))
    );
    // It woke more than a quarter of the period after the tick, and then missed nothing.
    assert_eq!(next.run.cause, RunStart::FrameLate);
    assert_eq!((next.skipped, next.late_by()), (0, Duration::ZERO));
}

#[test]
fn an_instance_that_is_parked_does_not_end_the_scan() {
    // The clock jumps ahead by more than the cadence has instants for.
    let century = Duration::from_secs(101 * 366 * 24 * 3600);
    let frames = frames(
        5 * 6,
        |number, asked| if number == 7 { century } else { asked },
    );
    let is_parked = |frame: &Frame| {
        matches!(
            frame.answer,
            Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Parked(_)))
        )
    };
    let parked: Vec<bool> = frames.iter().map(is_parked).collect();
    assert_eq!(parked, [false, false, true, true, true, true, true]);
}

#[test]
fn an_answer_of_the_wrong_shape_does_not_end_the_scan() {
    // The engine answers its first frame with no output at all. Read in order and taken by index, as
    // before, that answer would have ended the thread, and with it the node.
    let mut thread = Simulated::new();
    thread.add("one", 5, |_| 0);
    let high = ("high", "Reals.GreaterThreshold", &[("t", 0.1)][..]);
    let nothing = program(&[high], &[("x", "high.u")]);
    let instance = &mut thread.worker.entries[0].instance;
    instance.answer_with(engine_of(&nothing), 20.0);
    let frames = frames_of(thread, 5 * 4, |_, asked| asked);
    let text =
        "its answer does not fit the program: 0 values came for its 3 outputs, and none for yFault";
    let refused = Answer::NotEvaluated(NotEvaluated::EngineRefused(text.to_owned()));
    assert_eq!(frames[0].answer, refused);
    assert_eq!(frames.len(), 4);
    for frame in &frames[1..] {
        assert_eq!(frame.run.number, 2);
        assert_eq!(frame.outputs.len(), 3);
    }
}
