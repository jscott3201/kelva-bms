//! A rule that is in no library, for what no library rule that this host runs can show: an input with
//! a unit and a range, a frame that the engine refuses, and the time that a program is told.
//!
//! Its one input is the number `x`, read at a step of 5 s. It gives `yRatio = 1 / x`, `yFault` once
//! that has been above 0.1 for 15 s, and `yTime`, the time in seconds that the program was told. With
//! `x = 0` the engine refuses the frame.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::ops::RangeInclusive;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::clock::trust::{Reading, SimulatedTrust};
use kelva_base::clock::{Moment, SimulatedClock};
use kelva_base::digest::Digest;
use kelva_base::id::PointId;
use kelva_points::point::{Accepts, Point, PointUnit, Scale, Unit};
use kelva_points::sample::{DeviceFlags, Observation, Value, Via};
use kelva_points::table::{Intake, LatestValues};
use kelva_points::text::FieldText;
use oce_api::{Engine, FrameSlots};
use serde_json::{Value as Json, json};

use crate::binding::{BoundRule, InputBinding};
use crate::losses::Losses;
use crate::rule::{FaultRule, RestartClass, RuleError};

pub const VECTORS: &str = r#"{"clock": {"step_s": 5}}"#;

pub const CARD: &str = "---
severity: 3
params:
  proof_time:
    default: 15.0
    unit: s
    cxf: held.delayTime
  limit:
    default: 0.1
    unit: null
    cxf: high.t
---
";

pub const DESCRIPTIONS: &[&str] = &["yRatio", "yTime"];

pub const TEMPERATURE: PointUnit = reading(Unit::DegreesCelsius);

/// The unit of a reading.
pub const fn reading(unit: Unit) -> PointUnit {
    let scale = Scale::Absolute;
    PointUnit { unit, scale }
}

/// The unit of a difference between two of them.
pub const fn difference(unit: Unit) -> PointUnit {
    let scale = Scale::Difference;
    PointUnit { unit, scale }
}

/// What a point may have its numbers in, what the program takes, two numbers in the first, and what they are in the
/// second. That was worked out outside of this program, with exact fractions.
pub const CONVERTED: [(Unit, Unit, [f64; 2], [f64; 2]); 3] = [
    (
        Unit::DegreesFahrenheit,
        Unit::DegreesCelsius,
        [55.6, 212.0],
        [13.111111111111112, 100.0],
    ),
    (
        Unit::CubicFeetPerMinute,
        Unit::LitresPerSecond,
        [1084.7, 1200.0],
        [511.92139163904, 566.33693184],
    ),
    (
        Unit::Percent,
        Unit::Unitless,
        [42.7, 95.3],
        [0.42700000000000005, 0.953],
    ),
];

pub fn rule() -> FaultRule {
    load(&graph(), VECTORS, CARD, DESCRIPTIONS).unwrap()
}

/// The same with another limit, which is another revision of its program.
pub fn another_revision() -> FaultRule {
    let graph = graph().to_string().replace("0.1", "0.2");
    let graph = serde_json::from_str(&graph).unwrap();
    let card = CARD.replace("0.1", "0.2");
    load(&graph, VECTORS, &card, DESCRIPTIONS).unwrap()
}

pub fn load(
    graph: &Json,
    vectors: &str,
    card: &str,
    descriptions: &[&str],
) -> Result<FaultRule, RuleError> {
    FaultRule::from_parts(
        "MADE-UP",
        graph.to_string().as_bytes(),
        vectors.as_bytes(),
        card,
        descriptions,
        RestartClass::DelayAndWindow,
    )
}

/// The rule's program.
pub fn graph() -> Json {
    program(
        &[
            ("one", "Reals.Sources.Constant", &[("k", 1.0)]),
            ("ratio", "Reals.Divide", &[]),
            ("high", "Reals.GreaterThreshold", &[("t", 0.1)]),
            ("held", "Logical.TrueDelay", &[("delayTime", 15.0)]),
            ("clock", "Reals.Sources.CivilTime", &[]),
        ],
        &[
            ("one.y", "ratio.u1"),
            ("x", "ratio.u2"),
            ("ratio.y", "high.u"),
            ("high.y", "held.u"),
            ("held.y", "yFault"),
            ("ratio.y", "yRatio"),
            ("clock.y", "yTime"),
        ],
    )
}

/// The inputs of [`mixed_air`].
pub const MIXED_AIR: [&str; 3] = ["outside", "return", "mixed"];

/// Another rule in no library, with three inputs. It reports a mixed air that has been warmer than both others for a
/// quarter of an hour, and runs once in this many seconds.
pub fn mixed_air(period: u64) -> FaultRule {
    let blocks = [
        ("above_outside", "Reals.Greater", &[][..]),
        ("above_return", "Reals.Greater", &[]),
        ("both", "Logical.And", &[]),
        ("held", "Logical.TrueDelay", &[("delayTime", 900.0)]),
    ];
    let wires = [
        ("mixed", "above_outside.u1"),
        ("outside", "above_outside.u2"),
        ("mixed", "above_return.u1"),
        ("return", "above_return.u2"),
        ("above_outside.y", "both.u1"),
        ("above_return.y", "both.u2"),
        ("both.y", "held.u"),
        ("held.y", "yFault"),
    ];
    let card = "---
severity: 3
params:
  proof_time:
    default: 900.0
    unit: s
    cxf: held.delayTime
---
";
    let graph = program_on(&MIXED_AIR, &blocks, &wires);
    let vectors = json!({"clock": {"step_s": period}}).to_string();
    load(&graph, &vectors, card, &[]).unwrap()
}

/// A fresh engine of `program` and the order of its slots. An instance runs it in place of its own engine
/// to see an answer of another shape than its rule's program gives.
pub fn engine_of(program: &Json) -> (Engine, FrameSlots) {
    let mut engine = Engine::new();
    engine.load_cxf(program.to_string().as_bytes()).unwrap();
    let slots = engine.frame_slots().unwrap();
    (engine, slots)
}

/// A block of a program: its name, its class and its parameters.
pub type Block<'a> = (&'a str, &'a str, &'a [(&'a str, f64)]);

/// The CXF of a program with the one input `x`, a number. A wire leads from an output to an input, and
/// the targets that are no block's are the outputs of the program.
pub fn program(blocks: &[Block], wires: &[(&str, &str)]) -> Json {
    program_on(&["x"], blocks, wires)
}

/// The same with these inputs, all of them numbers.
pub fn program_on(own_inputs: &[&str], blocks: &[Block], wires: &[(&str, &str)]) -> Json {
    let of_a_number = |input: &&str| ((*input).to_owned(), "RealInput");
    let mut ports: Vec<_> = own_inputs.iter().map(of_a_number).collect();
    let mut nodes = Vec::new();
    for (name, class, parameters) in blocks {
        let full = |own: &str| format!("{name}.{own}");
        let (inputs, output) = ports_of(class);
        let mut block_inputs = Vec::new();
        for (own, port_type) in inputs {
            block_inputs.push(full(own));
            ports.push((full(own), *port_type));
        }
        ports.push((full("y"), output));
        let own_parameters = parameters.iter().map(|(own, _)| full(own));
        nodes.push(json!({
            "@id": id(name),
            "@type": format!("http://example.org#Buildings.Controls.OBC.CDL.{class}"),
            "S231:hasParameter": ids(own_parameters),
            "S231:hasInput": ids(block_inputs),
            "S231:hasOutput": ids([full("y")]),
        }));
        nodes.extend(parameters.iter().map(|(own, value)| {
            json!({
                "@id": id(&full(own)),
                "@type": "S231:Parameter",
                "S231:isOfDataType": {"@id": "S231:Real"},
                "S231:value": value,
            })
        }));
    }
    let outputs = wires.iter().filter(|(_, to)| !to.contains('.'));
    for (from, to) in outputs.clone() {
        let (_, port_type) = ports.iter().find(|(name, _)| name == from).unwrap();
        // An input can be an output of the program as well.
        let is_number = port_type.starts_with("Real");
        let port_type = if is_number {
            "RealOutput"
        } else {
            "BooleanOutput"
        };
        ports.push(((*to).to_owned(), port_type));
    }
    nodes.extend(ports.iter().map(|(name, port_type)| {
        let data_type = if port_type.starts_with("Real") {
            "S231:Real"
        } else {
            "S231:Boolean"
        };
        let targets = wires.iter().filter(|(from, _)| from == name);
        json!({
            "@id": id(name),
            "@type": format!("S231:{port_type}"),
            "S231:isOfDataType": {"@id": data_type},
            "S231:isConnectedTo": ids(targets.map(|(_, to)| to)),
        })
    }));
    nodes.push(json!({
        "@id": "urn:made-up",
        "@type": "S231:Block",
        "S231:hasInput": ids(own_inputs),
        "S231:hasOutput": ids(outputs.map(|(_, to)| to)),
        "S231:containsBlock": ids(blocks.iter().map(|(name, ..)| name)),
    }));
    json!({"@context": {"S231": "http://data.ashrae.org/S231#"}, "@graph": nodes})
}

type PortType = &'static str;

/// The inputs of a class, and the type of its one output `y`.
fn ports_of(class: &str) -> (&'static [(&'static str, PortType)], PortType) {
    match class {
        "Reals.Sources.Constant" | "Reals.Sources.CivilTime" => (&[], "RealOutput"),
        "Reals.Divide" => (&[("u1", "RealInput"), ("u2", "RealInput")], "RealOutput"),
        "Reals.MovingAverage" | "Discrete.Sampler" => (&[("u", "RealInput")], "RealOutput"),
        "Reals.GreaterThreshold" | "Reals.LessThreshold" => {
            (&[("u", "RealInput")], "BooleanOutput")
        }
        "Reals.Greater" | "Reals.Less" => {
            (&[("u1", "RealInput"), ("u2", "RealInput")], "BooleanOutput")
        }
        "Logical.TrueDelay" | "Logical.Pre" => (&[("u", "BooleanInput")], "BooleanOutput"),
        "Logical.And" | "Logical.Or" => (
            &[("u1", "BooleanInput"), ("u2", "BooleanInput")],
            "BooleanOutput",
        ),
        other => panic!("give the ports of {other} here"),
    }
}

fn id(name: &str) -> String {
    format!("urn:made-up.{name}")
}

fn ids(names: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<Json> {
    let names = names.into_iter();
    names
        .map(|name| json!({"@id": id(name.as_ref())}))
        .collect()
}

/// A table with the point that feeds `x` and another one of its kind, a temperature between 0 and 100 that goes stale
/// after 15 s, and the clock it runs on.
pub struct Table {
    pub clock: SimulatedClock,
    pub trust: SimulatedTrust,
    pub intake: Intake,
    pub latest: LatestValues,
    pub losses: Losses,
}

impl Table {
    pub fn new() -> Self {
        let clock = SimulatedClock::starting_at(start());
        Self::declaring(Some(TEMPERATURE), Some(0.0..=100.0), clock)
    }

    /// The same with numbers in this unit and of this range, on this clock.
    pub fn declaring(
        unit: Option<PointUnit>,
        range: Option<RangeInclusive<f64>>,
        clock: SimulatedClock,
    ) -> Self {
        let points = [point(), other_point()].map(|id| Point {
            id,
            name: FieldText::new("Supply air temperature"),
            accepts: Accepts::Number {
                unit,
                unit_is_stated: false,
                range: range.clone(),
            },
            stale_after: Duration::from_secs(15),
            enabled: true,
        });
        Self::of(points, clock)
    }

    /// A table with these points, which has no reading yet, on a clock that may have run before.
    pub fn of(points: impl IntoIterator<Item = Point>, clock: SimulatedClock) -> Self {
        let intake = Intake::new(points, clock.clock(), 1).unwrap();
        let latest = intake.latest_values();
        let losses = Losses::new(clock.clock());
        Self {
            clock,
            trust: SimulatedTrust::trusted(),
            intake,
            latest,
            losses,
        }
    }

    pub fn now(&self) -> Moment {
        self.clock.clock().now()
    }

    /// The same, as a frame reads it.
    pub fn reads(&self) -> Reading {
        self.trust.trust().read(&self.clock.clock())
    }

    pub fn take(&self, x: f64, flags: Option<DeviceFlags>) {
        self.take_of(point(), x, flags);
    }

    /// The same for the point with this id.
    pub fn take_of(&self, point: PointId, x: f64, flags: Option<DeviceFlags>) {
        let observation = Observation {
            value: Ok(Value::Number(x)),
            unit_stated: false,
            flags,
            via: Via::Poll,
            arrived: self.now(),
        };
        self.intake.take(point, observation).unwrap();
    }

    /// Tells of an hour that the boot clock did not count, as after a machine was paused. The time of day is set right
    /// now, so what is taken at this instant is from before.
    pub fn lose_an_hour(&self) {
        let before = self.now();
        self.clock
            .set_civil(before.civil() + Duration::from_secs(3600));
        self.losses.clock_stepped(before, self.now());
    }

    /// The made-up rule on this table.
    pub fn bound(&self) -> BoundRule {
        with_a_basis(rule().bind([binding()], &self.latest).unwrap())
    }

    /// The same, fed by the other point.
    pub fn bound_to_the_other_point(&self) -> BoundRule {
        let binding = InputBinding {
            point: other_point(),
            ..binding()
        };
        with_a_basis(rule().bind([binding], &self.latest).unwrap())
    }

    /// The same with frames that are due once in this many seconds.
    pub fn bound_at(&self, seconds: u64) -> BoundRule {
        let vectors = json!({"clock": {"step_s": seconds}}).to_string();
        let rule = load(&graph(), &vectors, CARD, DESCRIPTIONS).unwrap();
        with_a_basis(rule.bind([binding()], &self.latest).unwrap())
    }
}

/// The rule, which knows of each point that it is bound to a thing of its own.
pub fn with_a_basis(rule: BoundRule) -> BoundRule {
    rule.with_basis(|point| Some(Digest::of(point.to_string().as_bytes())))
}

/// What a frame reads on this clock, which is trusted.
pub fn read(clock: &SimulatedClock) -> Reading {
    SimulatedTrust::trusted().trust().read(&clock.clock())
}

pub fn start() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

pub fn point() -> PointId {
    PointId::mint(UNIX_EPOCH, [1; 10]).unwrap()
}

/// The point that feeds `x` in no rule but [`Table::bound_to_the_other_point`].
pub fn other_point() -> PointId {
    PointId::mint(UNIX_EPOCH, [9; 10]).unwrap()
}

/// `x`, bound as its point is.
pub fn binding() -> InputBinding {
    in_units(TEMPERATURE, TEMPERATURE, InputBinding::new("x", point()))
}

/// The binding of an input that takes numbers in `program` from a point that has them in `point`.
pub fn in_units(point: PointUnit, program: PointUnit, binding: InputBinding) -> InputBinding {
    InputBinding {
        point_unit: Some(point),
        unit: Some(program),
        ..binding
    }
}
