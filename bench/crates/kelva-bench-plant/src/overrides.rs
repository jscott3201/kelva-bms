//! The overrides: how a fault reaches the plant from outside.
//!
//! They are given for one inner step, beside its commands ([`crate::StepInput::overrides`]), and hold for the commands,
//! the positions and the water of that step and for the readings at its end. One that the next step does not give has
//! ended, so whoever gives them keeps the times.
//!
//! | On | Override | What it does |
//! | --- | --- | --- |
//! | A sensor | [`SensorOverrides::biased`] | Adds this much to the reading, and an airflow below 0 then reads 0 |
//! | A sensor | [`SensorOverrides::noisy`] | Adds noise with a size and a seed of its own, beside that of the sensor |
//! | A sensor | [`SensorOverrides::frozen`] | Gives the last number that the sensor gave before |
//! | A sensor | [`SensorOverrides::dropped_out`] | There is no reading |
//! | The fan | [`FanOverrides::held`] | The command is this one, and it is served |
//! | The fan | [`FanOverrides::stopped`] | It stands still at once, whatever the command |
//! | The fan | [`FanOverrides::status`] | The status reads so, whatever the fan does |
//! | An actuator | [`ActuatorOverrides::held`] | The command is this one, and it is served |
//! | An actuator | [`ActuatorOverrides::stuck`] | The position is this one |
//! | An actuator | [`ActuatorOverrides::floor`] | The position is never below this one |
//! | The water | [`WaterOverride::at`] | The water has this temperature |
//!
//! Several on one sensor: bias and noise are added, then it is frozen, then it drops out. So a frozen sensor gives one
//! number for as long as it is frozen. An airflow is cut at 0 once, after its own noise, the bias and the added noise are
//! summed.
//!
//! Several on one actuator: the command is held, then it is stuck or goes on with its lag, then the floor holds it up.
//!
//! Each number is checked where an override is made, so one that exists can be given in any step. The one exception is
//! a temperature of the water that is finite and that the plant does not take: the step refuses it
//! ([`crate::Water::check`]). No override hides a wrong number: the commands and the water that a step is given are
//! checked as if it had none.

use crate::noise::noise;
use crate::refusal::{FINITE, OutOfRange, in_range, opening};
use crate::{Openings, ZONES};

/// The most that a bias adds or takes off, and the largest size of an added noise, in the unit of the sensor.
const MOST: f64 = 1_000.0;

/// How far the number of the signal of an added noise is from that of its sensor. So it is another noise even with the
/// seed of the run.
const ADDED_SIGNAL: u64 = 1_000;

/// All the overrides of one inner step. The default is none.
///
/// ```
/// use kelva_bench_plant::{
///     DayType, Loops, Overrides, Params, Plant, SensorOverrides, StepInput, Tuning, Value,
/// };
///
/// const HOUR_MS: u64 = 3_600_000;
/// let (tuning, winter) = (Tuning::default(), DayType::Winter);
/// let mut plant = Plant::new(Params::default(), winter.day(), winter.start(tuning.water))?;
/// let mut loops = Loops::new(tuning, 7, &plant)?;
///
/// // From 09:00 to 10:00 the sensor of the supply air reads 3 K too high.
/// let mut fault = Overrides::default();
/// fault.supply_air = SensorOverrides::default().biased(3.0)?;
/// plant.advance_to(10 * HOUR_MS, |moment| {
///     let begun = moment.time_of_day_ms >= 9 * HOUR_MS;
///     let overrides = if begun { fault } else { Overrides::default() };
///     StepInput { overrides, ..loops.input(moment) }
/// })?;
///
/// // The loop holds what it reads at its setpoint, so the air itself is too cold.
/// let row = loops.points(plant.moment());
/// let read = row.iter().find(|(_, point, _)| point.name == "Supply_Air_Temperature_Sensor");
/// let Some((None, _, Some(Value::Real(read)))) = read else { unreachable!() };
/// assert!((read - plant.state().supply_air - 3.0).abs() < 1.0);
/// assert!((read - loops.control().supply_air_setpoint).abs() < 1.0);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Overrides {
    /// The sensor of the outdoor air.
    pub outdoor_air: SensorOverrides,
    /// The sensor of the return air.
    pub return_air: SensorOverrides,
    /// The sensor of the mixed air.
    pub mixed_air: SensorOverrides,
    /// The sensor of the supply air.
    pub supply_air: SensorOverrides,
    /// The sensors of each zone and its box.
    pub zones: [ZoneOverrides; ZONES],
    /// The fan, its command and its status.
    pub fan: FanOverrides,
    /// The 13 actuators and their commands.
    pub actuators: Openings<ActuatorOverrides>,
    /// The water of the heating coil and of the reheat coils.
    pub hot_water: WaterOverride,
    /// The water of the cooling coil.
    pub chilled_water: WaterOverride,
}

/// The overrides of the sensors of one zone and its box.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ZoneOverrides {
    /// The sensor of the zone temperature.
    pub temperature: SensorOverrides,
    /// The sensor of the airflow.
    pub airflow: SensorOverrides,
    /// The sensor of the discharge air.
    pub discharge_air: SensorOverrides,
}

/// The overrides of one of the 19 sensors. The default is none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SensorOverrides {
    bias: Option<f64>,
    /// The size and the seed.
    noise: Option<(f64, u64)>,
    frozen: bool,
    dropout: bool,
}

impl SensorOverrides {
    /// With `bias` added to the reading, from -1,000 to 1,000 in the unit of the sensor (K for a temperature, or L/s).
    /// Each step may give another one, so a drift is a bias that grows.
    ///
    /// It goes on the reading with its noise, before an airflow is cut at 0. So an airflow that the bias takes below 0
    /// reads 0, and in a box without air the noise goes below the bias as often as above it.
    ///
    /// # Errors
    ///
    /// When `bias` is no number or out of that range.
    pub fn biased(self, bias: f64) -> Result<Self, OutOfRange> {
        in_range("bias of a sensor", None, bias, (-MOST, MOST))?;
        Ok(Self {
            bias: Some(bias),
            ..self
        })
    }

    /// With noise added to the reading, beside that of the sensor. `size` is its standard deviation, from 0 to 1,000 in
    /// the unit of the sensor.
    ///
    /// # Errors
    ///
    /// When `size` is no number or out of that range.
    pub fn noisy(self, size: f64, seed: u64) -> Result<Self, OutOfRange> {
        in_range("size of an added noise", None, size, (0.0, MOST))?;
        Ok(Self {
            noise: Some((size, seed)),
            ..self
        })
    }

    /// Frozen: the sensor repeats the last number that it gave. That is the one of the step before, or the one from
    /// before a dropout when it gave none since.
    pub fn frozen(self) -> Self {
        Self {
            frozen: true,
            ..self
        }
    }

    /// Dropped out: the sensor gives nothing, and its point has no value. The loops go on with the last number that it
    /// gave, as a controller does that holds its last value.
    pub fn dropped_out(self) -> Self {
        Self {
            dropout: true,
            ..self
        }
    }

    /// The reading after inner step number `step` with bias and noise, when the sensor itself reads `own`. `signal` is
    /// the number of the sensor.
    pub(crate) fn added_to(&self, own: f64, signal: u64, step: u64) -> f64 {
        let biased = self.bias.map_or(own, |bias| own + bias);
        self.noise.map_or(biased, |(size, seed)| {
            biased + size * noise(seed, ADDED_SIGNAL + signal, step)
        })
    }

    /// Whether the sensor gives no new number.
    pub(crate) fn gives_nothing_new(&self) -> bool {
        self.frozen || self.dropout
    }

    /// Whether the sensor gives no number at all.
    pub(crate) fn gives_nothing(&self) -> bool {
        self.dropout
    }
}

/// The overrides of the fan. The default is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FanOverrides {
    /// The command, on or off, in place of the one that is given. The loops go by the hours and by the status that they
    /// read, so they do not follow it.
    pub held: Option<bool>,
    /// Whether the fan stands still, from this step on and without its lag. When this ends, it goes on from standing,
    /// with its lag.
    pub stopped: bool,
    /// What the status reads, on or off.
    pub status: Option<bool>,
}

/// The overrides of one of the 13 actuators and of its command. The default is none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ActuatorOverrides {
    held: Option<f64>,
    stuck: Option<f64>,
    floor: Option<f64>,
}

impl ActuatorOverrides {
    /// With its command held at `command`, from 0 to 1. The loop behind it goes on.
    ///
    /// # Errors
    ///
    /// When `command` is no number or out of that range.
    pub fn held(self, command: f64) -> Result<Self, OutOfRange> {
        opening("held command", None, command)?;
        Ok(Self {
            held: Some(command),
            ..self
        })
    }

    /// Stuck at `position`, from 0 to 1. When this ends, the actuator goes on from there, with its lag.
    ///
    /// # Errors
    ///
    /// When `position` is no number or out of that range.
    pub fn stuck(self, position: f64) -> Result<Self, OutOfRange> {
        opening("stuck position", None, position)?;
        Ok(Self {
            stuck: Some(position),
            ..self
        })
    }

    /// Never below `position`, from 0 to 1, as one that leaks. Its lag goes on underneath, so when this ends, the
    /// actuator is where it would have been.
    ///
    /// # Errors
    ///
    /// When `position` is no number or out of that range.
    pub fn floor(self, position: f64) -> Result<Self, OutOfRange> {
        opening("floor of a position", None, position)?;
        Ok(Self {
            floor: Some(position),
            ..self
        })
    }

    /// The command that is served, when `given` is the one that was given.
    pub(crate) fn served(&self, given: f64) -> f64 {
        self.held.unwrap_or(given)
    }

    /// Where the actuator is, without a floor, when its lag brings it to `lagged`.
    pub(crate) fn underneath(&self, lagged: f64) -> f64 {
        self.stuck.unwrap_or(lagged)
    }

    /// Where the actuator is, when it is at `underneath` without a floor.
    pub(crate) fn position(&self, underneath: f64) -> f64 {
        match self.floor {
            Some(floor) if underneath < floor => floor,
            _ => underneath,
        }
    }
}

/// The override of the hot or of the chilled water. The default is none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WaterOverride {
    temperature: Option<f64>,
}

impl WaterOverride {
    /// The water has this `temperature`, °C.
    ///
    /// # Errors
    ///
    /// When `temperature` is not finite. One that the plant does not take is refused by the step that it is given in.
    pub fn at(temperature: f64) -> Result<Self, OutOfRange> {
        in_range("temperature of the water", None, temperature, FINITE)?;
        Ok(Self {
            temperature: Some(temperature),
        })
    }

    /// The temperature of the water in the step, when `given` is the one that was given.
    pub(crate) fn of(&self, given: f64) -> f64 {
        self.temperature.unwrap_or(given)
    }
}
