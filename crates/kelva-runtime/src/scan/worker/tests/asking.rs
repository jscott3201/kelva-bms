//! The turns of the instances on a thread, and what somebody asks of it while it works.

use std::num::NonZeroUsize;
use std::sync::mpsc::{TryRecvError, sync_channel};

use super::*;
use crate::sink::frame_queue;

#[test]
fn the_frame_that_is_due_first_runs_first_and_then_the_instance_that_was_added_first() {
    let mut thread = Simulated::new();
    thread.add("a", 10, |_| 0);
    // At 5 s it takes until 21 s. By then "a" has waited since 10 s, as "c" has, and "b" itself since 10 s.
    thread.add("b", 5, |frame| if frame == 1 { 16 } else { 0 });
    thread.add("c", 10, |_| 0);
    thread.add("d", 15, |_| 0);
    let frames = thread.run(26, None);
    let ran: Vec<_> = frames
        .iter()
        .map(|(name, frame)| (*name, frame.due.since_origin().as_secs()))
        .collect();
    let at_0 = [("a", 0), ("b", 0), ("c", 0), ("d", 0)];
    let at_21 = [("a", 20), ("b", 20), ("c", 20), ("d", 15)];
    assert_eq!(ran, [&at_0[..], &[("b", 5)], &at_21, &[("b", 25)]].concat());
}

/// Whoever took it back may never fetch it, or late. The others run on, and its records are all there.
#[test]
fn an_instance_is_taken_back_between_two_frames_and_nobody_has_to_fetch_it() {
    let mut thread = Simulated::new();
    let (queue, delivered) = frame_queue(NonZeroUsize::new(16).unwrap());
    let instance = Instance::start(thread.table.bound(), thread.table.now());
    let request = thread.entry(instance, queue);
    thread.worker.answer(request);
    thread.add("stays", 5, |_| 0);
    let Simulated {
        table,
        worker,
        seen,
        ..
    } = thread;
    let (to, returned) = sync_channel(1);
    let mut to = Some(to);
    worker.work(|wait| {
        table.clock.advance(wait);
        match table.now().monotonic().since_origin().as_secs() {
            // This wait began at 11 s, and what is asked ends it.
            12 if to.is_some() => Heard::Request(Request::GiveBack {
                number: 0,
                to: to.take().unwrap(),
            }),
            31.. => Heard::Stop,
            _ => Heard::Nothing,
        }
    });
    assert_eq!(seen.lock().unwrap().len(), 7);
    let instance = returned.try_recv().unwrap();
    assert_eq!(instance.next_due().since_origin(), seconds(15));
    let frames: Vec<_> = std::iter::from_fn(|| delivered.try_recv().ok()).collect();
    assert_eq!(frames.len(), 3);
    assert_eq!(delivered.try_recv(), Err(TryRecvError::Disconnected));
}

/// Asks for an instance that is not there.
fn nothing() -> Heard {
    let (to, _) = sync_channel(1);
    Heard::Request(Request::GiveBack { number: 99, to })
}

#[test]
fn requests_without_an_end_hold_up_no_frame() {
    let mut thread = Simulated::new();
    thread.add("one", 5, |_| 0);
    let Simulated {
        table,
        worker,
        seen,
        ..
    } = thread;
    let mut asked = 0;
    worker.work(|wait| {
        asked += 1;
        assert!(asked < 10_000, "the thread does nothing but listen");
        table.clock.advance(wait);
        if table.now().monotonic().since_origin() < seconds(21) {
            nothing()
        } else {
            Heard::Stop
        }
    });
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 5);
    assert!(seen.iter().all(|(_, frame)| frame.late_by().is_zero()));
}

/// The node gives the threads three seconds to stop. A thread that is behind has a frame due at each moment.
#[test]
fn a_thread_that_is_told_to_stop_does_what_was_asked_before_and_runs_no_other_frame() {
    let mut thread = Simulated::new();
    thread.add("slow", 5, |_| 6);
    let Simulated { worker, seen, .. } = thread;
    let mut asked = 0;
    worker.work(|_| {
        // The first frame has run, and as many wait as there is room for.
        if seen.lock().unwrap().is_empty() {
            return Heard::Nothing;
        }
        asked += 1;
        if asked <= REQUESTS {
            nothing()
        } else {
            Heard::Stop
        }
    });
    assert_eq!((asked, seen.lock().unwrap().len()), (REQUESTS + 1, 1));
}
