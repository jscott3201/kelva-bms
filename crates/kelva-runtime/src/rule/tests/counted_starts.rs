//! CHW-0009, a chiller that starts more than three times in an hour, on ticks that come early and late. Its program
//! samples at its own instants, each 60 s of the time that it is told, so it shows best what that time is.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::{MonotonicTime, SimulatedClock};
use kelva_base::id::{EquipmentId, PointId};
use kelva_points::point::{Accepts, Point};
use kelva_points::sample::{Observation, Value, Via};
use kelva_points::table::Intake;
use kelva_points::text::FieldText;
use serde_json::Value as Json;

use super::*;
use crate::binding::InputBinding;
use crate::frame::{Answer, Frame, Output};
use crate::instance::Instance;
use crate::tests::made_up_rule::read;

const PERIOD: Duration = Duration::from_secs(60);

/// Four starts of which only the frame at 7740 s sees all in one hour. One instant more or less, and there is no
/// fault.
const SCENARIO: &str = "four_starts_spanning_window_less_one_sample";

const FAULT_AT: Duration = Duration::from_secs(7740);

/// The frames of the scenario up to a while after the fault.
const FRAMES: u32 = 140;

/// How early or late tick `number` comes, in milliseconds: from a quarter of a second early to a quarter late in steps
/// of 50 ms, in no order. The first is a quarter late. A host runs no frame early, so only beside a late first reading
/// do its later ones look early, and those are what moves a count.
fn jitter(number: u32) -> i32 {
    i32::try_from((number + 3) * 7 % 11).unwrap() * 50 - 250
}

fn ms(millis: i32) -> Duration {
    Duration::from_millis(millis.unsigned_abs().into())
}

/// The rule, which the engine and the library load and the node does not take. It cannot tell from the blocks of
/// this program for how long a fresh one holds a fault back, so the test says it: the hour that the program counts
/// over.
fn rule() -> FaultRule {
    let bundle = open_control_library::bundle("CHW-0009").unwrap();
    let outputs = ["yWindowValid"];
    let (graph, vectors, card) = (bundle.graph(), bundle.vectors(), bundle.card());
    let class = RestartClass::Counter;
    let refused = FaultRule::from_parts("CHW-0009", graph, vectors, card, &outputs, class);
    assert!(matches!(refused, Err(RuleError::NoKnownSpan(_))));

    let mut engine = Engine::new();
    let (report, _) = engine.load_cxf(graph).unwrap();
    let prefix = format!("{}.", report.model_id.as_str());
    let identity = ProgramIdentity::new(graph, &engine.content_id().unwrap());
    FaultRule {
        id: "CHW-0009".to_owned(),
        program: Arc::new(Program::of(engine, identity.key, &prefix, &outputs).unwrap()),
        identity,
        grid: Grid::new(period_of(vectors).unwrap()).unwrap(),
        settling: Duration::from_secs(3600),
        severity: Severity::Warning,
        restart_class: class,
        timers: Vec::new(),
    }
}

/// Whether the chiller runs in the scenario after this many seconds.
fn runs_at(seconds: u64) -> bool {
    let bundle = open_control_library::bundle("CHW-0009").unwrap();
    let vectors: Json = serde_json::from_slice(bundle.vectors()).unwrap();
    let mut scenarios = vectors["scenarios"].as_array().unwrap().iter();
    let scenario = scenarios.find(|one| one["name"] == SCENARIO).unwrap();
    let changes = scenario["inputs"]["Run_Status"].as_array().unwrap();
    let so_far = |change: &&Json| change["t"].as_u64().unwrap() <= seconds;
    changes.iter().rfind(so_far).unwrap()["value"] == true
}

/// The frames of the scenario on the chiller's rule in a node. The thread looks at the clock `offset_of` tick
/// `number` after its instant, or before it, and then goes on to it.
fn frames(offset_of: impl Fn(u32) -> i32) -> Vec<Frame> {
    let id = PointId::mint(UNIX_EPOCH, [1; 10]).unwrap();
    let clock = SimulatedClock::starting_at(UNIX_EPOCH + Duration::from_secs(1_800_000_000));
    let point = Point {
        id,
        name: FieldText::new("Chiller run status"),
        accepts: Accepts::Boolean,
        stale_after: PERIOD * 3,
        enabled: true,
    };
    let intake = Intake::new([point], clock.clock(), 1).unwrap();
    let latest = intake.latest_values();
    let bound = rule().bind([InputBinding::new("Run_Status", id)], &latest);
    let equipment = EquipmentId::mint(UNIX_EPOCH, [1; 10]).unwrap();
    let bound = bound.unwrap();
    // An instance of it knows by this that its count never goes on after a start of the node.
    assert_eq!(bound.restart_class, RestartClass::Counter);
    let mut instance = Instance::start_made(bound, equipment, clock.clock().now());
    let first = instance.next_due();

    let mut frames = Vec::new();
    for number in 0..FRAMES {
        let instant = first.saturating_add(PERIOD * number);
        let go_to = |time: MonotonicTime| {
            let now = clock.clock().now().monotonic();
            clock.advance(time.checked_duration_since(now).unwrap());
        };
        let take = || {
            let observation = Observation {
                value: Ok(Value::Boolean(runs_at(u64::from(number) * 60))),
                flags: None,
                via: Via::Poll,
                arrived: clock.clock().now(),
            };
            intake.take(id, observation).unwrap();
        };
        let mut step = || instance.step(|| read(&clock), &latest);
        let millis = offset_of(number);
        if millis < 0 {
            let early = instant.since_origin().checked_sub(ms(millis)).unwrap();
            go_to(MonotonicTime::from_origin(early));
            take();
            assert_eq!(step(), None, "tick {number} is not due yet");
            go_to(instant);
        } else {
            go_to(instant.saturating_add(ms(millis)));
            take();
        }
        frames.push(step().unwrap());
    }
    frames
}

/// What the rule said, and the time that its program was told.
fn said(frames: Vec<Frame>) -> Vec<(u64, Duration, Answer, Vec<Output>, bool)> {
    let of = |it: Frame| {
        (
            it.number,
            it.engine_time,
            it.answer,
            it.outputs,
            it.continuous,
        )
    };
    frames.into_iter().map(of).collect()
}

#[test]
fn a_count_that_only_just_reaches_its_limit_is_the_same_on_ticks_a_quarter_second_early_or_late() {
    let on_the_tick = frames(|_| 0);
    let faults = on_the_tick.iter().filter(|it| it.answer == Answer::Fault);
    let faults: Vec<_> = faults.map(|it| it.engine_time).collect();
    assert_eq!(faults, [FAULT_AT]);

    let about_the_tick = frames(jitter);
    let latest = about_the_tick.iter().map(Frame::late_by).max();
    assert_eq!(latest, Some(ms(250)));
    assert_eq!(about_the_tick[0].late_by(), ms(250));
    assert_eq!(said(about_the_tick), said(on_the_tick));
}

#[test]
fn a_first_frame_ten_seconds_late_leaves_the_ones_after_it_on_their_ticks() {
    let first_late = frames(|number| if number == 0 { 10_000 } else { 0 });
    let on_the_tick = frames(|_| 0);
    assert_eq!(first_late[0].late_by(), Duration::from_secs(10));
    for (late, exact) in first_late.iter().zip(&on_the_tick).skip(1) {
        assert_eq!((late.due, late.late_by()), (exact.due, Duration::ZERO));
    }
    assert_eq!(said(first_late), said(on_the_tick));
}

/// Why the program is told the planned time. This host counts its zero from its first reading, which is late, and tells
/// the program the readings after it. So a frame that is less late than the first one comes before its
/// sample, and the one instant at which all four starts count is lost.
#[test]
fn the_readings_of_the_clock_from_a_late_first_one_on_would_lose_the_fault() {
    let run = |told: &dyn Fn(u32) -> f64| -> Vec<bool> {
        let rule = rule();
        let program = rule.program();
        let Made { mut engine, slots } = program.make().unwrap();
        let frame = |number: u32| {
            let runs = oce_api::Value::Boolean(runs_at(u64::from(number) * 60));
            let accepted = engine.execute_slots(&slots, told(number), &[runs]);
            let fault = accepted.unwrap().output(program.fault).cloned();
            fault.unwrap().as_boolean().unwrap()
        };
        (0..FRAMES).map(frame).collect()
    };
    let planned = run(&|number| f64::from(number) * 60.0);
    assert_eq!(planned.iter().filter(|&&fault| fault).count(), 1);
    let late_by = |number| f64::from(jitter(number).max(0)) / 1000.0;
    let read = run(&|number| f64::from(number) * 60.0 + late_by(number) - late_by(0));
    assert!(!read.contains(&true));
}
