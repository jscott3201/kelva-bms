//! A panic in an instance, seen from its thread.

use super::*;
use crate::instance::InstanceState;
use crate::loader::OrderBook;
use crate::tests::faults::Place;

/// Three instances of one period on a thread, and what the second one does at 10 s and at 30 s. Its engines are made
/// when the thread waits.
fn run(second: Option<Place>) -> Vec<(&'static str, Frame)> {
    let mut thread = Simulated::new();
    let book = OrderBook::default();
    thread.add("a", 5, |_| 0);
    let rule = thread.table.bound();
    let faults = Arc::clone(&rule.program.faults);
    let instance = Instance::start_due_in(&book, rule, thread.table.now());
    let sink = Sink {
        name: "b",
        clock: thread.table.clock.clone(),
        seen: Arc::clone(&thread.seen),
        takes: |_| 0,
        frames: 0,
    };
    let request = thread.entry(instance, sink);
    thread.worker.answer(request);
    thread.add("c", 5, |_| 0);
    book.work_off();
    let Simulated {
        table,
        worker,
        seen,
        ..
    } = thread;
    worker.work(|wait| {
        table.clock.advance(wait);
        table.take(20.0, None);
        book.work_off();
        let now = table.now().monotonic().since_origin().as_secs();
        match second {
            Some(place) if !wait.is_zero() && [10, 30].contains(&now) => faults.panic_at(&[place]),
            _ => {}
        }
        if now < 51 {
            Heard::Nothing
        } else {
            Heard::Stop
        }
    });
    let mut seen = seen.lock().unwrap();
    seen.drain(..).collect()
}

/// The frames of this instance.
fn of(frames: &[(&str, Frame)], name: &str) -> Vec<Frame> {
    let own = frames.iter().filter(|(it, _)| *it == name);
    own.map(|(_, frame)| frame.clone()).collect()
}

#[test]
fn a_rule_that_panics_twice_keeps_its_instants_and_its_neighbours_lose_no_frame() {
    use InstanceState::{Loading, Parked, Running};
    let without = run(None);
    for name in ["a", "b", "c"] {
        let own = of(&without, name).into_iter();
        let due = own.map(|frame| frame.due.since_origin().as_secs());
        assert!(due.eq((0..=50).step_by(5)), "{name}");
    }
    for place in [Place::Gate, Place::Frame] {
        let with = run(Some(place));
        // The order on the thread is the same as well.
        let order = |(name, frame): &(&'static str, Frame)| (*name, frame.due);
        assert!(with.iter().map(order).eq(without.iter().map(order)));
        for neighbour in ["a", "c"] {
            assert_eq!(of(&with, neighbour), of(&without, neighbour), "{place:?}");
        }
        let own = of(&with, "b").into_iter();
        let states: Vec<_> = own.map(|it| InstanceState::after(&it.answer)).collect();
        let expected = [&[Running; 2][..], &[Loading], &[Running; 3], &[Parked; 5]];
        assert_eq!(states, expected.concat(), "{place:?}");
    }
}
