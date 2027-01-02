//! Where the first frame of an instance is, and that nothing moves the ones after it.

use std::time::UNIX_EPOCH;

use kelva_points::point::{Accepts, Point};
use kelva_points::table::Intake;
use kelva_points::text::FieldText;

use super::*;
use crate::binding::InputBinding;
use crate::rule::FaultRule;
use crate::tests::made_up_rule::{
    CARD, DESCRIPTIONS, TEMPERATURE, VECTORS, binding, graph, load, rule,
};

const NANO: Duration = Duration::from_nanos(1);

fn equipment(number: u8) -> EquipmentId {
    EquipmentId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// The offset of the made-up rule on this equipment.
fn offset(number: u8) -> Offset {
    Offset::of("MADE-UP", equipment(number), rule().period())
}

/// Starts the made-up rule on equipment 1 as a node does.
fn start_at_its_offset(table: &Table) -> Instance {
    Instance::start_made(table.bound(), equipment(1), table.now())
}

/// Lets the time pass until the next frame of `instance` is due.
fn until_due(instance: &Instance, table: &Table) {
    let wait = instance.next_due();
    let wait = wait.checked_duration_since(table.now().monotonic());
    table.clock.advance(wait.unwrap());
}

/// How far into a period of the boot clock the frame was due.
fn into_period(frame: &Frame) -> Duration {
    let nanos = frame.due.since_origin().as_nanos() % PERIOD.as_nanos();
    Duration::from_nanos(u64::try_from(nanos).unwrap())
}

#[test]
fn nothing_runs_before_the_first_instant_and_the_programs_time_is_zero_there() {
    let table = Table::new();
    let offset = offset(1);
    assert!(offset.as_duration() > NANO);
    let mut instance = start_at_its_offset(&table);
    let first = MonotonicTime::from_origin(offset.as_duration());
    assert_eq!(instance.next_due(), first);

    table.take(HIGH, None);
    assert_eq!(instance.step(|| table.reads(), &table.latest), None);
    table.clock.advance(offset.as_duration() - NANO);
    assert_eq!(instance.step(|| table.reads(), &table.latest), None);
    table.clock.advance(NANO);
    for number in 0..4_u32 {
        let frame = frame(&mut instance, &table, HIGH);
        assert_eq!(told(&frame).to_bits(), f64::from(number * 5).to_bits());
        assert_eq!(frame.engine_time, PERIOD * number);
        assert_eq!((frame.number, frame.skipped), (u64::from(number), 0));
        assert_eq!((frame.run.number, frame.run.cause), (1, RunStart::Load));
        assert_eq!((frame.run.origin, frame.run.offset), (first, offset));
        assert_eq!(frame.due, first.saturating_add(PERIOD * number));
        table.clock.advance(PERIOD);
    }
}

/// A restart of the node and an instance that is taken back and added again are such starts, and so is one after a
/// restart of the machine, whose clock begins again.
#[test]
fn whenever_it_starts_an_instance_runs_at_the_same_place_in_its_period() {
    let ms = Duration::from_millis;
    for starts_after in [
        ms(0),
        NANO,
        ms(1_000),
        ms(2_300),
        ms(4_999),
        ms(61_200_000) + NANO,
    ] {
        let table = Table::new();
        table.clock.advance(starts_after);
        let started = table.now().monotonic();
        let mut instance = start_at_its_offset(&table);
        until_due(&instance, &table);
        let first = frame(&mut instance, &table, HIGH);
        assert!(first.due.checked_duration_since(started).unwrap() < PERIOD);
        assert_eq!(into_period(&first), offset(1).as_duration());
        assert_eq!((first.number, first.engine_time), (0, Duration::ZERO));
    }
}

#[test]
fn another_revision_of_the_program_and_other_points_keep_the_place_and_other_equipment_has_its_own()
{
    let table = Table::new();
    let bind = |rule: &FaultRule| rule.bind([binding()], &table.latest).unwrap();
    let mut graph = graph().to_string();
    let first = rule();
    graph = graph.replace("0.1", "0.2");
    let card = CARD.replace("0.1", "0.2");
    let graph = serde_json::from_str(&graph).unwrap();
    let next = load(&graph, VECTORS, &card, DESCRIPTIONS).unwrap();
    assert_ne!(first.identity().key, next.identity().key);

    let now = table.now();
    let due = |rule, number| Instance::start_made(bind(rule), equipment(number), now).next_due();
    assert_eq!(due(&first, 1), due(&next, 1));
    let other = Point {
        id: PointId::mint(UNIX_EPOCH, [2; 10]).unwrap(),
        name: FieldText::new("Return air temperature"),
        accepts: Accepts::Number {
            unit: Some(TEMPERATURE),
            unit_is_stated: false,
            range: None,
        },
        stale_after: PERIOD * 3,
        enabled: true,
    };
    let to_the_other = InputBinding {
        point: other.id,
        ..binding()
    };
    let points = Intake::new([other], table.clock.clock(), 1).unwrap();
    let bound = first.bind([to_the_other], &points.latest_values());
    let rebound = Instance::start_made(bound.unwrap(), equipment(1), now);
    assert_eq!(rebound.next_due(), due(&first, 1));
    assert_ne!(due(&first, 1), due(&first, 2));
}

/// On Linux the clock counts the time in which the machine sleeps.
#[test]
fn a_machine_that_sleeps_before_the_first_frame_runs_one_frame_after_it_at_its_place() {
    let table = Table::new();
    let mut instance = start_at_its_offset(&table);
    let first = instance.next_due();
    // It wakes up 0.3 s after an instant.
    let hour = Duration::from_secs(3600);
    let after = Duration::from_millis(300);
    table.clock.advance(offset(1).as_duration() + hour + after);
    let woken = frame(&mut instance, &table, HIGH);
    assert_eq!(woken.due, first.saturating_add(hour));
    assert_eq!((woken.late_by(), woken.skipped), (after, 720));
    assert_eq!((woken.number, woken.engine_time), (0, Duration::ZERO));
    assert_eq!(woken.answer, Answer::NotEvaluated(NotEvaluated::Restarted));
    assert_eq!(instance.step(|| table.reads(), &table.latest), None);
    until_due(&instance, &table);
    let next = frame(&mut instance, &table, HIGH);
    assert_eq!((next.number, next.engine_time), (1, PERIOD));
    assert_eq!(into_period(&next), offset(1).as_duration());
}

#[test]
fn setting_the_time_of_day_moves_no_instant_before_the_first_frame_or_after_it() {
    let table = Table::new();
    let mut instance = start_at_its_offset(&table);
    let first = instance.next_due();
    for number in 0..6_u32 {
        let day = Duration::from_secs(86_400) + Duration::from_millis(1_234);
        let civil = table.now().civil();
        table.clock.set_civil(if number % 2 == 0 {
            civil - day
        } else {
            civil + day * 2
        });
        until_due(&instance, &table);
        let frame = frame(&mut instance, &table, HIGH);
        assert_eq!(frame.due, first.saturating_add(PERIOD * number));
        assert_eq!((frame.engine_time, frame.run.number), (PERIOD * number, 1));
    }
}

#[test]
fn a_frame_nine_tenths_of_a_period_late_runs_at_the_time_it_ran_at_and_says_that_it_is_late() {
    let table = Table::new();
    let mut instance = start_at_its_offset(&table);
    until_due(&instance, &table);
    frame(&mut instance, &table, HIGH);
    let late_by = PERIOD / 10 * 9;
    table.clock.advance(PERIOD + late_by);
    let late = frame(&mut instance, &table, HIGH);
    assert_eq!((late.late_by(), late.engine_time), (late_by, late_by));
    assert_eq!(told(&late), 4.5);
    assert_eq!(
        (late.run.cause, late.continuous),
        (RunStart::FrameLate, false)
    );
    assert_eq!(late.answer, Answer::NotEvaluated(NotEvaluated::Restarted));
    assert_eq!(
        (into_period(&late), late.run.offset),
        (offset(1).as_duration(), offset(1))
    );
}
