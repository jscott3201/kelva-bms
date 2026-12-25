//! What becomes of the state that an orderly stop left, in the start after it.

mod clocks;
mod given_up;

use kelva_base::clock::BootId;
use kelva_base::clock::trust::SimulatedTrust;

use super::captured::{after, captured};
use super::panics::LOADING;
use super::*;
use crate::restart::Decided;
use crate::rule::RestartClass;
use crate::tests::made_up_rule::{CARD, DESCRIPTIONS, binding, graph, load, start as at_the_start};

const SECOND: Duration = Duration::from_secs(1);

const RESTARTED: Answer = Answer::NotEvaluated(NotEvaluated::Restarted);

/// The run of the boot clock that every instance here is stopped in.
const BOOT: &str = "boot-1";

/// An instance that is stopped, and the table it ran on.
struct Stopped {
    table: Table,
    instance: Instance,
    binds: fn(&Table) -> BoundRule,
}

impl Stopped {
    /// The made-up rule after this many frames on time.
    fn after(frames: u64) -> Self {
        let table = Table::new();
        Self {
            instance: after(&table, frames),
            table,
            binds: Table::bound,
        }
    }

    /// Another rule after this many frames on time, each on a reading of its own.
    fn of(binds: fn(&Table) -> BoundRule, frames: u64) -> Self {
        let table = Table::new();
        let rule = binds(&table);
        let period = rule.grid.period().seconds();
        let mut instance = Instance::start_due(rule, table.now());
        for number in 0..frames {
            table
                .clock
                .advance(SECOND * u32::from(number > 0) * period as u32);
            frame(&mut instance, &table, HIGH);
        }
        Self {
            table,
            instance,
            binds,
        }
    }

    /// The made-up rule with frames every five minutes, after two of them.
    fn of_five_minutes() -> Self {
        Self::of(|table| table.bound_at(300), 2)
    }

    fn found(&self, boot: &str) -> Found {
        Found {
            snapshot: Ok(captured(&self.instance, &self.table).unwrap()),
            boot: BootId::new(boot).unwrap(),
        }
    }

    /// The process is back in the same run of the machine. It starts the rule a second before the first instant, which is
    /// this long after the last frame.
    fn back_after(self, gap: Duration) -> Back {
        self.back_after_all(gap, |_| {})
    }

    /// The same when something happens to the clocks in between.
    fn back_after_all(self, gap: Duration, happens: impl FnOnce(&Table)) -> Back {
        let found = self.found(BOOT);
        self.table.clock.advance(gap - SECOND);
        happens(&self.table);
        Back::start(self.table, self.binds, found, Some(self.instance))
    }

    /// The same after the machine started again. Its boot clock begins anew, and the first instant is this long after the
    /// last frame by the time of day.
    fn rebooted_after(self, gap: Duration) -> Back {
        self.rebooted_after_all(gap, |_| {})
    }

    fn rebooted_after_all(self, gap: Duration, happens: impl FnOnce(&Table)) -> Back {
        let table = Table::new();
        table
            .clock
            .set_civil(self.table.now().civil() + gap - SECOND);
        happens(&table);
        Back::start(table, self.binds, self.found("boot-2"), None)
    }
}

/// The instance in the start after that.
struct Back {
    table: Table,
    book: OrderBook,
    instance: Instance,
    /// The one that was stopped, on the same table. It can go on as if nobody had.
    never_stopped: Option<Instance>,
}

impl Back {
    /// The loader has not looked at the order yet.
    fn start(
        table: Table,
        binds: fn(&Table) -> BoundRule,
        found: Found,
        never_stopped: Option<Instance>,
    ) -> Self {
        let (book, rule, now) = (OrderBook::default(), binds(&table), table.reads());
        let first = now.moment.monotonic().saturating_add(SECOND);
        let offset = Offset::due_at(first, rule.grid.period());
        let equipment = EquipmentId::mint(at_the_start(), [1; 10]).unwrap();
        let losses = &table.losses;
        let instance =
            Instance::start_with_state(rule, equipment, offset, found, now, &book, losses);
        assert_eq!(instance.next_due(), first);
        Self {
            table,
            book,
            instance,
            never_stopped,
        }
    }

    /// The same once the loader has done the order.
    fn loaded(self) -> Self {
        self.book.work_off();
        self
    }

    fn wait_for_the_next(&self) {
        let due = self.instance.next_due();
        let wait = due.checked_duration_since(self.table.now().monotonic());
        self.table.clock.advance(wait.unwrap());
    }

    /// Waits for the next instant. Gives its frame, on a new reading of `x`, or `None` when it is left out.
    fn next_on(&mut self, x: f64) -> Option<Frame> {
        self.late_by(Duration::ZERO, x)
    }

    fn next(&mut self) -> Option<Frame> {
        self.next_on(HIGH)
    }

    /// The same when its thread is held up for this long before it has the inputs.
    fn late_by(&mut self, late_by: Duration, x: f64) -> Option<Frame> {
        self.wait_for_the_next();
        held_up(&mut self.instance, &self.table, x, late_by)
    }

    fn faults(&self) -> &crate::tests::faults::Faults {
        &self.instance.rule.program.faults
    }
}

/// Whether the frame had no value for its input, and no frame had one before.
fn warms(frame: &Frame) -> bool {
    let Answer::NotEvaluated(NotEvaluated::NotRunning(why)) = &frame.answer else {
        return false;
    };
    matches!(why, NotRunning::Warming { .. })
}

/// How a run began, the number of the frame in it, what the program was told, and what the start had decided.
#[track_caller]
fn says(frame: Option<Frame>) -> (RunStart, u64, f64, &'static str, Option<Duration>) {
    let frame = frame.unwrap();
    let Decided { code, gap } = frame.run.decided.unwrap();
    assert_eq!(frame.answer, RESTARTED);
    (frame.run.cause, frame.number, told(&frame), code, gap)
}

/// The program is told the same from then on, and says the same. Only the first frame has no answer.
#[test]
fn a_rule_that_missed_no_reading_goes_on_as_if_nobody_had_stopped_it() {
    let values = |number: u64| if number % 7 == 5 { 100.0 } else { HIGH };
    for stopped_after in 1..8 {
        let stopped = Stopped::after(stopped_after);
        let last_frame = stopped.instance.program.engine.as_ref().unwrap();
        let last_frame = last_frame.engine.last_frame_time().unwrap();
        let mut back = stopped.back_after(PERIOD).loaded();
        for number in 0..12 {
            let x = values(stopped_after + number);
            let is = back.next_on(x).unwrap();
            let never_stopped = back.never_stopped.as_mut().unwrap();
            let was = never_stopped.step(|| back.table.reads(), &back.table.latest);
            let was = was.unwrap();

            assert_eq!(is.outputs, was.outputs);
            assert_eq!(is.engine_time, was.engine_time);
            assert_eq!((is.due, is.skipped), (was.due, 0));
            // One run, whose first frame is the first after the restart.
            assert_eq!((is.run.number, is.run.cause), (1, RunStart::Restored));
            assert_eq!(
                (is.number, is.run.origin),
                (number, back.instance.first_due)
            );
            let decided = is.run.decided.unwrap();
            assert_eq!((decided.code, decided.gap), ("restored", Some(PERIOD)));
            if number == 0 {
                assert_eq!(told(&is).to_bits(), (last_frame + 5.0).to_bits());
                assert_eq!((is.answer, is.continuous), (RESTARTED, false));
            } else {
                assert_eq!((is.answer, is.continuous), (was.answer, true));
            }
        }
        let [is, was] = [&back.instance, back.never_stopped.as_ref().unwrap()];
        let [is, was] = [is, was].map(|it| captured(it, &back.table).unwrap());
        assert_eq!(is.engine_time(), was.engine_time());
        assert_eq!(is.state, was.state);
    }
}

/// Once a minute, for what lasts half an hour.
fn half_an_hour(table: &Table) -> BoundRule {
    let longer = |text: &str| text.replace("15.0", "1800.0");
    let graph = serde_json::from_str(&longer(&graph().to_string())).unwrap();
    let vectors = r#"{"clock": {"step_s": 60}}"#;
    let rule = load(&graph, vectors, &longer(CARD), DESCRIPTIONS).unwrap();
    rule.bind([binding()], &table.latest).unwrap()
}

#[test]
fn a_fault_that_has_lasted_ten_of_its_thirty_minutes_at_a_stop_is_told_after_twenty_more() {
    let minute = SECOND * 60;
    // The process starts again 20 seconds after the stop, and the next instant is still that of the running rule.
    let mut back = Stopped::of(half_an_hour, 11)
        .back_after_all(minute, |_| {})
        .loaded();
    let answers: Vec<_> = (0..21).map(|_| back.next().unwrap().answer).collect();
    assert_eq!(answers[..19], [const { RESTARTED }; 19]);
    assert_eq!(answers[19..], [Answer::Fault, Answer::Fault]);

    // Two hours later nobody knows what was in between.
    let away = minute * 120;
    let mut back = Stopped::of(half_an_hour, 11).rebooted_after(away).loaded();
    let fresh = (RunStart::Load, 0, 0.0, "gap_too_long", Some(away));
    assert_eq!(says(back.next()), fresh);
    let answers: Vec<_> = (1..32).map(|_| back.next().unwrap().answer).collect();
    assert_eq!(answers[..29], [const { RESTARTED }; 29]);
    assert_eq!(answers[29..], [Answer::Fault, Answer::Fault]);
}

/// After the machine started again the first instant can be any time after the last frame. Each row: that time, how late
/// its frame runs, how many instants are left out, and the gap that the start says, or that it is too long.
#[test]
fn a_rule_goes_on_at_the_one_instant_near_a_period_after_its_last_frame_and_starts_fresh_at_the_first()
 {
    let millis = Duration::from_millis;
    let (none, nano) = (Duration::ZERO, Duration::from_nanos(1));
    for (first, late_by, left_out, gap) in [
        (millis(1_000), none, 1, Ok(millis(301_000))),
        (millis(40_000), none, 1, Ok(millis(340_000))),
        (millis(74_999), none, 1, Ok(millis(374_999))),
        (millis(75_000), none, 1, Ok(millis(375_000))),
        (millis(75_001), none, 0, Err(millis(375_001))),
        (millis(100_000), none, 0, Err(millis(400_000))),
        (millis(200_000), none, 0, Err(millis(500_000))),
        // The moment is late enough. The instant is not.
        (millis(200_000), millis(30_000), 0, Err(millis(500_000))),
        (millis(224_999), none, 0, Err(millis(524_999))),
        (millis(225_000), none, 0, Ok(millis(225_000))),
        (millis(225_000), millis(75_000), 0, Ok(millis(300_000))),
        (millis(230_000), none, 0, Ok(millis(230_000))),
        (millis(300_000), none, 0, Ok(millis(300_000))),
        (millis(375_000), none, 0, Ok(millis(375_000))),
        (millis(375_000), nano, 0, Err(millis(375_000) + nano)),
        (millis(375_001), none, 0, Err(millis(375_001))),
        (millis(645_000), none, 0, Err(millis(645_000))),
    ] {
        let mut back = Stopped::of_five_minutes().rebooted_after(first).loaded();
        for _ in 0..left_out {
            assert!(back.next().is_none(), "{first:?}");
            // It says nowhere that the instant has passed.
            assert_eq!(back.instance.state(), InstanceState::Warming);
            assert!(back.instance.values.is_empty());
            assert!(captured(&back.instance, &back.table).is_err());
        }
        let due = back.instance.next_due();
        let frame = back.late_by(late_by, HIGH).unwrap();
        assert_eq!((frame.due, frame.skipped), (due, 0), "{first:?}");
        assert_eq!((frame.run.origin, frame.run.number), (due, 1), "{first:?}");
        let expected = match gap {
            // The last frame was at 300 seconds.
            Ok(gap) => (RunStart::Restored, 0, 600.0, "restored", Some(gap)),
            Err(gap) => (RunStart::Load, 0, 0.0, "gap_too_long", Some(gap)),
        };
        assert_eq!(says(Some(frame)), expected, "{first:?}, {late_by:?}");
        // Whatever it was, the rule runs on.
        let next = back.next().unwrap();
        assert_eq!((next.number, next.continuous), (1, true), "{first:?}");
    }
}

#[test]
fn an_instant_that_is_left_out_counts_as_missed_neither_when_the_thread_looks_too_late_for_it() {
    let mut back = Stopped::of_five_minutes()
        .rebooted_after(SECOND * 40)
        .loaded();
    back.table.clock.advance(SECOND * 301);
    let frame = frame(&mut back.instance, &back.table, HIGH);
    assert_eq!((frame.skipped, frame.number), (0, 0));
    assert_eq!(frame.run.cause, RunStart::Restored);
}

#[test]
fn an_instant_that_comes_too_soon_is_left_out_while_the_loader_works_too() {
    let soon = || Stopped::of_five_minutes().rebooted_after(SECOND * 40);
    let mut back = soon();
    assert!(back.next().is_none());
    assert_eq!(back.instance.state(), InstanceState::Loading);
    back.book.work_off();
    let restored = (RunStart::Restored, 0, 600.0, "restored", Some(SECOND * 340));
    assert_eq!(says(back.next()), restored);

    // The engine comes too late for the one instant that could have had it.
    let mut back = soon();
    assert!(back.next().is_none());
    assert_eq!(back.next().unwrap().answer, LOADING);
    back.book.work_off();
    let (cause, number, time, code, gap) = says(back.next());
    assert_eq!((cause, number, time), (RunStart::Load, 0, 0.0));
    assert_eq!((code, gap), ("gap_too_long", Some(SECOND * 640)));
}

/// The first instant comes 40 seconds after the last frame. An input can be missing there without any harm.
#[test]
fn the_state_waits_for_an_input_and_is_given_up_when_that_is_not_there_at_the_one_instant() {
    let nothing = f64::NAN;
    let mut back = Stopped::of_five_minutes()
        .rebooted_after(SECOND * 40)
        .loaded();
    assert!(back.next_on(nothing).is_none());
    let restored = (RunStart::Restored, 0, 600.0, "restored", Some(SECOND * 340));
    assert_eq!(says(back.next()), restored);

    let mut back = Stopped::of_five_minutes()
        .rebooted_after(SECOND * 40)
        .loaded();
    assert!(back.next_on(nothing).is_none());
    for number in 0..2 {
        let held = back.next_on(nothing).unwrap();
        assert!(warms(&held));
        // It says nothing yet, because nothing is final before a frame is accepted.
        assert_eq!((held.number, held.run.decided), (number, None));
        assert_eq!(back.instance.state(), InstanceState::Warming);
    }
    let fresh = (
        RunStart::InputsBack,
        0,
        0.0,
        "gap_too_long",
        Some(SECOND * 940),
    );
    assert_eq!(says(back.next()), fresh);
}

/// It has the time that it really ran at, and no run goes on from it.
#[test]
fn a_restored_frame_that_is_late_is_the_only_one_of_its_run() {
    let late_by = SECOND * 76;
    let mut back = Stopped::of_five_minutes()
        .rebooted_after(SECOND * 230)
        .loaded();
    let late = back.late_by(late_by, HIGH);
    assert_eq!(late.as_ref().unwrap().engine_time, SECOND * 676);
    let gap = Some(SECOND * 306);
    assert_eq!(says(late), (RunStart::Restored, 0, 676.0, "restored", gap));
    let next = back.next().unwrap();
    assert_eq!((next.run.number, next.run.cause), (2, RunStart::FrameLate));
    assert_eq!((next.number, told(&next), next.run.decided), (0, 0.0, None));
}

/// Each row: the age of the reading at the last frame, how long the next frame is away, and whether the rule goes on.
/// The reading may be 15 seconds old, and the rule runs every 5.
#[test]
fn an_input_that_was_silent_before_the_stop_leaves_less_time_for_the_gap() {
    for (age, gap, goes_on) in [(14, 5, false), (10, 5, true), (10, 6, false), (9, 6, true)] {
        let mut stopped = Stopped::after(1);
        for second in 1..=15 {
            stopped.table.clock.advance(SECOND);
            if second == 15 - age {
                stopped.table.take(HIGH, None);
            }
            let (table, instance) = (&stopped.table, &mut stopped.instance);
            instance.step(|| table.reads(), &table.latest);
        }
        let gap = SECOND * gap;
        let (cause, _, _, code, says_gap) = says(stopped.back_after(gap).loaded().next());
        let expected = if goes_on {
            (RunStart::Restored, "restored")
        } else {
            (RunStart::Load, "gap_too_long")
        };
        assert_eq!((cause, code), expected, "{age}, {gap:?}");
        assert_eq!(says_gap, Some(gap));
    }
}

/// Nothing of it is on disk, so the start after that finds the snapshot of an older stop.
#[test]
fn a_rule_that_is_stopped_before_its_first_accepted_frame_leaves_no_state() {
    let mut back = Stopped::of_five_minutes().rebooted_after(SECOND * 40);
    let leaves = |it: &Back| captured(&it.instance, &it.table).is_ok();
    assert!(!leaves(&back));
    back.book.work_off();
    assert!(!leaves(&back));
    // The engine waits in the instance now.
    assert!(back.next().is_none());
    assert!(!leaves(&back));
    back.next().unwrap();
    assert!(leaves(&back));
}
