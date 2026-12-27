//! Random histories of an instance. A capture is there exactly when the next frame on time would go on from the last one.

use std::cell::Cell;

use proptest::collection::vec;
use proptest::test_runner::TestRunner;

use super::super::wrong_shape::{MISFITS, stand_in};
use super::*;
use crate::gap::{Gap, LostTime};

/// What an instance can hear of.
#[derive(Clone, Copy, Debug)]
enum Loss {
    AnHour,
    OfItsPoint,
    OfAnotherPoint,
}

/// What happens to an instance.
#[derive(Clone, Copy, Debug)]
enum Event {
    /// The next frame, on this value of `x` or, for once, on the reading that is there already. The thread comes to it so
    /// many milliseconds late, and is held up in it for so many.
    Frame(Option<f64>, u64, u64),
    /// The next frame, with one of the answers of the wrong shape.
    WrongShape(usize),
    /// So many periods in which the thread runs nothing.
    NoFrame(u32),
    /// A loss is told now, or in the next frame that comes to this place.
    Loses(Option<Place>, Loss),
    /// The next frame that comes to this place panics.
    Panics(Place),
    /// The instance finds a step by itself.
    GoesBack(Place, WentBack),
    /// The next engine is refused.
    HasNoEngine,
    /// The loader makes what was ordered of it.
    Loads,
    Trusts(bool),
}

/// Mostly none, and often just at the end of what is on time.
fn millis() -> impl Strategy<Value = u64> {
    prop_oneof![20 => Just(0), 1 => 0..1250_u64, 1 => Just(1250), 1 => Just(1251), 1 => 1251..12_000_u64]
}

fn event() -> impl Strategy<Value = Event> {
    let x = prop_oneof![
        16 => Just(Some(HIGH)),
        2 => Just(Some(50.0)),
        1 => Just(Some(f64::NAN)),
        // The engine divides by it.
        1 => Just(Some(0.0)),
        1 => Just(None),
    ];
    let loss = || {
        prop_oneof![
            Just(Loss::AnHour),
            Just(Loss::OfItsPoint),
            Just(Loss::OfAnotherPoint)
        ]
    };
    let in_a_frame = [Place::Copy, Place::Gate, Place::Judge, Place::Frame];
    let in_a_frame = proptest::sample::select(in_a_frame.map(Some).to_vec());
    let anywhere = vec![
        Place::Copy,
        Place::Gate,
        Place::Time,
        Place::Tracker,
        Place::Judge,
        Place::JudgeTheFirst,
        Place::Frame,
        Place::Make,
        Place::Compare,
        Place::Drop,
    ];
    let judges = prop_oneof![Just(Place::Judge), Just(Place::JudgeTheFirst)];
    let how = prop_oneof![Just(WentBack::Reading), Just(WentBack::Frame)];
    prop_oneof![
        30 => (x, millis(), millis()).prop_map(|(x, late, held_up)| Event::Frame(x, late, held_up)),
        1 => (0..MISFITS.len()).prop_map(Event::WrongShape),
        2 => (1..4_u32).prop_map(Event::NoFrame),
        2 => loss().prop_map(|loss| Event::Loses(None, loss)),
        2 => (in_a_frame, loss()).prop_map(|(place, loss)| Event::Loses(place, loss)),
        2 => proptest::sample::select(anywhere).prop_map(Event::Panics),
        1 => (judges, how).prop_map(|(place, how)| Event::GoesBack(place, how)),
        1 => Just(Event::HasNoEngine),
        2 => Just(Event::Loads),
        1 => any::<bool>().prop_map(Event::Trusts),
    ]
}

/// An instance, and what its last frame that ran says of itself.
struct Watched {
    table: Table,
    book: OrderBook,
    instance: Instance,
    /// The first reading of that frame, its number and its engine time.
    last: Option<(trust::Reading, u64, Duration)>,
    /// When `x` was read last.
    read_at: Option<MonotonicTime>,
}

impl Watched {
    /// How long it is until the next frame is due. `None` when it was due before now, and nothing ran it.
    fn until_due(&self) -> Option<Duration> {
        let due = self.instance.next_due();
        due.checked_duration_since(self.table.now().monotonic())
    }

    fn frame(&mut self, x: Option<f64>, late: u64, held_up_for: u64) -> Frame {
        let until = self.until_due().unwrap_or_default();
        self.table
            .clock
            .advance(until + Duration::from_millis(late));
        let first = self.table.reads();
        let now = first.moment.monotonic();
        // An input that is silent for longer than its age limit starts the next run fresh, and no capture can know when the
        // next reading comes. So no reading here is used for longer than one more period.
        let is_old = |at| now.checked_duration_since(at) > Some(PERIOD);
        let x = x.or_else(|| self.read_at.is_some_and(is_old).then_some(HIGH));
        self.read_at = x.map_or(self.read_at, |_| Some(now));
        let held_up_for = Duration::from_millis(held_up_for);
        let frame = match x {
            Some(x) => held_up(&mut self.instance, &self.table, x, held_up_for),
            None => {
                let reads = || self.table.reads();
                self.instance.step(reads, &self.table.latest)
            }
        };
        let frame = frame.unwrap();
        if !frame.outputs.is_empty() {
            self.last = Some((first, frame.number, frame.engine_time));
        }
        frame
    }

    fn happens(&mut self, event: Event) {
        let faults = &self.instance.rule.program.faults;
        match event {
            Event::Frame(x, late, held_up_for) => drop(self.frame(x, late, held_up_for)),
            Event::WrongShape(which) if self.instance.program.engine.is_some() => {
                self.instance.answer_with(stand_in(MISFITS[which].0), HIGH);
                self.frame(Some(HIGH), 0, 0);
            }
            Event::WrongShape(_) => {}
            Event::NoFrame(periods) => self.table.clock.advance(PERIOD * periods),
            Event::Loses(None, loss) => self.tells(loss)(),
            Event::Loses(Some(place), loss) => faults.act_at(place, self.tells(loss)),
            Event::Panics(place) => faults.panic_at(&[place]),
            Event::GoesBack(place, how) => faults.go_back_at(place, how),
            Event::HasNoEngine => faults.refuse_engines(1),
            Event::Loads => self.book.work_off(),
            Event::Trusts(true) => self
                .table
                .trust
                .set(SimulatedTrust::trusted().trust().now()),
            Event::Trusts(false) => self
                .table
                .trust
                .set(SimulatedTrust::untrusted().trust().now()),
        }
    }

    /// Tells of this loss.
    fn tells(&self, loss: Loss) -> impl FnOnce() + Send + 'static {
        let (losses, clock) = (self.table.losses.clone(), self.table.clock.clone());
        move || match loss {
            Loss::AnHour => {
                let before = clock.clock().now();
                clock.set_civil(before.civil() + SECOND * 3600);
                losses.clock_stepped(before, clock.clock().now());
            }
            Loss::OfItsPoint => losses.lapsed([point()]),
            Loss::OfAnotherPoint => losses.lapsed([other_point()]),
        }
    }
}

/// It covers what has no case of its own: a panic in the last frame, a loss that is told in the middle of it, a step that
/// the instance finds itself, and an answer of the wrong shape.
#[test]
fn a_capture_is_there_exactly_when_the_next_frame_on_time_goes_on() {
    let config = ProptestConfig {
        cases: 400,
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    // How many histories end with a capture, and how many without one.
    let seen = [const { Cell::new(0_u32) }; 2];
    let histories = (prop::bool::weighted(0.8), vec(event(), 0..14));
    let result = TestRunner::new(config).run(&histories, |(is_loaded, events)| {
        let (table, book) = (Table::new(), OrderBook::default());
        let instance = start_in(&book, &table);
        let mut it = Watched {
            table,
            book,
            instance,
            last: None,
            read_at: None,
        };
        if is_loaded {
            it.happens(Event::Loads);
        }
        for event in events {
            it.happens(event);
        }

        let captured = captured(&it.instance, &it.table);
        if let Ok(captured) = &captured {
            let (first, number, engine_time) = it.last.unwrap();
            let last = captured.last_frame();
            prop_assert_eq!(&last.mark, &Mark::of(&node(1).boot, first));
            // The point goes stale after 15 s, and the rule runs every 5.
            let age = first
                .moment
                .monotonic()
                .checked_duration_since(it.read_at.unwrap());
            prop_assert_eq!(last.silence_left, Some(SECOND * 15 - age.unwrap()));
            prop_assert_eq!(captured.frame_number(), number);
            prop_assert_eq!(captured.engine_time(), engine_time);
        }
        let run = it.instance.program.run;
        if it.until_due().is_some() {
            it.instance.rule.program.faults.forget();
            let next = it.frame(Some(HIGH), 0, 0);
            let goes_on = next.continuous && next.number > 0 && next.run == run;
            let why = captured.as_ref().err();
            prop_assert_eq!(captured.is_ok(), goes_on, "{:?}, {:?}", why, next);
            let which = &seen[usize::from(!goes_on)];
            which.set(which.get() + 1);
        } else if let Ok(captured) = &captured {
            // A frame was due and did not run. The capture does not know that, and the gap says it.
            let now = it.table.reads();
            let next = run.offset.first_instant(now.moment.monotonic());
            let mark = &captured.last_frame().mark;
            let gap = mark.gap_until(next, &node(1).boot, now, LostTime::NOTHING);
            let is_too_long = matches!(gap, Gap::Known(gap) if gap > PERIOD * 5 / 4);
            prop_assert!(is_too_long, "{:?}", gap);
        }
        Ok(())
    });
    if let Err(failure) = result {
        panic!("{failure}");
    }
    // About 150 and 230.
    let seen = seen.map(Cell::into_inner);
    assert!(seen.iter().all(|count| *count > 50), "{seen:?}");
}
