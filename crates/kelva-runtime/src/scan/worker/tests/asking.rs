//! The turns of the instances on a thread, and what somebody asks of it while it works.

use std::num::NonZeroUsize;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};

use super::*;
use crate::sink::frame_queue;
use crate::tests::log_lines::Log;

#[test]
fn the_frame_that_is_due_first_runs_first_and_then_the_instance_that_was_added_first() {
    let mut thread = Simulated::new();
    thread.add("a", 10, |_| 0);
    // At 5 s it takes until 21 s. By then "a" has waited since 10 s, as "c" has, and "b" itself since 10 s.
    thread.add("b", 5, |frame| if frame == 1 { 16 } else { 0 });
    thread.add("c", 10, |_| 0);
    thread.add("d", 15, |_| 0);
    let frames = thread.run(26, &[]);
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
    let instance = Instance::start_due(thread.table.bound(), thread.table.now());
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

/// Asks for the instance with this number, and has the place where it arrives.
fn give_back(number: u64) -> (Heard, Receiver<Instance>) {
    let (to, returned) = sync_channel(1);
    (Heard::Request(Request::GiveBack { number, to }), returned)
}

/// Asks for an instance that is not there.
fn nothing() -> Heard {
    give_back(99).0
}

#[test]
fn the_others_keep_their_turns_when_one_is_taken_back() {
    let mut thread = Simulated::new();
    thread.add("last", 60, |_| 0);
    thread.add("ten", 10, |_| 0);
    thread.add("five", 5, |_| 0);
    let Simulated {
        table,
        worker,
        seen,
        ..
    } = thread;
    let (ask, returned) = give_back(0);
    let mut ask = Some(ask);
    worker.work(|wait| {
        table.clock.advance(wait);
        match table.now().monotonic().since_origin().as_secs() {
            2 if ask.is_some() => ask.take().unwrap(),
            16.. => Heard::Stop,
            _ => Heard::Nothing,
        }
    });
    assert_eq!(returned.try_recv().unwrap().period().seconds(), 60);
    let seen = seen.lock().unwrap();
    let ran: Vec<_> = seen
        .iter()
        .map(|(name, frame)| (*name, frame.due.since_origin().as_secs()))
        .collect();
    let at_0 = [("last", 0), ("ten", 0), ("five", 0)];
    let after = [("five", 5), ("ten", 10), ("five", 10), ("five", 15)];
    assert_eq!(ran, [&at_0[..], &after].concat());
    assert!(seen.iter().all(|(_, frame)| frame.late_by().is_zero()));
}

/// Looks around when it is dropped: whether the instance that it came with is back already, and which thread
/// a new equipment goes to.
struct LooksAround {
    returned: Receiver<Instance>,
    placement: Arc<Mutex<Placement>>,
    saw: Arc<Mutex<Option<(bool, usize)>>>,
}

impl FrameSink for LooksAround {
    fn deliver(&mut self, _: Frame) {}
}

impl Drop for LooksAround {
    fn drop(&mut self) {
        let instance = self.returned.try_recv();
        let other = EquipmentId::mint(UNIX_EPOCH, [2; 10]).unwrap();
        let mut placement = self.placement.lock().unwrap();
        let (thread, _) = placement.place(other, Period::of_seconds(5));
        *self.saw.lock().unwrap() = Some((instance.is_ok(), thread));
    }
}

#[test]
fn the_place_of_an_instance_is_free_and_its_sink_gone_before_it_is_back() {
    let mut thread = Simulated::new();
    let instance = Instance::start_due(thread.table.bound(), thread.table.now());
    let (ask, returned) = give_back(0);
    let sink = LooksAround {
        returned,
        placement: Arc::new(Mutex::new(Placement::on(2))),
        saw: Arc::default(),
    };
    let saw = Arc::clone(&sink.saw);
    let equipment = EquipmentId::mint(UNIX_EPOCH, [1; 10]).unwrap();
    let mut placement = sink.placement.lock().unwrap();
    let (at, place) = placement.place(equipment, instance.period());
    drop(placement);
    assert_eq!(at, 0);
    thread.worker.answer(Request::Run(Box::new(Entry {
        number: 0,
        instance,
        sink: Box::new(sink),
        since: thread.table.now().monotonic(),
        place,
    })));
    let Heard::Request(ask) = ask else {
        panic!("nobody asks for the instance");
    };
    thread.worker.answer(ask);
    // The first thread has nothing to do any more, so a new equipment goes there.
    assert_eq!(*saw.lock().unwrap(), Some((false, 0)));
}

/// What ends the wait makes no difference. The instants were lost asleep.
#[test]
fn what_is_lost_in_a_suspend_is_no_overrun_when_a_request_ends_the_wait() {
    let log = Log::new();
    let mut thread = Simulated::new();
    thread.add("one", 5, |_| 0);
    let meter = thread.meter.clone();
    let Simulated {
        table,
        worker,
        seen,
        ..
    } = thread;
    worker.work(|wait| {
        let now = table.now().monotonic().since_origin().as_secs();
        if now == 7 {
            table.clock.advance(seconds(3600));
            return nothing();
        }
        table.clock.advance(wait);
        if now < 3650 {
            Heard::Nothing
        } else {
            Heard::Stop
        }
    });
    let seen = seen.lock().unwrap();
    let skipped: u64 = seen.iter().map(|(_, frame)| frame.skipped).sum();
    assert_eq!((skipped, meter.overruns(), log.lines().len()), (719, 0, 0));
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

/// A thread that is behind has a frame due at each moment, and still does what it is asked.
#[test]
fn as_many_requests_as_there_is_room_for_are_done_before_the_next_frame() {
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
