//! A node with more to do than it can. The thread of a rule finds a frame that is due and is held up before it copies the
//! inputs, or after that, while readings go on arriving. No rule may take that for a step of the clock.

use proptest::collection::vec;

use super::losses::on_two_inputs;
use super::*;
use crate::tests::made_up_rule::{other_point, point};

/// What happens around one frame: how long after its instant the thread looks at the clock, what each input has read just
/// before that, how long the thread is held up before it copies the inputs, what they read meanwhile, and how long it is
/// held up after that. The times are in 64ths of a second, which the engine's times hold exactly.
type HeldUp = (u32, [Option<f64>; 2], u32, [Option<f64>; 2], u32);

const ON_TIME: HeldUp = (0, [Some(HIGH); 2], 0, [None; 2], 0);

/// It looks 4.875 s after its instant and is held up for a quarter of a second, so until after the next one.
const PAST_THE_NEXT_INSTANT: HeldUp = (312, [Some(HIGH); 2], 16, [Some(HIGH), None], 0);

/// A rule on two inputs that may both be silent for three periods, and the node around it.
struct Node {
    table: Table,
    instance: Instance,
}

impl Node {
    fn new() -> Self {
        let (table, book) = (Table::new(), OrderBook::default());
        let rule = on_two_inputs(&table);
        let instance = Instance::start_due_told(&book, &table.losses, rule, table.now());
        book.work_off();
        Self { table, instance }
    }

    /// Waits for the next frame, unless it is due already, and runs it. A rule that found a step would have told of it.
    #[track_caller]
    fn frame(&mut self, (after, reads, before_copy, reads_more, after_copy): HeldUp) -> Frame {
        let table = &self.table;
        let wait = |ticks| table.clock.advance(Duration::from_secs(1) / 64 * ticks);
        let read = |values: [Option<f64>; 2]| {
            for (point, value) in [point(), other_point()].into_iter().zip(values) {
                value.inspect(|value| table.take_of(point, *value, None));
            }
        };
        let until = self.instance.next_due();
        let until = until.checked_duration_since(table.now().monotonic());
        table.clock.advance(until.unwrap_or_default());
        wait(after);
        read(reads);
        let looked = table.reads();
        let mut looks = 0;
        let now = || {
            looks += 1;
            if looks == 1 {
                wait(before_copy);
                read(reads_more);
                return looked;
            }
            wait(after_copy);
            table.reads()
        };
        let frame = self.instance.step(now, &table.latest).unwrap();
        assert_eq!(table.losses.count(), 0);
        assert_ne!(self.instance.state(), InstanceState::Parked);
        frame
    }
}

/// Each row: what the other input reads, and why the next run begins. The late frame runs, or its other input is held, or
/// the engine refuses it. The next one is told an earlier time than the reading of the late one had, and than the engine
/// was told when that ran. Neither is taken for time that went back.
#[test]
fn the_frame_after_one_that_ran_past_the_next_instant_finds_no_step_whatever_became_of_that_one() {
    for (other, cause) in [
        (HIGH, RunStart::FrameLate),
        (f64::NAN, RunStart::InputsBack),
        (0.0, RunStart::FrameMissed),
    ] {
        let mut node = Node::new();
        for _ in 0..5 {
            node.frame(ON_TIME);
        }
        let mut how = PAST_THE_NEXT_INSTANT;
        how.1[1] = Some(other);
        let late = node.frame(how);
        let has_run = cause == RunStart::FrameLate;
        assert!(late.late_by() > PERIOD && has_run != late.outputs.is_empty());
        let next = node.frame(ON_TIME);
        assert_eq!((next.number, next.run.cause), (0, cause));
        assert!(next.late_by() < PERIOD / 4 && next.continuous);
    }
}

/// Each row: when the report is told and when the reading arrives, in milliseconds after the frame before. The late frame
/// is due after 5 s and runs after the next instant, so its reading counts at 10 s for the tracker.
#[test]
fn a_reading_that_counts_earlier_for_the_tracker_is_held_against_a_report_by_its_true_arrival() {
    for (told, read) in [
        (9999, 10_001),
        (10_000, 10_001),
        (10_001, 10_002),
        (10_001, 10_001),
        (10_002, 10_001),
        (10_002, 9999),
    ] {
        let table = Table::new();
        let mut instance = start(&table);
        frame(&mut instance, &table, HIGH);
        table.clock.advance(PERIOD);
        let mut looked = Some(table.reads());
        for at in 5001..=10_003 {
            table.clock.advance(Duration::from_millis(1));
            if at == told {
                table.lose_an_hour();
            }
            if at == read {
                table.take(HIGH, None);
            }
        }
        let now = || looked.take().unwrap_or_else(|| table.reads());
        let late = instance.step(now, &table.latest).unwrap();
        assert!(late.late_by() > PERIOD);
        let counts = read > told;
        assert_eq!(!late.outputs.is_empty(), counts, "{told}, {read}");
        let first = if counts { 3 } else { 2 };
        let next = frame(&mut instance, &table, HIGH);
        assert_eq!((next.run.number, next.number), (first, 0), "{told}, {read}");
        assert_eq!(table.losses.count(), 1);
    }
}

/// Often not at all, sometimes for no longer than a period, and sometimes past the next instant or the one after.
fn a_while() -> impl Strategy<Value = u32> {
    prop_oneof![5 => Just(0), 4 => 0..330_u32, 1 => 320..800_u32]
}

/// Mostly a value that the program takes. One that is no number is held, and the engine refuses zero for the second input.
fn reading() -> impl Strategy<Value = Option<f64>> {
    let (held, refused) = (Some(f64::NAN), Some(0.0));
    prop_oneof![4 => Just(None), 12 => Just(Some(HIGH)), 1 => Just(held), 1 => Just(refused)]
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, cases: 512, ..ProptestConfig::default() })]

    /// It finds no step of the clock in any of its frames.
    #[test]
    fn a_rule_on_an_overloaded_node_is_not_parked_and_nobody_is_told_however_often_its_thread_is_held_up(
        frames in vec((a_while(), [reading(), reading()], a_while(), [reading(), reading()], a_while()), 40),
    ) {
        let mut node = Node::new();
        for how in frames {
            node.frame(how);
        }
    }
}
