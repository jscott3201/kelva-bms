//! Rules of the library over stops of the node. A restored one says what one that was never stopped says, as long as it
//! has missed nothing, and starts fresh otherwise.
//!
//! No node may run most of them yet, so they are loaded past the list of those that it may. A start here does what one of
//! a node does, but for the store: nothing but the snapshot is left of the start before it, and no input has a reading.

mod histories;
mod never_stopped;
mod override_left_on;
mod reported_changes;

use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::clock::{BootId, SimulatedClock};
use kelva_points::point::{Accepts, Kind, Point};
use kelva_points::sample::{Observation, Via};
use kelva_points::text::FieldText;
use serde_json::Value as Json;

use super::*;
use crate::binding::InputBinding;
use crate::rule::FaultRule;
use crate::rule::tests::other_bundles::{given, load, load_settling_in};
use crate::snapshot::{Checked, InstanceName, ThisStart};
use crate::tests::made_up_rule::{start as at_the_start, with_a_basis};

const SECOND: Duration = Duration::from_secs(1);

/// The id of a rule and its outputs beside `yFault`. When the host refuses the rule, also for how long a fresh one holds a
/// fault back.
type Named = (&'static str, &'static [&'static str], Option<Duration>);

/// Rules that remember what they have seen.
///
/// The cards of all but the first ask for no evaluation while `yHistoryOk`, `yOccupiedOk`, `yArmedOk` or `yReheatOk` is
/// false. The host does not look at such an output yet, so it says clear there, and that is what the twins compare. No site
/// can run these rules, because the host refuses them.
const RULES: [Named; 5] = [
    // How long something has lasted.
    ("AHU-0039", &["yFailToStart", "yUnexpectedRun"], None),
    STEPS,
    // A sum over the readings since somebody came, which is right only when none was missed. The host refuses all three for
    // their cards, which name two blocks for one parameter. It could not say either how long such a sum takes to settle.
    ("VAV-0007", &["yHigh", "yLow", "yOccupiedOk"], AN_HOUR),
    ("VAV-0008", &["yHigh", "yLow", "yArmedOk"], AN_HOUR),
    (
        "VAV-0009",
        &["yHigh", "yLow", "yOccupiedOk", "yReheatOk"],
        AN_HOUR,
    ),
];

/// It remembers the reading of the frame before. The host refuses it for the block that does that, because it cannot say for
/// how long that holds a fault back. A fresh one has 0 there, which would be a step to report if its first two minutes
/// counted.
const STEPS: Named = ("SYS-0010", &["yHistoryOk"], Some(Duration::from_secs(120)));

const AN_HOUR: Option<Duration> = Some(Duration::from_secs(3600));

fn rule((id, outputs, settling): Named) -> FaultRule {
    if let Some(settling) = settling {
        return load_settling_in(id, outputs, settling);
    }
    let admitted = FaultRule::load(open_control_library::bundle(id).unwrap());
    admitted.or_else(|_| load(id, outputs)).unwrap()
}

fn period_of(rule: &FaultRule) -> Duration {
    Duration::from_secs(rule.period().seconds())
}

/// What its inputs are at each frame of each scenario of its own vectors.
fn scenarios(rule: &FaultRule) -> Vec<Vec<Vec<Value>>> {
    let bundle = open_control_library::bundle(rule.id()).unwrap();
    let vectors: Json = serde_json::from_slice(bundle.vectors()).unwrap();
    let horizon = vectors["clock"]["horizon_s"].as_u64().unwrap();
    let frames = 0..=horizon / rule.period().seconds();
    let values = |scenario: &Json, frame: u64| {
        let value = |port: &crate::rule::Port| {
            let input = &scenario["inputs"][&*port.name];
            let given = given(input, frame * rule.period().seconds());
            match port.kind {
                Kind::Boolean => Value::Boolean(given.as_bool().unwrap()),
                Kind::Number => Value::Number(given.as_f64().unwrap()),
                other => panic!("{other:?}"),
            }
        };
        rule.program().inputs.iter().map(value).collect()
    };
    let scenarios = vectors["scenarios"].as_array().unwrap().iter();
    scenarios
        .map(|scenario| {
            frames
                .clone()
                .map(|frame| values(scenario, frame))
                .collect()
        })
        .collect()
}

fn point_of(input: usize) -> PointId {
    PointId::mint(at_the_start(), [u8::try_from(input).unwrap(); 10]).unwrap()
}

/// One start of the node, with one rule on points of its own.
struct Start<'r> {
    rule: &'r FaultRule,
    /// How long each of its inputs may be silent.
    stale_after: Duration,
    this: ThisStart,
    table: Table,
    instance: Instance,
}

impl<'r> Start<'r> {
    /// The first start of all. The inputs may be silent for three periods.
    fn first(rule: &'r FaultRule) -> Self {
        Self::first_with(rule, period_of(rule) * 3)
    }

    fn first_with(rule: &'r FaultRule, stale_after: Duration) -> Self {
        let this = ThisStart {
            number: 1,
            boot: BootId::new("boot-1").unwrap(),
            build: "0.1.0".to_owned(),
        };
        let clock = SimulatedClock::starting_at(at_the_start());
        let trust = SimulatedTrust::trusted();
        Self::of(
            rule,
            stale_after,
            this,
            clock,
            trust,
            Err(Refusal::NoSnapshot),
        )
    }

    fn of(
        rule: &'r FaultRule,
        stale_after: Duration,
        this: ThisStart,
        clock: SimulatedClock,
        trust: SimulatedTrust,
        snapshot: Result<Checked, Refusal>,
    ) -> Self {
        let inputs = &rule.program().inputs;
        let points = inputs.iter().enumerate().map(|(input, port)| Point {
            id: point_of(input),
            name: FieldText::new(&port.name),
            accepts: match port.kind {
                Kind::Boolean => Accepts::Boolean,
                _ => Accepts::Number {
                    unit: None,
                    unit_is_stated: false,
                    range: None,
                },
            },
            stale_after,
            enabled: true,
        });
        let table = Table {
            trust,
            ..Table::of(points, clock)
        };
        let bindings = inputs.iter().enumerate();
        let bindings = bindings.map(|(at, port)| InputBinding::new(&*port.name, point_of(at)));
        let bound = with_a_basis(rule.bind(bindings, &table.latest).unwrap());
        let found = Found {
            snapshot,
            boot: this.boot.clone(),
        };
        let (book, now, losses) = (OrderBook::default(), table.reads(), &table.losses);
        let instance = Instance::start_from(bound, equipment(), found, now, &book, losses);
        book.work_off();
        Self {
            rule,
            stale_after,
            this,
            table,
            instance,
        }
    }

    fn passes(&self, time: Duration) {
        self.table.clock.advance(time);
    }

    fn until_due(&self) -> Duration {
        let due = self.instance.next_due();
        let now = self.table.now().monotonic();
        due.checked_duration_since(now).unwrap()
    }

    /// The input with this place in the program has a new reading now.
    fn takes(&self, input: usize, value: &Value, via: Via) {
        let observation = Observation {
            value: Ok(value.clone()),
            unit_stated: false,
            flags: None,
            via,
            arrived: self.table.now(),
        };
        self.table
            .intake
            .take(point_of(input), observation)
            .unwrap();
    }

    /// The frame that is due now, on the readings that are there. `None` for an instant that is left out.
    fn runs(&mut self) -> Option<Frame> {
        self.instance
            .step(|| self.table.reads(), &self.table.latest)
    }

    /// Waits for the next frame, and runs it on a new reading of each input.
    fn next(&mut self, values: &[Value]) -> Option<Frame> {
        self.passes(self.until_due());
        for (input, value) in values.iter().enumerate() {
            self.takes(input, value, Via::Poll);
        }
        self.runs()
    }

    /// The start that comes after this one, on the same run of the machine or on another.
    fn after_this(&self, reboots: bool) -> ThisStart {
        let mut next = self.this.clone();
        next.number += 1;
        if reboots {
            next.boot = BootId::new(&format!("boot-{}", next.number)).unwrap();
        }
        next
    }

    /// What `next` finds when this one is stopped now in good order.
    fn leaves(&self, next: &ThisStart) -> Result<Checked, Refusal> {
        let captured = self.instance.capture(&self.this, || self.table.now());
        let name = InstanceName::of(&self.instance.rule, equipment());
        { captured.map_err(|_| Refusal::NoSnapshot) }.and_then(|it| it.passes(&name, next))
    }

    /// The state of its engine after its last frame.
    fn state(&self) -> Vec<u8> {
        self.leaves(&self.after_this(false)).unwrap().state
    }

    /// The program is stopped now, and starts again after this time.
    fn stopped_for(self, away: Duration) -> Self {
        let next = self.after_this(false);
        let snapshot = self.leaves(&next);
        self.passes(away);
        let clock = self.table.clock.clone();
        self.starts_again(next, clock, snapshot)
    }

    /// The program is stopped now, and so is the machine. The first instant of the next start comes after this time, by the
    /// time of day.
    fn rebooted_until(self, first_instant: Duration) -> Self {
        let next = self.after_this(true);
        let snapshot = self.leaves(&next);
        let clock = SimulatedClock::starting_at(at_the_start());
        // The instants of an instance are where they are on any boot clock.
        let offset = Offset::of(self.rule.id(), equipment(), self.rule.period());
        clock.advance(offset.as_duration() + period_of(self.rule) - SECOND);
        clock.set_civil(self.table.now().civil() + first_instant - SECOND);
        self.starts_again(next, clock, snapshot)
    }

    fn starts_again(
        self,
        next: ThisStart,
        clock: SimulatedClock,
        snapshot: Result<Checked, Refusal>,
    ) -> Self {
        let trust = self.table.trust;
        Self::of(self.rule, self.stale_after, next, clock, trust, snapshot)
    }
}

fn equipment() -> EquipmentId {
    EquipmentId::mint(at_the_start(), [1; 10]).unwrap()
}

/// How a rule comes back that was stopped right after a frame.
#[derive(Clone, Copy, Debug)]
enum Back {
    /// Its first instant is so many after its last one, in the same run of the machine.
    Restarted(u32),
    /// The machine has started again, and the first instant comes after this time.
    Rebooted(Duration),
}

impl Back {
    /// Each way to come back at one of the limits of the gap, or in the midst of it.
    fn without_a_loss(period: Duration) -> [Self; 4] {
        let quarter = period / 4;
        [
            Self::Restarted(1),
            Self::Rebooted(quarter * 3),
            Self::Rebooted(quarter * 5),
            Self::Rebooted(period),
        ]
    }

    /// The nearest ways that are too late, and a long one.
    fn too_late(period: Duration) -> [Self; 3] {
        [
            Self::Restarted(2),
            Self::Rebooted(period / 4 * 5 + Duration::from_nanos(1)),
            Self::Rebooted(SECOND * 7200),
        ]
    }

    /// Stops `start` right after a frame, and gives the start after it.
    fn of(self, start: Start) -> Start {
        match self {
            Self::Restarted(instants) => {
                let more = period_of(start.rule) * (instants - 1);
                let away = start.until_due() + more - SECOND;
                start.stopped_for(away)
            }
            Self::Rebooted(first_instant) => start.rebooted_until(first_instant),
        }
    }
}
