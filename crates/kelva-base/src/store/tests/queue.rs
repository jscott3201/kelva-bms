//! Whose turn is next, without a thread, and then with many.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::AtomicBool;

use proptest::prelude::*;

use super::super::queue::Line;
use super::*;

/// Ends turns until nobody waits, and gives the numbers in the order in which they had one.
fn turns(line: &mut Line, of: &[u64]) -> Vec<u64> {
    let mut had = Vec::new();
    while let Some(has_it) = of.iter().find(|number| line.has_turn(**number)) {
        had.push(*has_it);
        line.pass_on();
    }
    had
}

/// `lanes` arrive behind one that has the turn. The answer is who has it after that one, by their places in `lanes`.
fn order(lanes: &[Lane]) -> Vec<usize> {
    let mut line = Line::default();
    let first = line.arrive(Lane::Other);
    let numbers: Vec<_> = lanes.iter().map(|lane| line.arrive(*lane)).collect();
    assert!(line.has_turn(first));
    line.pass_on();
    let had = turns(&mut line, &numbers);
    let place = |number: &u64| numbers.iter().position(|of| of == number).unwrap();
    had.iter().map(place).collect()
}

use Lane::{Command as C, Other as O};

#[test]
fn inside_a_lane_the_first_to_come_is_the_first_to_write() {
    assert_eq!(order(&[O; 5]), [0, 1, 2, 3, 4]);
    assert_eq!(order(&[C; 5]), [0, 1, 2, 3, 4]);
}

#[test]
fn a_command_goes_ahead_of_everything_that_waits_in_the_other_lane() {
    assert_eq!(order(&[O, O, C, O, C]), [2, 4, 0, 1, 3]);
}

#[test]
fn after_eight_commands_in_a_row_one_that_waits_in_the_other_lane_has_its_turn() {
    let lanes = [[O; 2].as_slice(), &[C; 20]].concat();
    let had = order(&lanes);
    let others: Vec<_> = had.iter().map(|place| *place < 2).collect();
    assert_eq!(others.iter().position(|is_other| *is_other), Some(8));
    // The count starts again.
    assert_eq!(
        others.iter().skip(9).position(|is_other| *is_other),
        Some(8)
    );
    assert_eq!(had.len(), lanes.len());
}

/// Commands that nobody waits for behind have kept nobody waiting.
#[test]
fn commands_count_only_while_somebody_waits_in_the_other_lane() {
    let mut line = Line::default();
    let first = line.arrive(C);
    let mut commands: Vec<_> = (0..7).map(|_| line.arrive(C)).collect();
    assert_eq!(turns(&mut line, &[&[first], &*commands].concat()).len(), 8);
    let holds = line.arrive(C);
    let other = line.arrive(O);
    commands = (0..9).map(|_| line.arrive(C)).collect();
    assert!(line.has_turn(holds));
    line.pass_on();
    let had = turns(&mut line, &[&*commands, &[other]].concat());
    assert_eq!(had.iter().position(|number| *number == other), Some(8));
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Arrives(Lane),
    /// The one that waits at this place gives up.
    Leaves(Lane, usize),
    Ends,
}

fn steps() -> impl Strategy<Value = Vec<Step>> {
    let lane = || prop_oneof![Just(C), Just(O)];
    let step = prop_oneof![
        4 => lane().prop_map(Step::Arrives),
        1 => (lane(), 0..4_usize).prop_map(|(lane, place)| Step::Leaves(lane, place)),
        3 => Just(Step::Ends),
    ];
    proptest::collection::vec(step, 1..200)
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn whatever_comes_each_has_one_turn_in_order_and_no_lane_is_forgotten(steps in steps()) {
        let mut line = Line::default();
        let mut waiting = [VecDeque::new(), VecDeque::new()];
        let of = |lane| usize::from(lane == O);
        let mut turn = None;
        let mut ahead = 0;
        // At the end everybody else has a turn.
        for step in steps.into_iter().chain([Step::Ends; 200]) {
            match step {
                Step::Arrives(lane) => {
                    let number = line.arrive(lane);
                    if turn.is_none() {
                        turn = Some(number);
                    } else {
                        waiting[of(lane)].push_back(number);
                    }
                }
                Step::Leaves(lane, place) => {
                    if let Some(number) = waiting[of(lane)].remove(place) {
                        line.leave(lane, number);
                        prop_assert!(!line.has_turn(number));
                        if lane == O && waiting[1].is_empty() {
                            ahead = 0;
                        }
                    }
                }
                Step::Ends => {
                    // Without a turn there is nothing to end.
                    let Some(ended) = turn else { continue };
                    line.pass_on();
                    prop_assert!(!line.has_turn(ended));
                    let firsts = [waiting[0].front(), waiting[1].front()];
                    let has_it = |first: Option<&u64>| first.is_some_and(|number| line.has_turn(*number));
                    let next = firsts.map(has_it);
                    match firsts {
                        [None, None] => prop_assert_eq!(next, [false, false]),
                        [_, None] => prop_assert_eq!(next, [true, false]),
                        [None, _] => prop_assert_eq!(next, [false, true]),
                        [Some(_), Some(_)] => {
                            prop_assert_eq!(next, [ahead < 8, ahead >= 8]);
                        }
                    }
                    ahead = if next[0] && firsts[1].is_some() { ahead + 1 } else { 0 };
                    turn = match next {
                        [false, false] => None,
                        [is_command, _] => waiting[usize::from(!is_command)].pop_front(),
                    };
                }
            }
        }
        prop_assert_eq!(turn, None);
        // Nobody is left behind: the next to come has the turn at once.
        let next = line.arrive(O);
        prop_assert!(line.has_turn(next));
    }
}

/// Changes of both lanes at once, some of which panic and some of which cannot wait for long.
#[test]
fn nobody_writes_beside_another_whatever_becomes_of_the_turns() {
    let queue = Queue::default();
    let is_taken = AtomicBool::new(false);
    let had = AtomicU64::new(0);
    let refused = AtomicU64::new(0);
    thread::scope(|scope| {
        for number in 0..8_u32 {
            let (queue, is_taken, had, refused) = (&queue, &is_taken, &had, &refused);
            scope.spawn(move || {
                for round in 0..200_u32 {
                    let lane = if number.is_multiple_of(2) { C } else { O };
                    let is_hasty = (number + round).is_multiple_of(3);
                    let limit = Duration::from_micros(if is_hasty { 50 } else { 30_000_000 });
                    let Ok(turn) = queue.turn(lane, "base", &Wait::of(limit)) else {
                        assert!(is_hasty, "one that could wait was refused");
                        refused.fetch_add(1, Ordering::Relaxed);
                        continue;
                    };
                    let done = catch_unwind(AssertUnwindSafe(|| {
                        let _turn = turn;
                        assert!(!is_taken.swap(true, Ordering::SeqCst), "two at once");
                        thread::yield_now();
                        is_taken.store(false, Ordering::SeqCst);
                        had.fetch_add(1, Ordering::Relaxed);
                        if round.is_multiple_of(5) {
                            std::panic::resume_unwind(Box::new("a defect"));
                        }
                    }));
                    assert_eq!(done.is_err(), round.is_multiple_of(5));
                }
            });
        }
    });
    assert_eq!(queue.who_waits(), (0, 0, false));
    let (had, refused) = (had.into_inner(), refused.into_inner());
    assert_eq!(had + refused, 8 * 200);
}

#[test]
fn the_longest_wait_of_each_lane_stays_and_to_ask_changes_nothing() {
    let queue = Queue::default();
    let ms = Duration::from_millis;
    for (lane, waited) in [(C, 3), (O, 40), (C, 7), (O, 10), (C, 5)] {
        queue.has_waited(lane, ms(waited));
    }
    let longest = |command, other| LongestWaits {
        command: ms(command),
        other: ms(other),
    };
    assert_eq!(queue.longest(), longest(7, 40));
    assert_eq!(queue.longest(), longest(7, 40));
    queue.has_waited(O, ms(1));
    queue.has_waited(C, ms(8));
    assert_eq!(queue.longest(), longest(8, 40));
}
