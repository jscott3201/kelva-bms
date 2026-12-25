//! What an instance leaves at an orderly stop: the state that it would go on from, or the reason why there is none.

mod model;

use std::num::NonZeroUsize;

use kelva_base::clock::BootId;
use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::store::MOST_BYTES;
use kelva_base::supervision::Heartbeat;

use super::*;
use crate::gap::Mark;
use crate::scan::ScanPool;
use crate::sink::frame_queue;
use crate::snapshot::{Checked, InstanceName, ThisStart};
use crate::tests::made_up_rule::{other_point, point};

const SECOND: Duration = Duration::from_secs(1);

/// The start of the node with this number.
fn node(number: u64) -> ThisStart {
    ThisStart {
        number,
        boot: BootId::new("boot-1").unwrap(),
        build: "0.1.0".to_owned(),
    }
}

/// What the next start gets of the instance when it is captured now.
pub(super) fn captured(instance: &Instance, table: &Table) -> Result<Checked, NotCaptured> {
    let snapshot = instance.capture(&node(1), || table.now())?;
    let offset = instance.program.run.offset;
    let name = InstanceName::with(&instance.rule, instance.equipment, offset);
    Ok(snapshot.passes(&name, &node(2)).unwrap())
}

#[track_caller]
fn leaves_nothing(instance: &Instance, table: &Table, why: NotCaptured) {
    assert_eq!(captured(instance, table).err(), Some(why));
}

#[track_caller]
fn has_the_mark(instance: &Instance, table: &Table, reading: trust::Reading) {
    let mark = Mark::of(&node(1).boot, reading);
    let captured = captured(instance, table).unwrap();
    assert_eq!(captured.last_frame().mark, mark);
}

/// Waits a period, and runs the frame that is due then.
fn next(instance: &mut Instance, table: &Table, x: f64) -> Frame {
    table.clock.advance(PERIOD);
    frame(instance, table, x)
}

/// An instance after this many frames, each on time. The next one is due in a period.
pub(super) fn after(table: &Table, frames: u64) -> Instance {
    let mut instance = start(table);
    frame(&mut instance, table, HIGH);
    for _ in 1..frames {
        next(&mut instance, table, HIGH);
    }
    instance
}

/// It is stopped at every frame in turn. The other goes on, and the state goes into a new engine, which is told the same
/// from then on.
#[test]
fn an_engine_that_goes_on_from_the_state_answers_as_the_one_that_never_stopped() {
    let values = |number: u64| if number % 7 == 5 { 100.0 } else { HIGH };
    for stopped_at in 1..8 {
        let table = Table::new();
        let mut instance = after(&table, stopped_at);
        let snapshot = captured(&instance, &table).unwrap();
        assert_eq!(snapshot.frame_number(), stopped_at - 1);
        assert_eq!(snapshot.engine_time(), SECOND * 5 * (stopped_at as u32 - 1));

        let mut restored = instance.rule.program.restore(snapshot).unwrap();
        for number in stopped_at..stopped_at + 12 {
            let never_stopped = next(&mut instance, &table, values(number));
            assert_eq!(never_stopped.number, number);
            let (time, x) = ((number * 5) as f64, oce_api::Value::Real(values(number)));
            let Made { engine, slots } = &mut restored;
            let accepted = engine.execute_slots(slots, time, &[x]).unwrap();
            let outputs = instance.rule.program.outputs.iter().zip(accepted.outputs());
            for (port, output) in outputs {
                match (output, never_stopped.output(&port.name).unwrap()) {
                    (oce_api::Value::Real(is), Value::Number(was)) => {
                        assert_eq!(is.to_bits(), was.to_bits());
                    }
                    (oce_api::Value::Boolean(is), Value::Boolean(was)) => assert_eq!(is, was),
                    other => panic!("{other:?}"),
                }
            }
        }
        let bytes = restored.engine.state_snapshot().unwrap().into_bytes();
        assert_eq!(captured(&instance, &table).unwrap().state, bytes);
    }
}

#[test]
fn an_instance_that_waits_for_its_engine_or_its_inputs_or_is_held_or_parked_leaves_nothing() {
    let (table, book) = (Table::new(), OrderBook::default());
    let mut instance = start_in(&book, &table);
    leaves_nothing(&instance, &table, NotCaptured::NotRunning);
    frame(&mut instance, &table, HIGH);
    assert_eq!(instance.state(), InstanceState::Loading);
    leaves_nothing(&instance, &table, NotCaptured::NotRunning);

    // The engine is there, and has nothing to run.
    let table = Table::new();
    let mut instance = start(&table);
    leaves_nothing(&instance, &table, NotCaptured::NotRunning);
    instance.step(|| table.reads(), &table.latest).unwrap();
    assert_eq!(instance.state(), InstanceState::Warming);
    leaves_nothing(&instance, &table, NotCaptured::NotRunning);

    let table = Table::new();
    let mut instance = after(&table, 3);
    assert!(captured(&instance, &table).is_ok());
    next(&mut instance, &table, f64::NAN);
    assert_eq!(instance.state(), InstanceState::Holding);
    leaves_nothing(&instance, &table, NotCaptured::NotRunning);

    let table = Table::new();
    let mut instance = after(&table, 3);
    instance.park(Parked::Panicked);
    leaves_nothing(&instance, &table, NotCaptured::NotRunning);
}

/// It has had no engine at all, and its frames do not change that.
#[test]
fn an_instance_that_is_parked_from_its_start_leaves_nothing_before_and_after_its_frames() {
    let (table, book) = (Table::new(), OrderBook::default());
    let equipment = EquipmentId::mint(std::time::UNIX_EPOCH, [1; 10]).unwrap();
    let (now, losses) = (table.now(), &table.losses);
    let mut instance = Instance::start_parked(table.bound(), equipment, now, &book, losses);
    leaves_nothing(&instance, &table, NotCaptured::NotRunning);
    for _ in 0..3 {
        let parked = NotRunning::Parked(Parked::ProgramUnreadable);
        let parked = Answer::NotEvaluated(NotEvaluated::NotRunning(parked));
        assert_eq!(next(&mut instance, &table, HIGH).answer, parked);
        // Not even an engine that somebody makes for the book reaches it.
        book.work_off();
        leaves_nothing(&instance, &table, NotCaptured::NotRunning);
    }
}

/// The engine is as it was before that frame. But the next one would find an instant without a frame.
#[test]
fn a_frame_that_the_engine_refused_leaves_nothing_although_the_engine_is_still_there() {
    let is_refused = |it: &Frame| {
        matches!(
            it.answer,
            Answer::NotEvaluated(NotEvaluated::EngineRefused(_))
        )
    };
    let table = Table::new();
    let mut instance = after(&table, 3);
    assert!(is_refused(&next(&mut instance, &table, 0.0)));
    assert!(instance.program.engine.is_some());
    leaves_nothing(&instance, &table, NotCaptured::NotRunning);
    next(&mut instance, &table, HIGH);
    assert_eq!(captured(&instance, &table).unwrap().frame_number(), 0);

    // The same in the first frame of a run: nothing is left of the last frame of the run before it.
    table.clock.advance(PERIOD);
    assert!(is_refused(&next(&mut instance, &table, 0.0)));
    leaves_nothing(&instance, &table, NotCaptured::NoFrame);
}

#[test]
fn a_late_last_frame_leaves_nothing_and_the_next_one_on_time_does() {
    let (quarter, nano) = (PERIOD / 4, Duration::from_nanos(1));
    let table = Table::new();
    let mut instance = after(&table, 3);
    // The latest that is on time, and then the first that is late.
    table.clock.advance(quarter);
    next(&mut instance, &table, HIGH);
    assert_eq!(captured(&instance, &table).unwrap().frame_number(), 3);
    table.clock.advance(nano);
    next(&mut instance, &table, HIGH);
    leaves_nothing(&instance, &table, NotCaptured::LastFrameLate);
    table.clock.advance(PERIOD - quarter - nano);
    frame(&mut instance, &table, HIGH);
    assert_eq!(captured(&instance, &table).unwrap().frame_number(), 0);
}

#[test]
fn a_loss_that_it_has_not_heard_of_yet_leaves_nothing_when_it_concerns_the_instance() {
    for (lapsed, concerns) in [
        (vec![], true),
        (vec![other_point(), point()], true),
        (vec![other_point()], false),
    ] {
        let table = Table::new();
        let mut instance = after(&table, 3);
        match &lapsed[..] {
            [] => table.lose_an_hour(),
            lapsed => table.losses.lapsed(lapsed.iter().copied()),
        }
        // Asking takes nothing, so the next frame hears of it.
        for _ in 0..2 {
            let expected = concerns.then_some(NotCaptured::LossToHear);
            assert_eq!(captured(&instance, &table).err(), expected);
        }
        let number = if concerns { 0 } else { 3 };
        assert_eq!(next(&mut instance, &table, HIGH).number, number);
        // It was heard, and is not in the way any more.
        assert_eq!(captured(&instance, &table).unwrap().frame_number(), number);
    }
}

#[test]
fn a_panic_in_a_capture_costs_the_state_of_that_instance_alone() {
    let table = Table::new();
    let (one, other) = (after(&table, 1), after(&table, 1));
    one.rule.program.faults.panic_at(&[Place::Capture]);
    leaves_nothing(&one, &table, NotCaptured::Panicked);
    assert!(captured(&other, &table).is_ok());
}

/// The build of the node stands in for a state that is long: no engine of the library has one like that.
#[test]
fn a_state_that_no_change_of_the_store_can_hold_is_not_captured() {
    let table = Table::new();
    let instance = after(&table, 1);
    let with_build = |length| {
        let mut start = node(1);
        start.build = "x".repeat(length);
        instance.capture(&start, || table.now())
    };
    let rest = with_build(0).unwrap().bytes();
    let longest = with_build(MOST_BYTES - rest).unwrap();
    assert_eq!(longest.bytes(), MOST_BYTES);
    let too_long = with_build(MOST_BYTES - rest + 1).unwrap_err();
    assert_eq!(too_long, NotCaptured::TooLong(MOST_BYTES + 1));
    let says = "4194305 bytes are too many to store at once";
    assert_eq!(too_long.to_string(), says);
}

/// It was restored, and the node stops again before a frame. The snapshot that it came from is spent, and it has no time
/// of a frame of its own.
#[test]
fn a_restored_engine_that_has_run_no_frame_leaves_nothing() {
    let table = Table::new();
    let mut instance = after(&table, 3);
    let restored = instance
        .rule
        .program
        .restore(captured(&instance, &table).unwrap());
    instance.program.engine = Some(restored.unwrap());
    leaves_nothing(&instance, &table, NotCaptured::NoFrame);
}

/// An instance that ordered its engine with the state of another one after three frames.
fn orders_with_a_state(book: &OrderBook, table: &Table) -> Instance {
    let state = captured(&after(table, 3), table).unwrap();
    let mut instance = start_in(book, table);
    instance.ticket = Some(instance.orders.order_with(Some(state)));
    instance
}

/// One that comes back with that state, a period after the frame that left it.
fn comes_back(book: &OrderBook, table: &Table) -> Instance {
    let snapshot = Ok(captured(&after(table, 3), table).unwrap());
    table.clock.advance(PERIOD);
    let boot = node(2).boot;
    let (rule, now, losses) = (table.bound(), table.reads(), &table.losses);
    let offset = Offset::due_at(now.moment.monotonic(), rule.grid.period());
    let found = Found { snapshot, boot };
    let equipment = EquipmentId::mint(std::time::UNIX_EPOCH, [1; 10]).unwrap();
    Instance::start_with_state(rule, equipment, offset, found, now, book, losses)
}

/// Nobody has held its state against the clocks.
#[test]
fn a_restored_engine_that_the_instance_did_not_ask_for_never_runs() {
    let (book, table) = (OrderBook::default(), Table::new());
    let mut instance = orders_with_a_state(&book, &table);
    book.work_off();
    let first = frame(&mut instance, &table, HIGH);
    let second = next(&mut instance, &table, HIGH);
    assert_eq!([&first, &second].map(told), [0.0, 5.0]);
    assert_eq!(first.run.cause, RunStart::Load);
}

/// Each row: what goes wrong with the engine for the state and with the fresh one, and what the log says after the refusal.
#[test]
fn why_an_engine_did_not_take_a_state_is_in_the_log_once_whatever_comes_of_the_fresh_one() {
    type Wrong = fn(&crate::tests::faults::Faults);
    let rows: [(Wrong, Option<&str>); 3] = [
        (|faults| faults.refuse_engines(1), None),
        (|faults| faults.refuse_engines(2), Some("is parked")),
        (
            |faults| faults.panic_at(&[Place::Make; 2]),
            Some("has panicked"),
        ),
    ];
    for (goes_wrong, after) in rows {
        let (book, table, log) = (OrderBook::default(), Table::new(), Log::new());
        let mut instance = comes_back(&book, &table);
        goes_wrong(&instance.rule.program.faults);
        book.work_off();
        for _ in 0..2 {
            next(&mut instance, &table, HIGH);
        }
        let lines = log.lines();
        assert_eq!(lines.len(), 1 + after.iter().count(), "{lines:?}");
        assert!(lines[0].contains("its stored state rule=\"MADE-UP\" why="));
        assert!(after.is_none_or(|it| lines[1].contains(it)), "{lines:?}");
    }
}

/// The thread is held up between its look at the clock and the copy of the inputs, and once more before it stops.
#[test]
fn the_mark_is_the_first_reading_of_the_last_frame_with_the_trust_of_that_moment() {
    let table = Table::new();
    let mut instance = after(&table, 2);
    table.clock.advance(PERIOD);
    let first = table.reads();
    held_up(&mut instance, &table, HIGH, SECOND).unwrap();
    table.trust.set(SimulatedTrust::untrusted().trust().now());
    table.clock.advance(SECOND);
    assert!(first.is_trusted);
    has_the_mark(&instance, &table, first);

    table.clock.advance(PERIOD - SECOND * 2);
    let first = table.reads();
    frame(&mut instance, &table, HIGH);
    assert!(!first.is_trusted);
    has_the_mark(&instance, &table, first);
}

/// Both clocks are read at the capture for that alone.
#[test]
fn a_clock_that_was_set_back_after_the_last_frame_is_not_trusted() {
    let table = Table::new();
    let mut instance = after(&table, 2);
    let trusted = table.reads();
    let mut not_trusted = trusted;
    not_trusted.is_trusted = false;
    table.clock.advance(SECOND * 3);
    let civil = table.now().civil();
    table.clock.set_civil(civil - SECOND * 3);
    has_the_mark(&instance, &table, not_trusted);
    table.clock.set_civil(civil + SECOND * 3600);
    has_the_mark(&instance, &table, trusted);
    // The next frame reads the clock as it is by then.
    table.clock.set_civil(civil - SECOND * 3600);
    table.clock.advance(PERIOD - SECOND * 3);
    let reading = table.reads();
    frame(&mut instance, &table, HIGH);
    has_the_mark(&instance, &table, reading);
}

/// `x` goes stale after 15 s, and the rule runs every 5.
#[test]
fn the_silence_that_is_left_counts_from_the_last_frame_and_not_from_the_capture() {
    let table = Table::new();
    table.clock.advance(SECOND * 60);
    let mut instance = after(&table, 2);
    let left = |instance: &Instance| {
        let captured = captured(instance, &table).unwrap();
        captured.last_frame().silence_left
    };
    assert_eq!(left(&instance), Some(SECOND * 15));
    // The next two frames are on the same reading, and the thread is held up in each of them. The second comes 1 s after
    // its instant, which is still on time, and the age is that at its first look at the clock.
    let a_bit = SECOND / 5;
    for wait in [PERIOD, PERIOD - a_bit + SECOND] {
        table.clock.advance(wait);
        let mut held_up_for = [a_bit, Duration::ZERO].into_iter();
        let now = || {
            let reading = table.reads();
            table.clock.advance(held_up_for.next().unwrap());
            reading
        };
        assert!(instance.step(now, &table.latest).unwrap().continuous);
    }
    table.clock.advance(SECOND * 3);
    assert_eq!(left(&instance), Some(SECOND * 4));

    // It has no age when it came after the frame had looked at the clock.
    let received = |instance: &mut Instance, at| {
        instance.readings[0].as_mut().unwrap().received = at;
    };
    received(&mut instance, table.now().monotonic());
    assert_eq!(left(&instance), Some(SECOND * 15));
    // No frame runs on a reading as old as this, or on none. Nothing is left then, which is not the same as no number.
    received(&mut instance, MonotonicTime::from_origin(Duration::ZERO));
    assert_eq!(left(&instance), Some(Duration::ZERO));
    instance.readings[0] = None;
    assert_eq!(left(&instance), Some(Duration::ZERO));
    instance.readings.clear();
    assert_eq!(left(&instance), Some(Duration::ZERO));
}

/// What the node gives to its scan threads is what ends up in the snapshot: the trust in the clock and the equipment.
#[test]
fn a_scan_thread_passes_the_trust_in_the_clock_on_and_the_next_start_knows_the_name() {
    for trust in [SimulatedTrust::trusted(), SimulatedTrust::untrusted()] {
        let table = Table::new();
        let (clock, trust, one) = (table.clock.clock(), trust.trust(), NonZeroUsize::MIN);
        let pool = ScanPool::start(one, &table.latest, &clock, &trust, Heartbeat::default);
        let mut pool = pool.unwrap();
        let equipment = EquipmentId::mint(std::time::UNIX_EPOCH, [3; 10]).unwrap();
        let instance = Instance::start_made(table.bound(), equipment, table.now());
        let until = { instance.next_due() }.checked_duration_since(table.now().monotonic());
        table.clock.advance(until.unwrap());
        table.take(HIGH, None);

        let (queue, frames) = frame_queue(one);
        let handle = pool.add(equipment, instance, queue).unwrap();
        frames.recv_timeout(SECOND * 30).unwrap();
        let instance = handle.take_back().unwrap().wait().unwrap();
        has_the_mark(&instance, &table, trust.read(&clock));
        let snapshot = instance.capture(&node(1), || table.now()).unwrap();
        let name = InstanceName::of(&table.bound(), equipment);
        assert!(snapshot.passes(&name, &node(2)).is_ok());
        assert_eq!(pool.stop(), Ok(()));
    }
}

/// Only what a person may have to look into has a line. The build of the node stands in for a state that is long.
#[test]
fn a_scan_thread_goes_on_from_any_capture_that_fails_and_tells_of_those_that_are_no_ordinary_ones()
{
    let (table, log) = (Table::new(), Log::new());
    let mut long = node(1);
    long.build = "x".repeat(MOST_BYTES);
    let instance = after(&table, 1);
    assert!(instance.captured(&node(1), || table.now()).is_some());
    let fresh = start(&table);
    assert_eq!(fresh.captured(&node(1), || table.now()), None);
    assert!(log.lines().is_empty(), "{:?}", log.lines());

    assert_eq!(instance.captured(&long, || table.now()), None);
    let no_clock = || panic!("a test wanted this panic");
    assert_eq!(instance.captured(&node(1), no_clock), None);
    let lines = log.lines();
    let ends = ["bytes are too many to store at once", "it panicked"];
    assert_eq!(lines.len(), ends.len(), "{lines:?}");
    for (line, end) in lines.iter().zip(ends) {
        let whose = format!("rule=\"MADE-UP\" equipment={}", instance.equipment);
        assert!(line.starts_with("ERROR") && line.contains(&whose), "{line}");
        assert!(line.ends_with(end), "{line}");
    }
}

#[test]
fn a_rule_that_would_have_started_fresh_in_any_case_is_an_ordinary_reason() {
    for (why, is_ordinary) in [
        (NotCaptured::NotRunning, true),
        (NotCaptured::NoFrame, true),
        (NotCaptured::LastFrameLate, true),
        (NotCaptured::LossToHear, true),
        (NotCaptured::TooLong(1), false),
        (NotCaptured::EngineRefused(String::new()), false),
        (NotCaptured::Panicked, false),
    ] {
        assert_eq!(why.is_ordinary(), is_ordinary, "{why}");
    }
}
