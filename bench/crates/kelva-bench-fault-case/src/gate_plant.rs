//! Puts the faults of a case on the gate plant (`kelva_bench_plant`), through its override inputs and in no other way.
//!
//! [`prepare`] takes a case that was read, and settles all of it before a step is made: what the plant cannot do is a
//! [`Refusal`], and the faults of what comes out can no longer fail. It makes no step and starts no device. [`Prepared`] is
//! the plant and its loops at their start, and [`Faults`], which answers for a step which overrides it gets and which
//! readings are missing after it, and for a second whether an item is silent.
//!
//! ```
//! use kelva_bench_fault_case::{Case, gate_plant};
//! use kelva_bench_plant::{STEP_MS, StepInput, VERSION};
//!
//! // From 00:10 to 00:20 the outdoor air reads 2 K too warm.
//! let case = format!(r#"{{
//!   "schema": "ocl/fault-case/v1", "id": "warm-sensor", "title": "A sensor reads too warm",
//!   "source": {{"kind": "simulated", "plant": "kelva/gate-plant", "plant_version": "{VERSION}", "weather": "winter"}},
//!   "clock": {{"start": "2027-01-12T00:00:00", "timezone": "America/Chicago", "duration_s": 3600, "step_s": 60}},
//!   "equipment": [{{"id": "ahu1", "class": "brick:Air_Handling_Unit"}}],
//!   "faults": [{{"id": "f1", "equipment": "ahu1", "part": "Outside_Air_Temperature_Sensor", "acts_on": "sensor",
//!     "kind": "bias", "size": {{"value": 2, "unit": "K"}}, "seen_by": ["controller", "recorder"],
//!     "from_s": 600, "to_s": 1200}}]
//! }}"#);
//! let gate_plant::Prepared { mut plant, mut loops, faults } = gate_plant::prepare(&Case::parse(case.as_bytes())?)?;
//! plant.advance_to(900_000, |moment| {
//!     let overrides = faults.overrides(moment.step);
//!     StepInput { overrides, ..loops.input(moment) }
//! })?;
//! assert!(loops.readings(plant.moment()).outdoor_air - plant.state().outdoor_air > 1.5);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Names
//!
//! `source.plant` is [`PLANT`], `source.plant_version` is [`VERSION`], and `source.weather` is `winter`, `shoulder` or
//! `summer`. `source.seed` is the seed of the plant's own noise, 0 when it is left out. The equipment is `ahu1` of the class
//! `brick:Air_Handling_Unit` and `vav1` to `vav5` of the class `brick:Variable_Air_Volume_Box`, in the order of the zones. A
//! case lists those that it needs. Everywhere here the air handler is `None` and a box is its number from 0 on, as in
//! [`kelva_bench_plant::Points::iter`].
//!
//! # Time
//!
//! The plant is made at the start of the case less its warm-up. That is a midnight, because its start is the state of an empty
//! building then, and no clock changes until the case ends, because its day always has 24 hours. `source.warmup_s` and
//! `clock.step_s` are multiples of 10 s, the plant's step, because it has no values between two steps.
//!
//! A step has a fault when it **ends** from `from_s` on and before `to_s`. So the values at `from_s` have it, and those at
//! `to_s` do not. A fault that no step has would never show and is refused. One from second 0 needs a warm-up, because the
//! step that ends at 0 is the last one of it. A silent device is the adapter's and not the plant's, so it goes by the second
//! and needs neither.
//!
//! # What is applied
//!
//! | Kind | On | What the plant gets |
//! | --- | --- | --- |
//! | `bias`, `noise`, `frozen`, `dropout` | Each of the 19 sensors | The override of that name |
//! | `drift` | The same | A bias: the rate times the time from `from_s` to the end of the step, at most 1,000 either way |
//! | `wrong_state` | The status of the fan | What the status reads |
//! | `dropout` of `all_points` | An item | Nothing: [`Faults::is_silent`] has it |
//! | `stuck`, `leaking` | `Outside_Damper`, `Heating_Valve`, `Cooling_Valve`; `Damper`, `Reheat_Valve` of a box | The position, or the least one |
//! | `overridden` | The commands of the fan, the heating valve, the cooling valve and the outdoor air damper; that of the reheat valve of a box | The held command |
//! | `stopped` | `Supply_Fan` | The fan stands still |
//! | `wrong_temperature` | `Supply_Hot_Water`, `Supply_Chilled_Water` of the air handler | The plant's own water with the difference added |
//!
//! The controller and the recorder both see the fault of a sensor, because the loops act on what the sensors read. A silent
//! device is seen by the recorder alone. Anything else is refused.

use std::time::Duration;

use kelva_bench_plant::{DayType, Loops, Params, Plant, STEP_MS, Tuning, VERSION, ZONES};

use crate::{Case, Clock, Equipment, PlantIdentity, Source};

mod faults;
pub(crate) mod places;
mod refusal;

pub use faults::{Faults, Missing};
pub use refusal::{FaultOfACase, Refusal, RefusalName};

use RefusalName::{CannotApply, CannotRunClock, PlantMismatch};

/// The name of the plant in a case.
pub const PLANT: &str = "kelva/gate-plant";

/// The length of an inner step of the plant, in seconds.
const STEP_S: i64 = (STEP_MS / 1_000) as i64;

/// The boxes, in the order of the zones.
const BOXES: [&str; ZONES] = ["vav1", "vav2", "vav3", "vav4", "vav5"];

/// The plant of a case at its start, and the faults that it gets.
///
/// Whoever steps the plant gives each step the overrides that [`Faults::overrides`] has for its number, beside what the loops
/// give.
#[derive(Clone, Debug)]
pub struct Prepared {
    /// The plant at the start of the case less its warm-up. It has made no step.
    pub plant: Plant,
    /// Its loops, at rest.
    pub loops: Loops,
    /// The faults of the case.
    pub faults: Faults,
}

/// Prepares `case` for the gate plant. The same case gives the same run.
///
/// # Errors
///
/// The first thing that does not fit, in the order of source, clock, equipment, the faults as they stand in the file, and
/// readings. No plant was made by then.
pub fn prepare(case: &Case) -> Result<Prepared, Refusal> {
    let (day_type, seed, warmup_s) = source(&case.source)?;
    clock(&case.clock, warmup_s)
        .map_err(|reason| Refusal::new(CannotRunClock, "/clock", case.clock.line, reason))?;
    for (number, item) in case.equipment.iter().enumerate() {
        equipment(item).map_err(|reason| {
            Refusal::new(
                PlantMismatch,
                format!("/equipment/{number}"),
                item.line,
                reason,
            )
        })?;
    }
    let faults = Faults::new(case, warmup_s)?;
    if let Some(readings) = &case.readings
        && !readings.changes.is_empty()
    {
        let reason = "the loops of the plant would act on a changed reading too, and its sensors have a noise of their own";
        return Err(Refusal::new(
            CannotApply,
            "/readings",
            readings.line,
            reason,
        ));
    }

    let tuning = Tuning::default();
    #[expect(
        clippy::expect_used,
        reason = "only the plant's defaults are given, and a test makes a plant for each type of day"
    )]
    let plant = Plant::new(
        Params::default(),
        day_type.day(),
        day_type.start(tuning.water),
    )
    .expect("the plant takes its own defaults");
    #[expect(
        clippy::expect_used,
        reason = "only the plant's defaults are given, and every seed is taken"
    )]
    let loops = Loops::new(tuning, seed, &plant).expect("the loops take their own defaults");
    Ok(Prepared {
        plant,
        loops,
        faults,
    })
}

/// The type of day, the seed and the warm-up.
fn source(source: &Source) -> Result<(DayType, u64, i64), Refusal> {
    let source = match source {
        Source::Simulated(simulated) => simulated,
        Source::Recorded(recorded) => {
            let reason = format!("a recorded case, and {PLANT} plays none");
            return Err(Refusal::new(
                PlantMismatch,
                "/source",
                recorded.line,
                reason,
            ));
        }
    };
    let refused = |name, reason| Err(Refusal::new(name, "/source", source.line, reason));
    if source.plant != PLANT {
        let reason = format!("the plant is {PLANT}, and not {}", source.plant);
        return refused(PlantMismatch, reason);
    }
    match &source.identity {
        PlantIdentity::Version(version) if version == VERSION => {}
        PlantIdentity::Version(version) => {
            let reason = format!(
                "the case is for version {version} of the plant, and this one is {VERSION}"
            );
            return refused(PlantMismatch, reason);
        }
        PlantIdentity::Digest(_) => {
            let reason = format!("the plant has the plant_version {VERSION}, and no plant_digest");
            return refused(PlantMismatch, reason);
        }
    }
    let day_type = match source.weather.as_str() {
        "winter" => DayType::Winter,
        "shoulder" => DayType::Shoulder,
        "summer" => DayType::Summer,
        other => {
            let reason = format!("the weather is winter, shoulder or summer, and not {other}");
            return refused(PlantMismatch, reason);
        }
    };
    if source.weather_digest.is_some() {
        let reason = "the weather is a part of the plant, and has no weather_digest".to_owned();
        return refused(PlantMismatch, reason);
    }
    if source.warmup_s % STEP_S != 0 {
        let reason = format!("warmup_s has to be a multiple of {STEP_S}, the plant's step");
        return refused(CannotRunClock, reason);
    }
    let seed = u64::from(source.seed.unwrap_or(0));
    Ok((day_type, seed, source.warmup_s))
}

/// Says why the plant cannot run on `clock` from `warmup_s` before its start on.
fn clock(clock: &Clock, warmup_s: i64) -> Result<(), String> {
    if clock.step_s % STEP_S != 0 {
        return Err(format!(
            "step_s has to be a multiple of {STEP_S}, the plant's step"
        ));
    }
    let local_time = |at_s: i64| {
        let from_the_start = Duration::from_secs(at_s.unsigned_abs());
        let instant = match at_s < 0 {
            true => clock.instant.checked_sub(from_the_start),
            false => clock.instant.checked_add(from_the_start),
        };
        clock.zone.local_time(instant?).ok()
    };
    let (begins_s, last_s) = (-warmup_s, clock.duration_s - 1);
    let Some(begins) = local_time(begins_s) else {
        return Err("no calendar has the time at which the warm-up begins".to_owned());
    };
    let every_hour = (begins_s..last_s).step_by(3_600);
    let is_as_before =
        |at_s| local_time(at_s).is_some_and(|it| it.offset_seconds == begins.offset_seconds);
    if !every_hour.chain([last_s]).all(is_as_before) {
        return Err(
            "the clocks of the time zone change in the case or its warm-up, and each day of the plant has 24 hours"
                .to_owned(),
        );
    }
    match begins.date_time.time() {
        (0, 0, 0) => Ok(()),
        _ => Err(format!(
            "the plant starts at a midnight, and the start less warmup_s is {}",
            begins.date_time
        )),
    }
}

fn equipment(item: &Equipment) -> Result<(), String> {
    let class = match number_of(&item.id) {
        Some(None) => "brick:Air_Handling_Unit",
        Some(Some(_)) => "brick:Variable_Air_Volume_Box",
        None => return Err("the plant has ahu1 and vav1 to vav5".to_owned()),
    };
    if item.class != class {
        return Err(format!("{} of the plant is a {class}", item.id));
    }
    Ok(())
}

/// Which item of the plant has the id: `None` in it is the air handler, and a number that of a box.
fn number_of(id: &str) -> Option<Option<usize>> {
    if id == "ahu1" {
        return Some(None);
    }
    BOXES.iter().position(|its| *its == id).map(Some)
}
