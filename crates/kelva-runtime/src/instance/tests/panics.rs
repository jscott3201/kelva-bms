//! A panic in what works for one instance.
//!
//! A row of these tests names where it panics. The engine that is made on the scan thread is that of the frame after a
//! gap, and one is dropped there when its run ends.

use std::time::SystemTime;

use super::*;
use crate::boundary::contain;
use crate::rule::Footprint;

pub const LOADING: Answer = Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Loading));
const PARKED: Answer = Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Parked(
    Parked::Panicked,
)));

/// An instance, the table that it reads, and the book of its orders.
struct Panicking {
    table: Table,
    book: OrderBook,
    instance: Instance,
}

impl Panicking {
    fn new() -> Self {
        let table = Table::new();
        let book = OrderBook::default();
        let instance = start_in(&book, &table);
        Self {
            table,
            book,
            instance,
        }
    }

    /// One whose engine is there, after a settled frame.
    fn running() -> Self {
        let mut it = Self::new();
        it.book.work_off();
        let answers: [_; 4] = std::array::from_fn(|_| it.frame(HIGH).answer);
        assert_eq!(answers[3], Answer::Fault);
        it
    }

    /// The frame that is due on this value, and then the wait for the next.
    fn frame(&mut self, x: f64) -> Frame {
        let frame = frame(&mut self.instance, &self.table, x);
        self.table.clock.advance(PERIOD);
        frame
    }

    /// Lets the next frame panic at these places. A frame is missed first, so that it makes an engine and drops one.
    fn frame_that_panics_at(&mut self, places: &[Place]) -> Frame {
        self.table.clock.advance(PERIOD);
        self.instance.rule.program.faults.panic_at(places);
        let frame = self.frame(HIGH);
        assert_eq!(self.instance.rule.program.faults.panics_left(), 0);
        frame
    }

    /// The seconds on the boot clock.
    fn at(&self) -> u64 {
        self.table.now().monotonic().since_origin().as_secs()
    }
}

const PLACES: [Place; 7] = [
    Place::Make,
    Place::Compare,
    Place::Gate,
    Place::Time,
    Place::Tracker,
    Place::Frame,
    Place::Drop,
];

#[test]
fn a_first_panic_costs_one_frame_and_a_second_within_the_hour_parks_the_rule() {
    for first in PLACES {
        for second in PLACES {
            let row = format!("{first:?}, {second:?}");
            let log = Log::new();
            let mut it = Panicking::running();
            let due = it.instance.next_due();
            let panicked = it.frame_that_panics_at(&[first]);
            assert_eq!(panicked.answer, LOADING, "{row}");
            assert_eq!(it.instance.state(), InstanceState::Loading, "{row}");
            // A record like every other, with its inputs.
            assert_eq!(panicked.due, due.saturating_add(PERIOD), "{row}");
            assert_eq!(panicked.read_at.monotonic(), panicked.due, "{row}");
            assert_eq!((panicked.skipped, panicked.outputs.len()), (1, 0), "{row}");
            assert_eq!(panicked.inputs[0].value, Some(Value::Number(HIGH)), "{row}");
            assert!(!panicked.continuous, "{row}");
            // Its instant has passed.
            let next = panicked.due.saturating_add(PERIOD);
            assert_eq!(it.instance.next_due(), next, "{row}");

            // It waits for its engine, and then starts fresh.
            assert_eq!(it.frame(HIGH).answer, LOADING, "{row}");
            it.book.work_off();
            for number in 0..4_u32 {
                let fresh = it.frame(HIGH);
                assert_eq!(fresh.run.number, panicked.run.number + 1, "{row}");
                assert_eq!(fresh.run.cause, RunStart::Panicked, "{row}");
                assert_eq!(told(&fresh), f64::from(number) * 5.0, "{row}");
                let answer = match number {
                    0..3 => Answer::NotEvaluated(NotEvaluated::Restarted),
                    _ => Answer::Fault,
                };
                assert_eq!(fresh.answer, answer, "{row}, {number}");
            }

            let again = it.frame_that_panics_at(&[second]);
            assert_eq!(again.answer, PARKED, "{row}");
            assert_eq!(again.inputs.len(), 1, "{row}");
            assert_eq!(it.instance.state(), InstanceState::Parked, "{row}");
            // Where its frames lie is all that its records still ask.
            let works = PLACES.into_iter().filter(|place| *place != Place::Time);
            let works: Vec<_> = works.collect();
            it.instance.rule.program.faults.panic_at(&works);
            it.book.work_off();
            for _ in 0..3 {
                let later = it.frame(HIGH);
                assert_eq!((later.answer, later.inputs.len()), (PARKED, 0), "{row}");
            }
            let left = it.instance.rule.program.faults.panics_left();
            assert_eq!(left, works.len(), "{row}");
            let lines = log.lines();
            let [panicked, parked] = &lines[..] else {
                panic!("{row}: {lines:?}");
            };
            assert!(panicked.contains("has panicked, and starts fresh"), "{row}");
            assert!(
                parked.contains("is parked") && parked.contains("panicked twice"),
                "{row}: {parked}"
            );
        }
    }
}

#[test]
fn an_engine_that_is_replaced_after_a_gap_lost_with_a_panic_or_dropped_leaves_no_count_behind() {
    for place in PLACES {
        let mut it = Panicking::new();
        let takes = Footprint::of(&it.instance.rule.program, 0);
        assert_eq!(takes.held(), (1, 0));
        it.book.work_off();
        for run in 1..=3 {
            assert_eq!(it.frame(HIGH).run.number, run);
            assert_eq!(takes.held(), (1, 1));
            it.table.clock.advance(PERIOD);
        }
        it.frame_that_panics_at(&[place]);
        assert_eq!(takes.held(), (1, 0), "{place:?}");
        it.book.work_off();
        it.frame(HIGH);
        assert_eq!(takes.held(), (1, 1), "{place:?}");
        it.frame_that_panics_at(&[place]);
        assert_eq!(it.instance.state(), InstanceState::Parked);
        assert_eq!(takes.held(), (1, 0), "{place:?}");
        drop(it);
        assert_eq!(takes.held(), (0, 0), "{place:?}");
    }
}

/// Each row: the seconds at which it panics, each with whether that parks it. The clock on the wall is set by a day before
/// each panic, one way and the other.
#[test]
fn the_hour_counts_from_the_first_of_two_panics_on_the_boot_clock() {
    let rows: [&[(u64, bool)]; 5] = [
        &[(100, false), (105, true)],
        &[(100, false), (3695, true)],
        // Exactly an hour later it is a first one again.
        &[(100, false), (3700, false), (7295, true)],
        &[(100, false), (3700, false), (7300, false), (10_900, false)],
        &[(100, false), (90_000, false), (90_005, true)],
    ];
    for row in rows {
        let mut it = Panicking::running();
        for (number, (at, parks)) in (0..).zip(row) {
            let day = Duration::from_secs(86_400);
            let civil: SystemTime = it.table.now().civil();
            let set = if number % 2 == 0 {
                civil + day
            } else {
                civil - day * 2
            };
            it.table.clock.set_civil(set);
            it.table.clock.advance(Duration::from_secs(at - it.at()));
            it.instance.rule.program.faults.panic_at(&[Place::Frame]);
            let answer = it.frame(HIGH).answer;
            // An engine that is not there yet cannot panic in a frame.
            it.book.work_off();
            assert_eq!(answer == PARKED, *parks, "{row:?} at {at}");
            assert_eq!(answer == LOADING, !parks, "{row:?} at {at}");
        }
    }
}

/// If the engine were dropped while the first panic unwinds, this process would be gone. After a frame without its input it
/// is the engine of a run that has only just begun.
#[test]
fn an_engine_that_panics_again_when_it_is_dropped_after_a_panic_is_one_panic() {
    for (place, x) in [
        (Place::Gate, HIGH),
        (Place::Judge, HIGH),
        (Place::Frame, HIGH),
        (Place::JudgeTheFirst, f64::NAN),
        (Place::Frame, f64::NAN),
    ] {
        let mut it = Panicking::running();
        it.frame(x);
        let faults = Arc::clone(&it.instance.rule.program.faults);
        faults.panic_at(&[place, Place::Drop]);
        assert_eq!(it.frame(HIGH).answer, LOADING, "{place:?}");
        assert_eq!(faults.panics_left(), 0);
        let takes = Footprint::of(&it.instance.rule.program, 0);
        assert_eq!(takes.held(), (1, 0), "{place:?}");
        it.book.work_off();
        assert_eq!(it.frame(HIGH).run.cause, RunStart::Panicked, "{place:?}");
    }
}

/// The same for one that was only just made, on the loader and in the frame that needs it.
#[test]
fn an_engine_whose_outputs_cannot_be_compared_and_that_panics_when_it_is_dropped_is_one_panic() {
    let places = [Place::Compare, Place::Drop];
    let mut it = Panicking::new();
    let faults = Arc::clone(&it.instance.rule.program.faults);
    faults.panic_at(&places);
    it.book.work_off();
    assert_eq!(faults.panics_left(), 0);
    let takes = Footprint::of(&it.instance.rule.program, 0);
    assert_eq!(takes.held(), (1, 0));
    assert_eq!(it.frame(HIGH).answer, LOADING);
    it.book.work_off();
    assert_eq!(it.frame(HIGH).run.cause, RunStart::Panicked);

    // A frame without its inputs has dropped the engine before it, so the one that is dropped is the new one.
    let mut it = Panicking::running();
    it.frame(f64::NAN);
    let faults = Arc::clone(&it.instance.rule.program.faults);
    faults.panic_at(&places);
    assert_eq!(it.frame(HIGH).answer, LOADING);
    assert_eq!(faults.panics_left(), 0);
    it.book.work_off();
    assert_eq!(it.frame(HIGH).run.cause, RunStart::Panicked);
}

/// Each frame looks for its place once more for the record, whatever has become of it.
#[test]
fn a_frame_has_its_record_when_looking_for_its_place_panics_there_and_that_does_not_count() {
    let log = Log::new();
    let mut it = Panicking::running();
    let faults = Arc::clone(&it.instance.rule.program.faults);
    // The first look is for the engine. Without the second one nobody knows that the run has settled.
    faults.panic_at_the_second(Place::Time);
    let ran = it.frame(HIGH);
    let restarted = Answer::NotEvaluated(NotEvaluated::Restarted);
    assert_eq!((ran.answer, faults.panics_left()), (restarted, 0));
    assert_eq!((ran.number, ran.engine_time), (4, PERIOD * 4));
    assert_eq!((ran.inputs.len(), ran.outputs.len()), (1, 3));
    // The run goes on.
    let next = it.frame(HIGH);
    assert_eq!((next.answer, next.number), (Answer::Fault, 5));
    assert!(next.continuous);
    assert_eq!(log.lines(), [""; 0]);

    // After a panic of the gate nothing has looked for the place before. It is the first panic that counts.
    faults.panic_at(&[Place::Gate, Place::Time]);
    let panicked = it.frame(HIGH);
    assert_eq!((panicked.answer, faults.panics_left()), (LOADING, 0));
    assert_eq!((panicked.number, panicked.engine_time), (6, PERIOD * 6));
    assert_eq!(panicked.inputs.len(), 1);

    // Nor has anything in a parked instance.
    faults.panic_at(&[Place::Gate]);
    assert_eq!(it.frame(HIGH).answer, PARKED);
    faults.panic_at(&[Place::Time]);
    let parked = it.frame(HIGH);
    assert_eq!((parked.answer, faults.panics_left()), (PARKED, 0));
    assert_eq!((parked.number, parked.engine_time), (8, PERIOD * 8));
}

/// There is no tracker that anything could go on from then.
#[test]
fn a_tracker_that_cannot_be_made_new_after_a_panic_is_the_second_panic() {
    let log = Log::new();
    let mut it = Panicking::running();
    let faults = Arc::clone(&it.instance.rule.program.faults);
    faults.panic_at(&[Place::Frame, Place::Tracker]);
    let frame = it.frame(HIGH);
    assert_eq!((frame.answer, faults.panics_left()), (PARKED, 0));
    assert_eq!((frame.inputs.len(), log.lines().len()), (1, 2));
    assert_eq!(it.frame(HIGH).answer, PARKED);
}

#[test]
fn a_run_says_that_it_began_after_a_panic_however_long_its_inputs_were_away() {
    // Whether the engine is there before the inputs go away, and whether the clock lost time then.
    for (is_made_first, steps) in [(true, false), (false, false), (true, true), (false, true)] {
        let mut it = Panicking::running();
        it.frame_that_panics_at(&[Place::Frame]);
        if is_made_first {
            it.book.work_off();
        }
        for _ in 0..5 {
            it.frame(f64::NAN);
            // It had passed the gate before the panic, so it is not waited for as at the start.
            let state = if is_made_first {
                InstanceState::Holding
            } else {
                InstanceState::Loading
            };
            assert_eq!(it.instance.state(), state);
        }
        if steps {
            it.table.lose_an_hour();
            it.table.clock.advance(A_MOMENT);
        }
        it.book.work_off();
        let fresh = it.frame(HIGH);
        assert_eq!((fresh.number, fresh.run.cause), (0, RunStart::Panicked));
        // It was said once. The next hold has its own cause.
        it.frame(f64::NAN);
        assert_eq!(it.frame(HIGH).run.cause, RunStart::InputsBack);
    }
}

#[test]
fn a_rebuilt_instance_waits_for_no_input_that_has_passed_before() {
    let mut it = Panicking::running();
    it.frame_that_panics_at(&[Place::Gate]);
    it.book.work_off();
    let held = it.frame(f64::NAN).answer;
    assert!(
        matches!(held, Answer::NotEvaluated(NotEvaluated::InputHeld(_))),
        "{held:?}"
    );
    // One that has not passed yet is waited for all the same.
    let mut it = Panicking::new();
    it.book.work_off();
    it.instance.rule.program.faults.panic_at(&[Place::Gate]);
    it.frame(f64::NAN);
    it.book.work_off();
    it.frame(f64::NAN);
    assert_eq!(it.instance.state(), InstanceState::Warming);
}

#[test]
fn a_gate_that_panics_while_the_engine_is_made_keeps_the_order_and_a_second_time_drops_what_comes()
{
    // There is one order, and it does as well as another would.
    let mut it = Panicking::new();
    let faults = Arc::clone(&it.instance.rule.program.faults);
    faults.panic_at(&[Place::Gate]);
    assert_eq!(it.frame(HIGH).answer, LOADING);
    it.book.work_off();
    let fresh = it.frame(HIGH);
    assert_eq!((fresh.number, fresh.run.cause), (0, RunStart::Panicked));

    // The engine is on its way when the gate panics for the second time.
    let mut it = Panicking::new();
    let faults = Arc::clone(&it.instance.rule.program.faults);
    faults.panic_at(&[Place::Gate]);
    assert_eq!(it.frame(HIGH).answer, LOADING);
    it.book.work_off();
    faults.panic_at(&[Place::Gate, Place::Drop]);
    assert_eq!(it.frame(HIGH).answer, PARKED);
    assert_eq!(faults.panics_left(), 0);

    // It is not even made for an instance that is parked already.
    let mut it = Panicking::new();
    let faults = Arc::clone(&it.instance.rule.program.faults);
    faults.panic_at(&[Place::Gate, Place::Gate]);
    let answers = [it.frame(HIGH).answer, it.frame(HIGH).answer];
    assert_eq!(answers, [LOADING, PARKED]);
    faults.panic_at(&[Place::Make]);
    it.book.work_off();
    assert_eq!(faults.panics_left(), 1);
    assert_eq!(it.frame(HIGH).answer, PARKED);
}

/// Two instances of one book. The program of the first panics each time that an engine of it is made.
#[test]
fn a_program_that_panics_in_the_loader_parks_its_own_instance_and_the_others_are_built() {
    let log = Log::new();
    let mut bad = Panicking::new();
    let other = Table::new();
    let mut good = Instance::start_due_in(&bad.book, other.bound(), other.now());
    let faults = Arc::clone(&bad.instance.rule.program.faults);
    faults.panic_at(&[Place::Make, Place::Make]);
    bad.book.work_off();
    assert_eq!(frame(&mut good, &other, HIGH).outputs.len(), 3);
    // The first frame learns of it and orders again, and the next one learns of the second.
    assert_eq!(bad.frame(HIGH).answer, LOADING);
    assert_eq!(bad.instance.state(), InstanceState::Loading);
    bad.book.work_off();
    assert_eq!(bad.frame(HIGH).answer, PARKED);
    assert_eq!((faults.panics_left(), log.lines().len()), (0, 2));

    // One that panics once in the loader and once in the gate is parked as well.
    let mut bad = Panicking::new();
    let faults = Arc::clone(&bad.instance.rule.program.faults);
    faults.panic_at(&[Place::Make]);
    bad.book.work_off();
    assert_eq!(bad.frame(HIGH).answer, LOADING);
    faults.panic_at(&[Place::Gate]);
    assert_eq!(bad.frame(HIGH).answer, PARKED);
}

/// The clock is everybody's.
#[test]
fn a_panic_in_the_clock_is_no_panic_of_the_instance() {
    let mut it = Panicking::running();
    it.table.take(HIGH, None);
    let Panicking {
        table, instance, ..
    } = &mut it;
    let mut readings = 0;
    let mut step = || {
        instance.step(
            || {
                readings += 1;
                assert!(readings != 2, "a test wanted this panic, in the clock");
                table.reads()
            },
            &table.latest,
        )
    };
    assert!(contain(&mut step).is_err());
    assert_eq!(it.instance.state(), InstanceState::Running);
}

#[test]
fn an_instance_that_is_dropped_is_retired_and_no_panic_of_its_engine_comes_out() {
    // Its engine runs, is on its way, or is still to be made.
    for row in 0..3 {
        let mut it = Panicking::new();
        if row < 2 {
            it.book.work_off();
        }
        if row == 0 {
            it.frame(HIGH);
        }
        let faults = Arc::clone(&it.instance.rule.program.faults);
        let shown = it.instance.shown();
        faults.panic_at(&[Place::Drop]);
        drop(it.instance);
        assert_eq!(shown.get(), InstanceState::Retired, "{row}");
        assert_eq!(faults.panics_left(), usize::from(row == 2), "{row}");
        // An order of an instance that is gone is not done.
        faults.panic_at(&[Place::Make]);
        it.book.work_off();
        assert_eq!(faults.panics_left(), 1 + usize::from(row == 2), "{row}");
    }
}
