//! The faults of a case as what the plant gets in each step.

use std::error::Error;

use kelva_bench_plant::{
    ActuatorOverrides, OutOfRange, Overrides, SensorOverrides, Tuning, Water, WaterOverride,
};

use super::places::{At, Place, names, place, unit_of};
use super::{Refusal, STEP_S, number_of};
use crate::{ActsOn, Amount, Case, Fault, Form, Kind, Part, Quantity, SeenBy};

const NO_SUCH_BOX: &str = "the plant has no such box";

/// The most that a drift adds or takes off: what the plant takes as a bias.
const MOST_DRIFT: f64 = 1_000.0;

/// The faults of a case, by the steps of the plant and the seconds of the case. Nothing in them can fail any more.
///
/// The number of a step is that of [`kelva_bench_plant::Moment::step`]: 0 is the first one of the warm-up, or of the case when
/// it has none. Step `n` ends at second `(n + 1) * 10` less the warm-up. These are functions and no lists, because a case can
/// have six million steps.
#[derive(Clone, Debug)]
pub struct Faults {
    warmup_s: i64,
    all: Vec<Applied>,
}

/// A reading that is missing at the end of a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Missing {
    /// The number of the box from 0 on, or `None` for the air handler.
    pub of: Option<usize>,
    /// The name of the point.
    pub point: &'static str,
    /// Whether the device gives no answer for it, or a value that is marked as bad.
    pub form: Form,
}

/// Why a fault cannot be applied, in words for a person.
type Reason = Box<dyn Error>;

/// A fault with its time.
#[derive(Clone, Copy, Debug)]
struct Applied {
    of: Option<usize>,
    /// The first second that has it, and the first one after it.
    from_s: i64,
    to_s: i64,
    effect: Effect,
}

#[derive(Clone, Copy, Debug)]
enum Effect {
    /// The whole device is silent, and the plant does not notice.
    Silent,
    Sensor(At<SensorOverrides>, OnASensor),
    /// What makes the override from the share of 1.
    Actuator(At<ActuatorOverrides>, OnAnActuator, f64),
    FanStatus(bool),
    FanHeld(bool),
    FanStopped,
    HotWater(WaterOverride),
    ChilledWater(WaterOverride),
}

#[derive(Clone, Copy, Debug)]
enum OnASensor {
    Bias(f64),
    /// What it grows by in an hour.
    Drift(f64),
    /// The size and the seed.
    Noise(f64, u64),
    Frozen,
    /// The name of the point is beside the form.
    Dropout(&'static str, Form),
}

type OnAnActuator = fn(ActuatorOverrides, f64) -> Result<ActuatorOverrides, OutOfRange>;

impl Faults {
    /// Those of `case`, each tried once.
    pub(super) fn new(case: &Case, warmup_s: i64) -> Result<Self, Refusal> {
        let numbered = case.faults.iter().enumerate();
        let all = numbered.map(|(number, fault)| {
            applied(fault, warmup_s, case.clock.duration_s)
                .map_err(|reason| Refusal::of_a_fault(number, fault, reason.to_string()))
        });
        Ok(Self {
            warmup_s,
            all: all.collect::<Result<_, _>>()?,
        })
    }

    /// The overrides that the plant gets for step number `step`.
    #[must_use]
    pub fn overrides(&self, step: u64) -> Overrides {
        let (ends_s, mut all) = (self.end_of(step), Overrides::default());
        for fault in self.at(ends_s) {
            // Each was put on once before the first step, and only a drift changes, which is held to what the plant takes.
            let put = fault.put_on(&mut all, ends_s);
            debug_assert!(put.is_ok(), "{put:?}");
        }
        all
    }

    /// The readings that are missing at the end of step number `step`, in the order of the file. The plant has no value for
    /// them either. Those of a silent device are not among them.
    pub fn missing(&self, step: u64) -> impl Iterator<Item = Missing> {
        self.at(self.end_of(step)).filter_map(|fault| {
            let Effect::Sensor(_, OnASensor::Dropout(point, form)) = fault.effect else {
                return None;
            };
            let of = fault.of;
            Some(Missing { of, point, form })
        })
    }

    /// Whether the air handler (`None`) or box number `of` gives no answer at all in second `second` of the case. The plant
    /// goes on as if it did.
    #[must_use]
    pub fn is_silent(&self, of: Option<usize>, second: i64) -> bool {
        self.at(second)
            .any(|fault| fault.of == of && matches!(fault.effect, Effect::Silent))
    }

    fn at(&self, second: i64) -> impl Iterator<Item = &Applied> {
        let has_it = move |fault: &&Applied| (fault.from_s..fault.to_s).contains(&second);
        self.all.iter().filter(has_it)
    }

    /// The second of the case at which a step ends.
    fn end_of(&self, step: u64) -> i64 {
        // No case goes near the largest number, where this stays.
        let ends = i64::try_from(step).unwrap_or(i64::MAX).saturating_add(1);
        ends.saturating_mul(STEP_S) - self.warmup_s
    }
}

impl Applied {
    /// Puts it beside what `all` has already, for a step that ends at second `ends_s`.
    fn put_on(&self, all: &mut Overrides, ends_s: i64) -> Result<(), Reason> {
        let number = self.of.unwrap_or(0);
        match self.effect {
            Effect::Silent => {}
            Effect::Sensor(at, what) => {
                let sensor = at(all, number).ok_or(NO_SUCH_BOX)?;
                *sensor = match what {
                    OnASensor::Bias(bias) => sensor.biased(bias)?,
                    OnASensor::Drift(of_an_hour) => {
                        let grown = of_an_hour * (ends_s - self.from_s) as f64 / 3_600.0;
                        sensor.biased(grown.clamp(-MOST_DRIFT, MOST_DRIFT))?
                    }
                    OnASensor::Noise(size, seed) => sensor.noisy(size, seed)?,
                    OnASensor::Frozen => sensor.frozen(),
                    OnASensor::Dropout(..) => sensor.dropped_out(),
                };
            }
            Effect::Actuator(at, what, share) => {
                let actuator = at(all, number).ok_or(NO_SUCH_BOX)?;
                *actuator = what(*actuator, share)?;
            }
            Effect::FanStatus(on) => all.fan.status = Some(on),
            Effect::FanHeld(on) => all.fan.held = Some(on),
            Effect::FanStopped => all.fan.stopped = true,
            Effect::HotWater(water) => all.hot_water = water,
            Effect::ChilledWater(water) => all.chilled_water = water,
        }
        Ok(())
    }
}

/// What becomes of `fault`, or why the plant cannot apply it.
fn applied(fault: &Fault, warmup_s: i64, duration_s: i64) -> Result<Applied, Reason> {
    let of = number_of(&fault.equipment).ok_or("the plant has no such equipment")?;
    let applied = Applied {
        of,
        from_s: fault.during.from_s,
        to_s: fault.during.to_s.unwrap_or(duration_s),
        effect: effect(fault, of)?,
    };
    if matches!(applied.effect, Effect::Silent) {
        return Ok(applied);
    }
    // A step ends at each multiple of its length from the start of the plant on, and at second 0 only with a warm-up.
    let first_end_s = applied.from_s + (-applied.from_s).rem_euclid(STEP_S);
    if first_end_s < STEP_S - warmup_s {
        return Err(
            "without a warm-up no step ends at second 0, so the first values would not have it"
                .into(),
        );
    }
    if first_end_s >= applied.to_s {
        return Err(
            format!("no step of {STEP_S} s ends in its time, so it would never show").into(),
        );
    }
    // All that the plant can refuse here is the size, and its words have no unit.
    let unit = fault
        .size
        .map_or_else(String::new, |size| format!(" {}", size.unit));
    applied
        .put_on(&mut Overrides::default(), first_end_s)
        .map_err(|reason| format!("{reason}{unit}"))?;
    Ok(applied)
}

/// What `fault` does on the air handler or on a box.
fn effect(fault: &Fault, of: Option<usize>) -> Result<Effect, Reason> {
    let Part::Named(name) = &fault.part else {
        return match (fault.kind, fault.seen_by, fault.form) {
            (Kind::Dropout, Some(SeenBy::Recorder), Some(Form::NoAnswer)) => Ok(Effect::Silent),
            _ => Err(
                "a whole device can only be silent: no_answer, and seen_by the recorder alone"
                    .into(),
            ),
        };
    };
    let (point, place) = place(of, name).ok_or_else(|| takes_none(&fault.equipment, of, name))?;
    let size = || size(fault, of, point);
    let water = Tuning::default().water;
    let effect = match (fault.kind, place) {
        (Kind::Stuck, Place::Actuator(at)) => {
            Effect::Actuator(at, ActuatorOverrides::stuck, share(size()?)?)
        }
        (Kind::Leaking, Place::Actuator(at)) => {
            Effect::Actuator(at, ActuatorOverrides::floor, share(size()?)?)
        }
        (Kind::Overridden, Place::Command(at)) => {
            Effect::Actuator(at, ActuatorOverrides::held, share(size()?)?)
        }
        (Kind::Overridden, Place::FanCommand) => Effect::FanHeld(state(size()?)?),
        (Kind::WrongState, Place::FanStatus) => Effect::FanStatus(state(size()?)?),
        (Kind::Stopped, Place::Fan) => Effect::FanStopped,
        (Kind::WrongTemperature, Place::HotWater) => {
            let hot = water.hot + number(size()?)?;
            Water { hot, ..water }.check().map_err(in_celsius)?;
            Effect::HotWater(WaterOverride::at(hot)?)
        }
        (Kind::WrongTemperature, Place::ChilledWater) => {
            let chilled = water.chilled + number(size()?)?;
            Water { chilled, ..water }.check().map_err(in_celsius)?;
            Effect::ChilledWater(WaterOverride::at(chilled)?)
        }
        (Kind::Bias, Place::Sensor(at)) => Effect::Sensor(at, OnASensor::Bias(number(size()?)?)),
        (Kind::Drift, Place::Sensor(at)) => Effect::Sensor(at, OnASensor::Drift(number(size()?)?)),
        (Kind::Frozen, Place::Sensor(at)) => Effect::Sensor(at, OnASensor::Frozen),
        (Kind::Noise, Place::Sensor(at)) => {
            let seed = fault.seed.ok_or("a noise needs a seed")?;
            Effect::Sensor(at, OnASensor::Noise(number(size()?)?, u64::from(seed)))
        }
        (Kind::Dropout, Place::Sensor(at)) => {
            let form = fault.form.ok_or("a dropout needs a form")?;
            Effect::Sensor(at, OnASensor::Dropout(point, form))
        }
        _ => return Err("the plant has no input for this kind of fault on it".into()),
    };
    if fault.kind.acts_on() == ActsOn::Sensor && fault.seen_by != Some(SeenBy::Both) {
        return Err("the loops act on what a sensor reads, so seen_by has to be the controller and the recorder".into());
    }
    Ok(effect)
}

/// Why no fault can be on `name` of `item`, with the names there that one can be on.
fn takes_none(item: &str, of: Option<usize>, name: &str) -> String {
    let why = match unit_of(of, name) {
        Some(_) => format!("{name} of {item} is a point that takes no fault"),
        None => format!("{item} of the plant has no {name}"),
    };
    format!("{why}. A fault can be on {}", names(of).join(", "))
}

/// The plant's words on a temperature of its water, with the unit.
fn in_celsius(reason: OutOfRange) -> String {
    format!("{reason} °C")
}

/// The size of `fault`, in a unit that its kind has on `name` by the unit of the plant's own point.
fn size(fault: &Fault, of: Option<usize>, name: &str) -> Result<Quantity, Reason> {
    let (unit, _) = fault.kind.size().ok_or("this kind has no size")?;
    let units = unit.on(unit_of(of, name).as_slice());
    let size = fault.size.ok_or("it has no size")?;
    if !units.contains(&size.unit) {
        return Err(format!("the plant does not take a size in {} for it", size.unit).into());
    }
    Ok(size)
}

fn number(size: Quantity) -> Result<f64, Reason> {
    match size.value {
        Amount::Number(number) => Ok(number),
        Amount::State(_) => Err("its size has to be a number".into()),
    }
}

fn state(size: Quantity) -> Result<bool, Reason> {
    match size.value {
        Amount::State(state) => Ok(state),
        Amount::Number(_) => Err("its size has to be true or false".into()),
    }
}

/// A position in percent as the plant has it, from 0 to 1.
fn share(size: Quantity) -> Result<f64, Reason> {
    let percent = number(size)?;
    if !(0.0..=100.0).contains(&percent) {
        return Err(format!("a position is from 0 to 100 %, and not {percent} %").into());
    }
    Ok(percent / 100.0)
}
