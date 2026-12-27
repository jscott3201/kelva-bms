//! What calls bring in another order than it came about.

use std::fmt::Debug;
use std::task::{Context, Poll, Waker};

use proptest::prelude::*;

use super::*;
use crate::contract::DeviceText;

/// Limits under which a device is lost after `misses`.
fn lost_after(misses: u32) -> Limits {
    Limits {
        misses_before_offline: misses,
        ..Limits::default()
    }
}

fn is_free_to_write(board: &Board) -> bool {
    board.may_write(device()).is_ok()
}

/// The next update that waits in the stream.
pub(super) fn next(updates: &mut Updates) -> Option<Update> {
    let next = std::pin::pin!(updates.next());
    match next.poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(update) => update,
        Poll::Pending => None,
    }
}

/// All that a board shows of the device and its points, without what calls cost.
fn shown(board: &Board) -> (NetworkHealth, Vec<Option<CollectionState>>) {
    let health = NetworkHealth {
        usage: Usage::default(),
        ..board.health()
    };
    let points = inputs(POINTS).into_iter();
    let points = points.map(|source| board.collection(source.point));
    (health, points.collect())
}

/// A board that watches [`POINTS`] points, each in a stream of its own. Every one was read once.
fn read_once(clock: &SimulatedClock, limits: Limits) -> (Board, Vec<Updates>) {
    let board = board_with(clock, limits);
    board.starting();
    board.started();
    let watch = |source| board.watch(vec![source]).unwrap();
    let mut streams: Vec<_> = inputs(POINTS).into_iter().map(watch).collect();
    let targets = due(&board);
    assert!(board.answered(values(&board, poll(&board), &targets), &targets));
    for stream in &mut streams {
        assert!(matches!(next(stream), Some(Update::Sample(_))));
    }
    (board, streams)
}

#[test]
fn a_miss_that_is_older_than_an_answer_counts_for_nothing() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let (board, mut streams) = read_once(&clock, lost_after(1));
    let targets = due(&board);
    for why in [Why::NoAnswer, Why::NoRoute, Why::Unreadable] {
        let call = poll(&board);
        let answer = values(&board, poll(&board), &targets);
        clock.advance(SECOND);
        let miss = nothing(&board, call, why);
        assert!(board.answered(answer, &targets));
        let before = shown(&board);
        for blame in [Blame::Either, Blame::Device, Blame::Points] {
            board.missed(&miss, &targets, blame);
            assert_eq!(shown(&board), before, "{why:?} {blame:?}");
        }
        assert!(is_free_to_write(&board));
    }
    for stream in &mut streams {
        assert!(matches!(next(stream), Some(Update::Sample(_))));
        assert_eq!(next(stream), None);
    }
}

#[test]
fn an_answer_that_is_older_than_a_loss_or_a_failure_of_the_driver_brings_nothing_back() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    for fails in [false, true] {
        let (board, mut streams) = read_once(&clock, lost_after(1));
        let targets = due(&board);
        let answer = values(&board, poll(&board), &targets);
        if fails {
            let at = clock.clock().now();
            let (kind, text) = (FailureKind::Link, String::new());
            board.failed(Failure { at, kind, text }, SECOND);
            board.starting();
            board.started();
        } else {
            board.missed(&failed(&board, Why::NoAnswer), &targets, Blame::Device);
        }
        let before = shown(&board);
        assert!(!board.answered(answer, &targets));
        assert_eq!(shown(&board), before);
        assert!(!is_free_to_write(&board));
        for stream in &mut streams {
            assert!(matches!(next(stream), Some(Update::Down(_))));
            assert_eq!(next(stream), None);
        }
    }
}

#[test]
fn another_device_counts_from_when_it_was_found_and_not_from_when_its_call_began() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    for is_regular in [false, true] {
        for is_after in [false, true] {
            let (board, _streams) = read_once(&clock, Limits::default());
            let targets = due(&board);
            let why = Why::WrongDevice { instance: Some(7) };
            let long = poll(&board);
            let found = (!is_after).then(|| nothing(&board, poll(&board), why));
            let answer = values(&board, poll(&board), &targets);
            let found = found.unwrap_or_else(|| nothing(&board, long, why));
            assert!(board.answered(answer, &targets));
            if is_regular {
                board.missed(&found, &targets, Blame::Either);
            } else {
                board.found_another(found.ended, Some(7));
            }
            assert_eq!(is_free_to_write(&board), !is_after);
            assert_eq!(board.lost().is_some(), is_after);
        }
    }
}

#[test]
fn no_point_goes_down_from_before_the_last_answer_that_counted() {
    type Tells = fn(&Board, &Failed, &[Target]);
    let tells: [(&str, Tells); 3] = [
        ("by a call beside the reads", |board, found, _| {
            board.found_another(found.ended, Some(7));
        }),
        ("by a regular read", |board, found, targets| {
            board.missed(found, targets, Blame::Either);
        }),
        ("alone", |board, found, targets| {
            let silent = Failed {
                why: Why::NoAnswer,
                text: String::new(),
                ..*found
            };
            let (proof, part) = (targets[1], &targets[..1]);
            let verdict = board.missed(&silent, part, Blame::Points);
            assert_eq!(verdict, Verdict::Unproven);
            assert!(board.proven(answer(board), proof, &silent, part));
        }),
    ];
    for (name, tell) in tells {
        let clock = SimulatedClock::starting_at(UNIX_EPOCH);
        let (board, mut streams) = read_once(&clock, lost_after(1));
        let targets = due(&board);
        let answered = poll(&board);
        let found = failed(&board, Why::WrongDevice { instance: Some(7) });
        clock.advance(SECOND);
        assert!(board.answered(values(&board, answered, &targets), &targets));
        let Some(Update::Sample(sample)) = next(&mut streams[0]) else {
            panic!("no sample");
        };
        clock.advance(SECOND);
        tell(&board, &found, &targets);
        let Some(Update::Down(down)) = next(&mut streams[0]) else {
            panic!("no down mark, told {name}");
        };
        let earlier = sample.arrived.monotonic();
        assert!(down.at.monotonic() >= earlier, "{name}");
    }
}

#[test]
fn a_miss_after_another_device_was_found_does_not_make_that_older() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let (board, _streams) = read_once(&clock, Limits::default());
    let found = failed(&board, Why::WrongDevice { instance: None });
    let verdict = board.missed(&failed(&board, Why::NoAnswer), &due(&board), Blame::Either);
    assert_eq!(verdict, Verdict::Missed);
    board.found_another(found.ended, None);
    assert_eq!(board.lost(), Some(DownReason::Replaced));
}

#[test]
fn a_proof_that_the_device_is_there_does_not_blame_points_for_what_was_before_another_one() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    for found_at in [None, Some(false), Some(true)] {
        let (board, mut streams) = read_once(&clock, lost_after(1));
        let targets = due(&board);
        let (proof, part) = (targets[0], [targets[1]]);
        // It is down alone already, and so stays the one at fault when all are down.
        for _ in 0..2 {
            let silent = failed(&board, Why::NoAnswer);
            board.missed(&silent, &part, Blame::Points);
            assert!(board.proven(answer(&board), proof, &silent, &part));
        }
        let silent = failed(&board, Why::NoAnswer);
        board.missed(&silent, &part, Blame::Points);
        let mut proven = (found_at != Some(true)).then(|| poll(&board));
        if found_at.is_some() {
            board.found_another(board.mark(), None);
        }
        let call = proven.take().unwrap_or_else(|| poll(&board));
        let counts = board.proven(values(&board, call, &[proof]), proof, &silent, &part);
        assert_eq!(counts, found_at != Some(false));
        let mut last = None;
        while let Some(Update::Down(down)) = next(&mut streams[1]) {
            last = Some((down.reason, down.is_alone));
        }
        let expected = match found_at {
            None => (DownReason::NoAnswer { missed: 1 }, true),
            Some(_) => (DownReason::Replaced, false),
        };
        assert_eq!(last, Some(expected), "{found_at:?}");
    }
}

#[test]
fn what_was_asked_before_a_point_was_taken_out_is_no_value_of_it_when_it_is_back() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let (board, _streams) = read_once(&clock, Limits::default());
    let targets = due(&board);
    let answer = values(&board, poll(&board), &targets);
    let all: Vec<_> = targets.iter().map(|target| target.point).collect();
    board.unwatch(&all);
    let mut back = board.watch(inputs(POINTS)).unwrap();
    // The device did answer. But no value of a point that is watched now says so.
    assert!(board.answered(answer, &targets));
    assert_eq!(next(&mut back), None);
    assert!(!is_free_to_write(&board));
    let unread = board.round(Which::Unread).sound;
    assert_eq!(unread.len(), targets.len());
}

/// How many points the board of a random order watches.
const POINTS: u8 = 3;

/// What a call brings.
#[derive(Clone, Copy, Debug)]
enum Came {
    Answer,
    /// Nothing, which speaks against the device or against the points.
    Miss(Blame),
    /// Another device, found by a regular read or by a call beside them.
    Another {
        is_regular: bool,
    },
}

/// Something that happens. The number chooses among the calls or the points that there are.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// A call for the points whose bit is set, as far as they are due.
    Begins(usize),
    Ends(usize, Came),
    /// The board hears of a call that ended.
    IsTold(usize),
    OutAndBack(usize),
    DriverFails,
}

fn any_step() -> impl Strategy<Value = Step> {
    let came = prop_oneof![
        4 => Just(Came::Answer),
        1 => Just(Came::Miss(Blame::Either)),
        1 => Just(Came::Miss(Blame::Device)),
        1 => Just(Came::Miss(Blame::Points)),
        2 => any::<bool>().prop_map(|is_regular| Came::Another { is_regular }),
    ];
    prop_oneof![
        6 => (1_usize..1 << POINTS).prop_map(Step::Begins),
        6 => (any::<usize>(), came).prop_map(|(which, came)| Step::Ends(which, came)),
        6 => any::<usize>().prop_map(Step::IsTold),
        2 => any::<usize>().prop_map(Step::OutAndBack),
        1 => Just(Step::DriverFails),
    ]
}

/// A call that began at this step of the order.
struct Asked<'a> {
    call: Call<'a>,
    targets: Vec<Target>,
    began: usize,
}

/// What a call brought at this step of the order.
struct Brought {
    came: Result<Answer, (Failed, Blame, bool)>,
    targets: Vec<Target>,
    began: usize,
    ended: usize,
}

impl Asked<'_> {
    /// Ends the call at `step`. A value of it is the step at which it began.
    fn ends(self, board: &Board, step: usize, came: Came) -> Brought {
        let Self {
            call,
            targets,
            began,
        } = self;
        // Another device has the step at which it was found as its name.
        let instance = u32::try_from(step).ok();
        let another = Why::WrongDevice { instance };
        let came = match came {
            Came::Answer => {
                let mut answer = values(board, call, &targets);
                let value = Value::Text(DeviceText::new(&began.to_string(), 20));
                for sample in &mut answer.samples {
                    sample.value = Ok(value.clone());
                }
                Ok(answer)
            }
            Came::Miss(blame) => Err((nothing(board, call, Why::NoAnswer), blame, true)),
            Came::Another { is_regular } => {
                Err((nothing(board, call, another), Blame::Either, is_regular))
            }
        };
        Brought {
            came,
            targets,
            began,
            ended: step,
        }
    }
}

/// What the network and its device are, since when, and how often that has changed.
fn states(health: &NetworkHealth) -> impl PartialEq + Debug + use<> {
    let device = &health.devices[0];
    (
        (health.state, health.since, health.changes),
        (device.state, device.since, device.changes),
    )
}

/// What the board was told so far, as steps of the order in which it came about.
#[derive(Default)]
struct Told {
    /// Where the youngest answer began that was not older than anything else told before it.
    answered: usize,
    /// Where another device was found last.
    found: usize,
    /// Where the youngest miss that counted began.
    missed: usize,
    failed: usize,
    /// Where the collection of each point began.
    collected: Vec<usize>,
}

impl Told {
    /// Tells the board, and checks that it takes no notice of what is old.
    fn tell(&mut self, board: &Board, brought: Brought) {
        let Brought {
            came,
            targets,
            began,
            ended,
        } = brought;
        let newest = [self.answered, self.found, self.missed, self.failed];
        let is_new = began > newest.into_iter().max().unwrap();
        let before = shown(board);
        let is_new = match came {
            Ok(answer) => {
                assert_eq!(board.answered(answer, &targets), is_new);
                if is_new {
                    self.answered = began;
                }
                is_new
            }
            Err((another, blame, is_regular)) if matches!(another.why, Why::WrongDevice { .. }) => {
                let is_known = self.found > self.answered;
                let is_newest = ended > newest.into_iter().max().unwrap();
                let name = u32::try_from(ended).ok();
                if is_regular {
                    board.missed(&another, &targets, blame);
                } else {
                    board.found_another(another.ended, name);
                }
                self.found = self.found.max(ended);
                let is_new = is_newest || (!is_known && ended > self.answered);
                if is_new {
                    let last = board.health().devices[0].last_replacement.clone().unwrap();
                    assert_eq!(last.by, name.map(DeviceIdentity::Bacnet));
                }
                is_new
            }
            Err((miss, blame, _)) => {
                board.missed(&miss, &targets, blame);
                if is_new {
                    self.missed = began;
                }
                is_new
            }
        };
        if !is_new {
            assert_eq!(shown(board), before);
        }
    }

    /// Checks what holds after every step, whatever happened.
    fn check(&self, board: &Board, streams: &mut [Updates]) {
        let is_replaced = self.found > self.answered;
        let health = board.health();
        assert_eq!(
            health.devices[0].state == DeviceState::Replaced,
            is_replaced
        );
        assert_eq!(states(&board.health_copy().health), states(&health));
        if is_free_to_write(board) {
            assert!(self.answered > self.found.max(self.failed));
            let is_collected = |began: &usize| self.answered > *began;
            assert!(self.collected.iter().any(is_collected));
        }
        for (stream, collected) in streams.iter_mut().zip(&self.collected) {
            while let Some(update) = next(stream) {
                let Update::Sample(Sample { value, .. }) = update else {
                    continue;
                };
                let Ok(Value::Text(began)) = value else {
                    panic!("{value:?}");
                };
                let began: usize = began.uncleaned().parse().unwrap();
                assert_eq!(began, self.answered);
                assert!(began > self.found.max(self.failed).max(*collected));
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// In whatever order the board hears of it, a write is allowed and a value is given only while the
    /// newest that is known is an answer of the configured device.
    #[test]
    fn only_the_newest_answer_of_the_configured_device_allows_a_write_and_gives_values(
        misses in 1_u32..4,
        steps in prop::collection::vec(any_step(), 1..60),
    ) {
        let clock = SimulatedClock::starting_at(UNIX_EPOCH);
        let board = board_with(&clock, lost_after(misses));
        board.starting();
        board.started();
        let sources = inputs(POINTS);
        let watch = |number: usize| board.watch(vec![sources[number].clone()]).unwrap();
        let mut streams: Vec<_> = (0..sources.len()).map(watch).collect();
        let asks = |began, points: usize| {
            let is_asked = |target: &Target| {
                let number = sources.iter().position(|source| source.point == target.point);
                points & (1 << number.unwrap()) != 0
            };
            let targets = due(&board).into_iter().filter(is_asked).collect();
            Asked { call: poll(&board), targets, began }
        };
        let mut told = Told { collected: vec![0; sources.len()], ..Told::default() };
        let (mut open, mut ended) = (Vec::new(), Vec::new());
        let count = steps.len();
        for (step, what) in (1..).zip(steps) {
            match what {
                Step::Begins(points) => open.push(asks(step, points)),
                Step::Ends(which, came) if !open.is_empty() => {
                    let asked = open.swap_remove(which % open.len());
                    ended.push(asked.ends(&board, step, came));
                }
                Step::IsTold(which) if !ended.is_empty() => {
                    told.tell(&board, ended.swap_remove(which % ended.len()));
                }
                Step::Ends(..) | Step::IsTold(_) => {}
                Step::OutAndBack(which) => {
                    let number = which % sources.len();
                    board.unwatch(&[sources[number].point]);
                    streams[number] = watch(number);
                    told.collected[number] = step;
                }
                Step::DriverFails => {
                    let at = clock.clock().now();
                    let (kind, text) = (FailureKind::Link, String::new());
                    board.failed(Failure { at, kind, text }, SECOND);
                    board.starting();
                    board.started();
                    told.failed = step;
                }
            }
            told.check(&board, &mut streams);
        }
        // Whatever is still under way then, the next answer of the device brings all back.
        clock.advance(DAY);
        let began = count + 1;
        let all = asks(began, usize::MAX);
        told.tell(&board, all.ends(&board, count + 2, Came::Answer));
        told.check(&board, &mut streams);
        prop_assert_eq!(told.answered, began);
        prop_assert!(is_free_to_write(&board));
        prop_assert_eq!(board.health().devices[0].points_down, 0);
        for late in ended {
            told.tell(&board, late);
            told.check(&board, &mut streams);
        }
        let is_replaced = told.found > told.answered;
        prop_assert_eq!(is_free_to_write(&board), !is_replaced);
    }
}
