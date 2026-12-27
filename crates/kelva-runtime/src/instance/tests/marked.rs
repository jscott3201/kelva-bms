//! A program that hung the loader, while instances of it run. None of them makes an engine of it any more.

use kelva_base::supervision::Heartbeat;

use super::parked::{parked, stays_parked};
use super::*;
use crate::loader::Loader;

/// What each of them says from the frame on in which it needs another engine.
const WHY: Parked = Parked::EngineBuildStalled;

/// An instance on a table of its own, whose engine is there. The mark comes when the test says so.
struct Running {
    table: Table,
    book: OrderBook,
    instance: Instance,
}

impl Running {
    /// One that has run a frame, or that waits for its input.
    fn new(is_warming: bool) -> Self {
        let table = Table::new();
        let book = OrderBook::default();
        let instance = Instance::start_due_in(&book, table.bound(), table.now());
        book.work_off();
        let mut it = Self {
            table,
            book,
            instance,
        };
        it.frame(if is_warming { f64::NAN } else { HIGH });
        let state = if is_warming {
            InstanceState::Warming
        } else {
            InstanceState::Running
        };
        assert_eq!(it.instance.state(), state);
        it
    }

    /// Another rule of the same revision hangs the loader. It has a program of its own, as each load of a bundle gives.
    fn hang_the_loader(&self) {
        let other = Table::new();
        let _at = Instance::start_due_in(&self.book, other.bound(), other.now());
        self.book.hang_a_loader();
    }

    /// The next frame, at its instant.
    fn frame(&mut self, x: f64) -> Frame {
        self.frame_late_by(x, Duration::ZERO)
    }

    fn frame_late_by(&mut self, x: f64, late_by: Duration) -> Frame {
        let due = self.instance.next_due();
        let wait = due.checked_duration_since(self.table.now().monotonic());
        self.table.clock.advance(wait.unwrap());
        held_up(&mut self.instance, &self.table, x, late_by).unwrap()
    }

    /// The frame after one that was missed.
    fn frame_after_a_gap(&mut self) -> Frame {
        self.table.clock.advance(PERIOD * 2);
        let frame = frame(&mut self.instance, &self.table, HIGH);
        assert_eq!(frame.skipped, 1);
        frame
    }

    /// How many engines of its program were made, on this thread and by the loader.
    fn engines(&self) -> usize {
        self.instance.rule.program.faults.makers().len()
    }

    /// `frame` was parked, no engine was made for it, and none is ordered, then or later.
    fn parks_by(mut self, frame: &Frame) {
        assert_eq!(frame.answer, parked(WHY));
        assert_eq!((self.engines(), self.book.take_the_orders()), (1, 0));
        stays_parked(&mut self.instance, &self.table, &WHY, frame.run);
        assert_eq!((self.engines(), self.book.take_the_orders()), (1, 0));
    }
}

const LATE: Duration = Duration::from_secs(2);

/// Its engine goes on, whatever becomes of the loader.
#[test]
fn an_instance_of_a_program_that_hung_the_loader_runs_on_while_it_needs_no_other_engine() {
    let mut it = Running::new(false);
    it.hang_the_loader();
    for _ in 0..1000 {
        assert_eq!(it.frame(HIGH).outputs.len(), 3);
    }
    assert_eq!((it.engines(), it.book.take_the_orders()), (1, 0));
}

#[test]
fn an_instance_that_misses_a_frame_after_the_mark_is_parked_in_the_next_one_without_an_engine() {
    let mut it = Running::new(false);
    it.hang_the_loader();
    let frame = it.frame_after_a_gap();
    it.parks_by(&frame);
}

/// The engine is as it was, and nobody may go on from a state that has a hole.
#[test]
fn an_instance_whose_engine_refuses_a_frame_after_the_mark_is_parked_in_the_next_one() {
    let mut it = Running::new(false);
    it.hang_the_loader();
    assert_eq!(it.frame(0.0).outputs.len(), 0);
    assert_eq!(it.instance.state(), InstanceState::Holding);
    let frame = it.frame(HIGH);
    it.parks_by(&frame);
}

/// It would make one in this frame, and another in the next one.
#[test]
fn an_instance_whose_frame_is_late_after_the_mark_is_parked_in_that_frame() {
    let mut it = Running::new(false);
    it.hang_the_loader();
    let frame = it.frame_late_by(HIGH, LATE);
    assert_eq!(frame.late_by(), LATE);
    it.parks_by(&frame);
}

/// The late frame had its engine before the mark, and the one after it needs another.
#[test]
fn an_instance_whose_frame_was_late_just_before_the_mark_is_parked_in_the_next_one() {
    let mut it = Running::new(false);
    assert_eq!(it.frame_late_by(HIGH, LATE).outputs.len(), 3);
    assert_eq!(it.engines(), 2);
    it.hang_the_loader();
    let frame = it.frame(HIGH);
    assert_eq!((&frame.answer, it.engines()), (&parked(WHY), 2));
}

/// While it is held it needs no engine, and says why it is held.
#[test]
fn an_instance_that_is_held_is_parked_in_the_frame_in_which_its_input_is_back() {
    let mut it = Running::new(false);
    it.frame(f64::NAN);
    it.hang_the_loader();
    for _ in 0..3 {
        it.frame(f64::NAN);
        assert_eq!(it.instance.state(), InstanceState::Holding);
    }
    let frame = it.frame(HIGH);
    it.parks_by(&frame);
}

/// The engine that the loader made before is used, whatever the mark says, and it is the last one.
#[test]
fn an_instance_that_warms_uses_the_engine_that_it_has_and_is_parked_when_it_needs_another() {
    let mut it = Running::new(true);
    it.hang_the_loader();
    it.frame(f64::NAN);
    assert_eq!(it.instance.state(), InstanceState::Warming);
    assert_eq!(it.frame(HIGH).outputs.len(), 3);
    assert_eq!(it.engines(), 1);
    let frame = it.frame_after_a_gap();
    it.parks_by(&frame);
}

/// No frame has seen that engine yet.
#[test]
fn an_engine_that_was_handed_over_before_the_mark_is_used_after_it() {
    let table = Table::new();
    let book = OrderBook::default();
    let mut instance = Instance::start_due_in(&book, table.bound(), table.now());
    book.work_off();
    let other = Table::new();
    let _at = Instance::start_due_in(&book, other.bound(), other.now());
    book.hang_a_loader();
    assert_eq!(frame(&mut instance, &table, HIGH).outputs.len(), 3);
}

/// The first run ends before it had a frame. The next one has its engine, marked or not, and the first frame says why there
/// is another run.
#[test]
fn an_instance_whose_first_frame_is_late_or_comes_after_a_missed_one_runs_it_with_the_engine_that_it_has()
 {
    let missed = (1, Duration::ZERO, RunStart::FrameMissed);
    let late = (0, LATE, RunStart::FrameLate);
    for (gap, late_by, cause) in [missed, late] {
        for is_marked in [false, true] {
            let table = Table::new();
            let book = OrderBook::default();
            let instance = Instance::start_due_in(&book, table.bound(), table.now());
            book.work_off();
            table.clock.advance(PERIOD * gap);
            let mut it = Running {
                table,
                book,
                instance,
            };
            if is_marked {
                it.hang_the_loader();
            }
            let first = held_up(&mut it.instance, &it.table, HIGH, late_by).unwrap();
            assert_eq!((first.run.number, first.run.cause), (2, cause));
            assert_eq!((first.outputs.len(), it.engines()), (3, 1));
        }
    }
}

/// The engine that refused is as it was, and the first frame that it takes begins another run.
#[test]
fn an_engine_that_refuses_the_first_frame_of_a_run_is_the_engine_of_the_next_one() {
    let mut it = Running::new(true);
    it.hang_the_loader();
    for _ in 0..3 {
        assert_eq!(it.frame(0.0).outputs.len(), 0);
        assert_eq!(it.instance.state(), InstanceState::Holding);
    }
    assert_eq!(it.frame(HIGH).outputs.len(), 3);
    assert_eq!(it.engines(), 1);
    // It has a state now.
    let frame = it.frame_after_a_gap();
    it.parks_by(&frame);
}

/// The log has the park once, and nothing of a new engine.
#[test]
fn an_instance_that_panics_after_the_mark_is_parked_in_that_frame_and_orders_nothing() {
    for place in [Place::Gate, Place::Time, Place::Frame] {
        let mut it = Running::new(false);
        it.hang_the_loader();
        let log = Log::new();
        it.instance.rule.program.faults.panic_at(&[place]);
        let frame = it.frame(HIGH);
        assert_eq!(frame.inputs.len(), 1);
        it.parks_by(&frame);
        let line = "ERROR a fault rule is parked until the node starts again rule=\"MADE-UP\" run=1 \
                    why=the loader did not get done with an engine of its program";
        assert_eq!(log.lines(), [line], "{place:?}");
    }
}

/// The first one was before the mark, and its engine came in time.
#[test]
fn a_second_panic_within_the_hour_is_told_as_that_also_when_the_program_hung_the_loader() {
    let mut it = Running::new(false);
    let faults = Arc::clone(&it.instance.rule.program.faults);
    faults.panic_at(&[Place::Frame]);
    it.frame(HIGH);
    it.book.work_off();
    assert_eq!(it.frame(HIGH).outputs.len(), 3);
    it.hang_the_loader();
    faults.panic_at(&[Place::Frame]);
    assert_eq!(it.frame(HIGH).answer, parked(Parked::Panicked));
    assert_eq!((it.engines(), it.book.take_the_orders()), (2, 0));
}

/// The loader hangs in the engine of the first, and the second one waits behind that. The third comes later. No other
/// loader ever starts.
#[test]
fn an_instance_that_waits_for_its_engine_is_parked_in_its_next_frame_though_no_loader_tells_it() {
    let book = OrderBook::default();
    let tables = [(); 3].map(|()| Table::new());
    let start = |table: &Table| Instance::start_due_in(&book, table.bound(), table.now());
    let mut at = start(&tables[0]);
    let hangs = at.rule.program.faults.hang();
    let loader = Loader::start(&book, Heartbeat::default()).unwrap();
    hangs.until_it_hangs();
    let mut waits = start(&tables[1]);
    for (instance, table) in [(&mut at, &tables[0]), (&mut waits, &tables[1])] {
        frame(instance, table, HIGH);
        assert_eq!(instance.state(), InstanceState::Loading);
        table.clock.advance(PERIOD);
    }

    book.end_turn();
    let mut comes_later = start(&tables[2]);
    // The input of the second one does not pass, and that makes no difference.
    let rows = [
        (&mut at, &tables[0], HIGH),
        (&mut waits, &tables[1], f64::NAN),
        (&mut comes_later, &tables[2], HIGH),
    ];
    for (instance, table, x) in rows {
        let first = frame(instance, table, x);
        assert_eq!((first.answer, first.inputs.len()), (parked(WHY), 1));
        stays_parked(instance, table, &WHY, first.run);
    }

    // What the loader still makes changes nothing.
    drop(hangs);
    assert_eq!(loader.stop(), Ok(()));
    let run = at.program.run;
    stays_parked(&mut at, &tables[0], &WHY, run);
}
