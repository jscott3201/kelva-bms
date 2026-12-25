//! Random histories of a rule over many starts of the node, held against a model of its own.
//!
//! The model knows the true time: how long it was from one frame to the next, whether the machine ran or not. That is the
//! time of day here, because nobody sets that clock wrong: it only ever jumps to the right time after a pause. One that is
//! set back has tests of its own. Whether a rule goes on in the first frame after a stop follows from the true time, and so
//! does how long an input was silent in a run. What each frame says is asked of an engine that has had every reading of the
//! run and was never stopped.

use std::cell::Cell;
use std::time::SystemTime;

use proptest::collection::vec;
use proptest::sample::{Index, select};
use proptest::test_runner::{TestCaseError, TestRunner};

use super::*;
use crate::rule::Made;

/// What happens to a rule.
#[derive(Clone, Debug)]
enum Event {
    /// So many frames on time, each on new readings. They are those of a scenario from this frame on.
    Frames(Index, u32),
    /// So many frames for which this input has no new reading.
    Silence(Index, u32),
    /// The thread comes to the next frame so many quarters of a period late.
    HeldUp(u32),
    Stop(Stop),
}

/// An orderly stop right after a frame, and the start after it. The times are fractions of a period.
#[derive(Clone, Debug)]
struct Stop {
    /// The machine starts again too, and the first instant comes after this time. When it runs on, it is the next instant
    /// or the one after that.
    first_instant: Result<f64, u32>,
    /// The machine was paused for this long before the program started, and nobody tells of it.
    paused: f64,
    /// Whether the clock is trusted from now on.
    is_trusted: bool,
    /// The first frame that has a reading of each input.
    first_with_readings: u32,
    /// How late the thread comes to each frame up to that.
    late_by: f64,
}

fn event() -> impl Strategy<Value = Event> {
    prop_oneof![
        10 => (any::<Index>(), 1..70_u32).prop_map(|(from, frames)| Event::Frames(from, frames)),
        2 => (any::<Index>(), 1..4_u32).prop_map(|(input, frames)| Event::Silence(input, frames)),
        1 => (1..10_u32).prop_map(Event::HeldUp),
        8 => stop().prop_map(Event::Stop),
    ]
}

prop_compose! {
    fn stop()(
        first_instant in prop_oneof![
            3 => prop_oneof![
                3 => select(vec![0.25, 0.75, 1.0, 1.25]),
                3 => 0.75..1.25,
                1 => 0.25..2.5,
            ].prop_map(Ok),
            1 => prop_oneof![6 => Just(1), 1 => Just(2)].prop_map(Err),
        ],
        paused in prop_oneof![12 => Just(0.0), 1 => 1.0..3.0],
        is_trusted in prop::bool::weighted(0.95),
        first_with_readings in prop_oneof![6 => Just(0), 1 => 1..3_u32],
        late_by in prop_oneof![6 => Just(0.0), 2 => select(vec![0.125, 0.25, 0.5])],
    ) -> Stop {
        Stop { first_instant, paused, is_trusted, first_with_readings, late_by }
    }
}

/// How long before its frame each input is read, in hundredths of a period.
fn before() -> impl Strategy<Value = [u32; 4]> {
    prop::array::uniform4(prop_oneof![Just(0), 0..100_u32])
}

/// A rule over its starts, and what is known of it without asking it.
struct Watched<'r> {
    start: Start<'r>,
    before: [u32; 4],
    /// The last reading of each input in this start, and the true time when it came.
    readings: Vec<Option<(Value, SystemTime)>>,
    /// What the last frame leaves for the next one. `None` when no run goes on from it.
    last: Option<Last>,
    /// It has had the readings of the whole run.
    never_stopped: Made,
}

#[derive(Clone)]
struct Last {
    /// The true time of the frame, and of the reading that it had of each input.
    at: SystemTime,
    readings: Vec<SystemTime>,
    engine_time: Duration,
    is_trusted: bool,
}

impl<'r> Watched<'r> {
    fn new(rule: &'r FaultRule, stale_after: Duration, before: [u32; 4]) -> Self {
        Self {
            start: Start::first_with(rule, stale_after),
            before,
            readings: vec![None; rule.program().inputs.len()],
            last: None,
            never_stopped: rule.program().make().unwrap(),
        }
    }

    fn period(&self) -> Duration {
        period_of(self.start.rule)
    }

    /// This part of a period, in whole microseconds. The store has no shorter ones.
    fn part(&self, part: f64) -> Duration {
        part_of(self.period(), part)
    }

    fn now(&self) -> SystemTime {
        self.start.table.now().civil()
    }

    /// Waits for the next frame, and comes to it this late. `new` gives the reading that comes of an input before it.
    fn frame(&mut self, late_by: Duration, new: impl Fn(usize) -> Option<Value>) -> Option<Frame> {
        let wait = self.start.until_due() + late_by;
        let period = self.period();
        let time = |input: usize| wait.saturating_sub(period * self.before[input] / 100);
        let mut order: Vec<_> = (0..self.readings.len()).map(|it| (time(it), it)).collect();
        order.sort_unstable();
        let mut passed = Duration::ZERO;
        for (time, input) in order {
            if let Some(value) = new(input) {
                self.start.passes(time - passed);
                passed = time;
                self.start.takes(input, &value, Via::Poll);
                self.readings[input] = Some((value, self.now()));
            }
        }
        self.start.passes(wait - passed);
        self.start.runs()
    }

    /// Holds a frame against the engine that was never stopped. Whether it goes on from the one before it is taken from the
    /// frame, for what comes between two stops has tests of its own.
    fn holds(&mut self, frame: &Frame) -> Result<(), TestCaseError> {
        let last = self.last.take();
        if frame.outputs.is_empty() {
            return Ok(());
        }
        let is_first_after_a_stop = frame.number == 0 && frame.run.cause == RunStart::Restored;
        let mut engine_time = Duration::ZERO;
        if frame.number > 0 || is_first_after_a_stop {
            prop_assert!(last.is_some(), "{:?}", frame);
            let last = last.unwrap();
            engine_time = last.engine_time + self.period();
            self.misses_nothing(&last, is_first_after_a_stop)?;
        } else {
            self.never_stopped = self.start.rule.program().make().unwrap();
        }
        let is_late = frame.late_by() > self.period() / 4;
        if is_late {
            engine_time += frame.late_by();
        }
        prop_assert_eq!(frame.engine_time, engine_time);

        let readings: Vec<_> = self.readings.iter().flatten().cloned().collect();
        let values = readings.iter().map(|(value, _)| match value {
            Value::Boolean(on) => oce_api::Value::Boolean(*on),
            Value::Number(number) => oce_api::Value::Real(*number),
            other => panic!("{other:?}"),
        });
        let values: Vec<_> = values.collect();
        let Made { engine, slots } = &mut self.never_stopped;
        let accepted = engine.execute_slots(slots, engine_time.as_secs_f64(), &values);
        let accepted = accepted.unwrap();
        let expected = accepted.outputs().map(|it| it.as_boolean().unwrap());
        let outputs = { frame.outputs.iter() }.map(|it| it.value == Value::Boolean(true));
        prop_assert!(outputs.eq(expected), "{:?}", frame);

        let can_judge = engine_time >= self.start.rule.settling();
        let can_judge = can_judge && !is_late && !is_first_after_a_stop;
        let judged = match frame.output("yFault") {
            Some(Value::Boolean(true)) => Answer::Fault,
            _ => Answer::Clear,
        };
        let expected = if can_judge { judged } else { RESTARTED };
        prop_assert_eq!(&frame.answer, &expected);
        self.last = (!is_late).then(|| Last {
            at: self.now(),
            readings: readings.into_iter().map(|(_, came)| came).collect(),
            engine_time,
            is_trusted: self.start.table.reads().is_trusted,
        });
        Ok(())
    }

    /// Holds the readings of a frame that goes on from `last` against those of that one. An input that may be silent for
    /// longer than a period was not silent for longer than it may. A frame in a run gives a quarter of a period more for that,
    /// and the first one after a stop does not.
    fn misses_nothing(
        &self,
        last: &Last,
        is_first_after_a_stop: bool,
    ) -> Result<(), TestCaseError> {
        let (period, stale_after) = (self.period(), self.start.stale_after);
        let more = if is_first_after_a_stop { 0 } else { 1 };
        let readings = self.readings.iter().flatten().zip(&last.readings);
        for ((_, came), before) in readings.filter(|_| stale_after > period) {
            let apart = came.duration_since(*before).unwrap();
            prop_assert!(apart <= stale_after + period / 4 * more, "{:?}", apart);
        }
        Ok(())
    }

    /// Stops the program right after a frame, and starts it again.
    fn stopped(mut self, stop: &Stop) -> Self {
        let trust = match stop.is_trusted {
            true => SimulatedTrust::trusted(),
            false => SimulatedTrust::untrusted(),
        };
        let table = &self.start.table;
        table.trust.set(trust.trust().now());
        table.clock.set_civil(self.now() + self.part(stop.paused));
        let way = match stop.first_instant {
            Ok(after) => Back::Rebooted(self.part(after)),
            Err(instants) => Back::Restarted(instants),
        };
        self.start = way.of(self.start);
        self.readings.fill(None);
        self
    }

    /// Whether the true times let the rule go on after `stop`, which left `last`, and how many instants before that are left
    /// out. It is asked before the first instant.
    fn goes_on(&self, stop: &Stop, last: &Last) -> (bool, u32) {
        let first_instant = self.now() + self.start.until_due();
        let gap = first_instant.duration_since(last.at).unwrap();
        let (period, stale_after) = (self.period(), self.start.stale_after);
        let left_out = u32::from(gap * 4 < period * 3);
        let gap = gap + period * left_out;
        // An input that may be silent for no longer than a period has a new reading in each frame.
        let limits = { last.readings.iter() }
            .filter(|_| stale_after > period)
            .map(|came| stale_after - last.at.duration_since(*came).unwrap());
        let limit = limits.chain([period * 5 / 4]).min().unwrap();
        let is_known = match stop.first_instant {
            Ok(_) => last.is_trusted && stop.is_trusted,
            Err(_) => stop.paused == 0.0,
        };
        if !is_known || gap > limit {
            return (false, 0);
        }
        let is_in_time = gap + self.part(stop.late_by) <= limit;
        let is_read = stop.first_with_readings <= left_out;
        (is_in_time && is_read, left_out)
    }

    /// Runs the first frames after `stop`, up to the one that has readings.
    fn comes_back(&mut self, stop: &Stop, readings: &[Value]) -> Result<bool, TestCaseError> {
        let last = self.last.clone();
        let known = last.map(|last| self.goes_on(stop, &last));
        let (goes_on, left_out) = known.unwrap_or_default();
        let late_by = self.part(stop.late_by);
        for number in 0.. {
            let is_read = number >= stop.first_with_readings;
            let frame = self.frame(late_by, |input| is_read.then(|| readings[input].clone()));
            prop_assert_eq!(frame.is_none(), number < left_out, "{:?}", frame);
            let Some(frame) = frame else { continue };
            prop_assert_eq!(frame.outputs.is_empty(), !is_read, "{:?}", frame);
            if is_read {
                let is_restored = frame.run.cause == RunStart::Restored;
                prop_assert_eq!(is_restored, goes_on, "{:?}", frame);
                self.holds(&frame)?;
                break;
            }
        }
        Ok(goes_on)
    }
}

fn part_of(period: Duration, part: f64) -> Duration {
    Duration::from_micros((period.as_micros() as f64 * part) as u64)
}

/// Holds `test` against so many cases. It panics with the smallest one that fails.
fn check<S: Strategy>(
    cases: u32,
    strategy: &S,
    test: impl Fn(S::Value) -> Result<(), TestCaseError>,
) {
    let config = ProptestConfig {
        cases,
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    let result = TestRunner::new(config).run(strategy, test);
    result.unwrap_or_else(|failure| panic!("{failure}"));
}

/// A run goes on over a stop exactly when nothing was missed. It says what one engine says that was told all of its readings
/// in a row, over however many stops, and has its state at the end.
#[test]
fn each_run_over_many_stops_is_that_of_one_engine_and_goes_on_exactly_when_nothing_was_missed() {
    let rules = RULES.map(rule);
    let scenarios = rules.each_ref().map(|rule| scenarios(rule).concat());
    // How many stops a rule went on after, after how many it did not, and how many frames with a fault came in runs that had
    // gone on. The twins have some of those for each rule.
    let seen = [const { Cell::new(0_u32) }; 3];
    let stale_after = select(vec![1.0, 1.5, 3.0]);
    let histories = (0..rules.len(), stale_after, before(), vec(event(), 1..25));
    check(100, &histories, |(which, stale_after, before, events)| {
        let stale_after = part_of(period_of(&rules[which]), stale_after);
        let mut it = Watched::new(&rules[which], stale_after, before);
        let mut frames = scenarios[which].iter().cycle();
        for event in &events {
            let (count, silent, late_by) = match event {
                Event::Frames(from, count) => {
                    let from = from.index(scenarios[which].len());
                    frames = scenarios[which].iter().cycle();
                    frames.nth(from);
                    (*count, None, Duration::ZERO)
                }
                Event::Silence(input, count) => {
                    (*count, Some(input.index(it.readings.len())), Duration::ZERO)
                }
                Event::HeldUp(quarters) => (1, None, it.period() / 4 * *quarters),
                Event::Stop(stop) => {
                    it = it.stopped(stop);
                    let goes_on = it.comes_back(stop, frames.next().unwrap())?;
                    seen[usize::from(!goes_on)].update(|count| count + 1);
                    continue;
                }
            };
            for values in frames.by_ref().take(count as usize) {
                let new = |input: usize| (Some(input) != silent).then(|| values[input].clone());
                let frame = it.frame(late_by, new).unwrap();
                it.holds(&frame)?;
                if frame.run.cause == RunStart::Restored && frame.answer == Answer::Fault {
                    seen[2].update(|count| count + 1);
                }
            }
        }
        if it.last.is_some() {
            let state = it.never_stopped.engine.state_snapshot().unwrap();
            prop_assert!(it.start.state() == state.into_bytes());
        }
        Ok(())
    });
    // About 200, 280 and 1,650. The last lies anywhere between 900 and 2,400.
    let seen = seen.map(Cell::into_inner);
    assert!(seen.iter().all(|count| *count > 50), "{seen:?}");
}

/// AHU-0039, whose command and status are read at times of their own. It has no answer from the model.
#[test]
fn whenever_a_rule_goes_on_after_a_stop_each_two_readings_of_an_input_are_no_further_apart_than_it_may_be_silent()
 {
    let rule = rule(RULES[0]);
    let seen = [const { Cell::new(0_u32) }; 2];
    // Often the longest silence over the stop, give or take a few microseconds.
    let stale_after = prop_oneof![4 => (-3..4_i32).prop_map(Err), 1 => (1.01..3.0).prop_map(Ok)];
    let silent = prop::array::uniform2(0..3_u32);
    let cases = (stale_after, silent, before(), before(), stop());
    check(400, &cases, |(stale_after, silent, before, then, stop)| {
        let period = period_of(&rule);
        let stale_after = stale_after.unwrap_or_else(|more: i32| {
            let ages = [0, 1].map(|input| silent[input] * 100 + before[input]);
            let gap = stop.first_instant.map_or_else(f64::from, |first| {
                first + if first < 0.75 { 1.0 } else { 0.0 }
            });
            let silence = f64::from(ages[0].max(ages[1])) / 100.0 + gap + stop.late_by;
            silence.max(1.01) + f64::from(more) / period.as_micros() as f64
        });
        let mut it = Watched::new(&rule, part_of(period, stale_after), before);
        for number in 0..4 {
            // Neither has a new reading in its last frames.
            let new = |input: usize| (number + silent[input] < 4).then_some(Value::Boolean(true));
            it.frame(Duration::ZERO, new);
        }
        let used = it.readings.clone();
        it = it.stopped(&stop);
        it.before = then;
        let late_by = it.part(stop.late_by);
        let frame = (0..3).find_map(|_| it.frame(late_by, |_| Some(Value::Boolean(true))));
        let goes_on = frame.unwrap().run.cause == RunStart::Restored;
        seen[usize::from(!goes_on)].update(|count| count + 1);
        for (before, after) in used.iter().zip(&it.readings).filter(|_| goes_on) {
            let [before, after] = [before, after].map(|it| it.as_ref().unwrap().1);
            let apart = after.duration_since(before).unwrap();
            prop_assert!(apart <= it.start.stale_after, "{:?}", apart);
        }
        Ok(())
    });
    // About 130 and 270.
    let seen = seen.map(Cell::into_inner);
    assert!(seen.iter().all(|count| *count > 50), "{seen:?}");
}
