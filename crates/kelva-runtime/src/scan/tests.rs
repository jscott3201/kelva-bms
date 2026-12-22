//! The loop of the scan thread on simulated time, and the thread itself on real time.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::num::NonZeroUsize;
use std::sync::mpsc::{RecvTimeoutError, TryRecvError};
use std::time::Instant;

use super::*;
use crate::frame::{Answer, Frame, NotEvaluated, RunStart};
use crate::sink::frame_queue;
use crate::tests::made_up_rule::Table;

/// Long enough for a thread that does its work, however busy the machine is.
const PATIENCE: Duration = Duration::from_secs(30);

struct Seen<'a>(&'a mut Vec<Frame>);

impl FrameSink for Seen<'_> {
    fn deliver(&mut self, frame: Frame) {
        self.0.push(frame);
    }
}

/// The frames of a loop in which wait number `n` takes `wait(n, asked)`, over `waits` waits.
fn frames(waits: u32, wait: impl Fn(u32, Duration) -> Duration) -> Vec<Frame> {
    let table = Table::new();
    table.take(20.0, None);
    let instance = Instance::start(table.bound(), table.now());
    let mut frames = Vec::new();
    let mut waited = 0;
    scan(
        instance,
        &table.latest,
        &table.clock.clock(),
        Seen(&mut frames),
        |asked| {
            waited += 1;
            assert!(asked <= LONGEST_WAIT);
            table.clock.advance(wait(waited, asked));
            table.take(20.0, None);
            waited < waits
        },
    );
    frames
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
fn an_instance_that_has_stopped_does_not_end_the_scan() {
    // The clock jumps ahead by more than the cadence has instants for.
    let century = Duration::from_secs(101 * 366 * 24 * 3600);
    let frames = frames(
        5 * 6,
        |number, asked| if number == 7 { century } else { asked },
    );
    let is_refused = |frame: &Frame| {
        matches!(
            frame.answer,
            Answer::NotEvaluated(NotEvaluated::EngineRefused(_))
        )
    };
    let refused: Vec<bool> = frames.iter().map(is_refused).collect();
    let (ran, stopped) = refused.split_at(2);
    assert_eq!(ran, [false; 2]);
    assert_eq!(stopped, [true; 5]);
}

#[test]
fn an_answer_of_the_wrong_shape_does_not_end_the_scan() {
    // The engine answers its first frame with no output at all. Read in order and taken by index, as
    // before, that answer would have ended the thread, and with it the node.
    let table = Table::new();
    table.take(20.0, None);
    let mut instance = Instance::start(table.bound(), table.now());
    let high = ("high", "Reals.GreaterThreshold", &[("t", 0.1)][..]);
    let nothing = crate::tests::made_up_rule::program(&[high], &[("x", "high.u")]);
    instance.answer_with(crate::tests::made_up_rule::engine_of(&nothing), 20.0);
    let mut frames = Vec::new();
    let mut waited = 0;
    scan(
        instance,
        &table.latest,
        &table.clock.clock(),
        Seen(&mut frames),
        |asked| {
            waited += 1;
            table.clock.advance(asked);
            table.take(20.0, None);
            waited < 5 * 4
        },
    );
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

/// Starts a thread on the system clock, on a point that was never read.
fn thread(sink: impl FrameSink + 'static) -> ScanThread {
    let table = Table::new();
    let clock = Clock::system();
    let instance = Instance::start(table.bound(), clock.now());
    ScanThread::start(instance, table.latest, clock, sink, Heartbeat::default()).unwrap()
}

#[test]
fn a_thread_gives_its_first_frame_at_once_and_stops_without_waiting_for_the_next() {
    let (queue, frames) = frame_queue(NonZeroUsize::new(4).unwrap());
    let thread = thread(queue);
    let first = frames.recv_timeout(PATIENCE).unwrap();
    assert_eq!(first.number, 0);
    assert!(!thread.has_ended());
    assert_eq!(thread.stop(), Ok(()));
    assert_eq!(
        frames.recv_timeout(PATIENCE),
        Err(RecvTimeoutError::Disconnected)
    );
}

/// The clock stands, so the next frame never comes due, as if the rule had a period of an hour.
#[test]
fn a_thread_without_a_frame_to_run_shows_each_second_that_it_goes_on() {
    let table = Table::new();
    let clock = table.clock.clock();
    let instance = Instance::start(table.bound(), clock.now());
    let (queue, frames) = frame_queue(NonZeroUsize::new(4).unwrap());
    let heartbeat = Heartbeat::default();
    let mut pulse = heartbeat.pulse();
    let thread = ScanThread::start(instance, table.latest, clock, queue, heartbeat).unwrap();
    let _first = frames.recv_timeout(PATIENCE).unwrap();
    let mut marks = 0;
    let began = Instant::now();
    // The first of them may belong to the frame.
    while marks < 3 {
        assert!(began.elapsed() < PATIENCE);
        std::thread::sleep(Duration::from_millis(5));
        marks += u8::from(pulse.look(LONGEST_WAIT).is_zero());
    }
    assert_eq!(frames.try_recv(), Err(TryRecvError::Empty));
    thread.stop().unwrap();
}

#[test]
fn whoever_keeps_the_thread_sees_that_its_records_reach_nobody() {
    let (queue, frames) = frame_queue(NonZeroUsize::new(4).unwrap());
    let status = queue.status();
    let thread = thread(queue);
    frames.recv_timeout(PATIENCE).unwrap();
    assert!(!status.receiver_is_gone());
    drop(frames);
    assert!(status.receiver_is_gone());
    // The rule runs on all the same.
    assert!(!thread.has_ended());
    assert_eq!(thread.stop(), Ok(()));
    assert!(status.receiver_is_gone());
}

#[test]
fn a_thread_whose_handle_is_dropped_ends() {
    let (queue, frames) = frame_queue(NonZeroUsize::new(4).unwrap());
    drop(thread(queue));
    // The queue closes when the thread is gone, after the frame it may have run.
    while let Ok(frame) = frames.recv_timeout(PATIENCE) {
        assert_eq!(frame.run.number, 1);
    }
    assert_eq!(
        frames.recv_timeout(PATIENCE),
        Err(RecvTimeoutError::Disconnected)
    );
}

#[test]
fn a_thread_that_dies_closes_the_queue_and_says_so_when_it_is_stopped() {
    struct Dies(#[expect(dead_code, reason = "held to be dropped")] crate::sink::FrameQueue);
    impl FrameSink for Dies {
        fn deliver(&mut self, _: Frame) {
            panic!("this test lets the scan thread die");
        }
    }
    let (queue, frames) = frame_queue(NonZeroUsize::new(4).unwrap());
    let thread = thread(Dies(queue));
    assert_eq!(
        frames.recv_timeout(PATIENCE),
        Err(RecvTimeoutError::Disconnected)
    );
    assert_eq!(thread.stop(), Err(ScanThreadDied));
}
