//! The gate plant of the bench: one air handler and five VAV boxes with their zones, as physics on simulated time, and
//! the loops that control them on sensor readings.
//!
//! [`Plant::advance_to`] moves the plant to a time that it is given. It computes each inner step of 10 s
//! ([`STEP_MS`]) that has ended by then, and asks for the commands once at the beginning of each. Commands go in, and
//! actual positions, temperatures, airflows and heat come out. [`Loops`] make the commands from what the sensors read,
//! and [`DayType`] has three types of day to run them on. [`Points`] are the row that the plant serves, and a fault
//! reaches it through [`Overrides`] and in no other way (`docs/design/simulation-bench.md`, "The gate plant's physics").
//!
//! It is for tests only. Nothing in `crates/` may build with this crate: `scripts/check-bench-containment.py`
//! checks that.
//!
//! # What can be read
//!
//! What is true is all in [`State`], from the start on, before the first step too. Temperatures are in °C, airflow in
//! L/s, heat in kW, and what is open or runs in parts from 0 to 1.
//!
//! | Value | Where | Unit |
//! | --- | --- | --- |
//! | Outdoor, return, mixed and supply air | [`State::outdoor_air`], [`State::return_air`], [`State::mixed_air`], [`State::supply_air`] | °C |
//! | Airflow of the air handler | [`State::airflow`] | L/s |
//! | State of the fan, and its status | [`State::fan`], [`State::fan_status`] | 0 to 1, on or off |
//! | Heat of the fan | [`State::fan_heat`] | kW |
//! | Actual positions of the 13 actuators | [`State::positions`] | 0 to 1 |
//! | Heating and cooling coil: leaving air, heat, limit | [`State::heating`], [`State::cooling`] | °C, kW, [`Limit`] |
//! | Each zone: temperature, airflow of its box, gains | [`Zone::temperature`], [`Zone::airflow`], [`Zone::gains`] | °C, L/s, kW |
//! | Each reheat coil: discharge air, heat, limit | [`Zone::reheat`] | °C, kW, [`Limit`] |
//!
//! The heat of a coil has a sign: it is above 0 when the coil warms the air.
//!
//! What the 19 sensors read of it is in [`Readings`] ([`Loops::readings`]), with their noise. What the loops give and
//! keep is in [`Control`] ([`Loops::control`]): the commands, the setpoints that stand, and each loop.
//!
//! What the plant serves is in [`Points`] ([`Loops::points`]): 62 points with the names and units
//! of the library's point dictionaries, all of one moment. Commands, setpoints, outputs of loops, the occupancy and the
//! operating state are those of the last step that was made, and readings and positions are those at its end. A sensor
//! that has dropped out has no value there. The other values of this page are for a test that wants to know what is true.
//!
//! # An inner step
//!
//! 1. Each zone takes the heat that flowed from the beginning of the step on: gains, envelope and supply air. Its own
//!    temperature counts as it is at the end of the step, so the balance is stable however light the zone is.
//! 2. The fan and the 13 actuators go toward their commands, each with its lag. A stopped fan stands still at once, and
//!    a stuck actuator is where it is stuck. An actuator with a floor moves on underneath, and is at the floor while
//!    that is higher.
//! 3. Return air, mixed air, both coils, fan heat, supply air and the five boxes follow from the balances of that
//!    moment. Only the rise of temperature in each coil has a lag here.
//!
//! So everything that can be read belongs to one moment, the end of the last step. What a command moves in one step
//! reaches the zones in the next.
//!
//! # A step of the loops
//!
//! At the beginning of an inner step, from the readings that stand then, which are those after the step before:
//!
//! 1. The hours say whether the fan runs, which setpoints of the zones stand, and the least opening of the outdoor air
//!    damper. The supply air setpoint follows the outdoor air, and the economizer looks whether that may cool.
//! 2. While the fan is commanded on and reads as running: the heating and the cooling loop of each zone, the airflow
//!    setpoint of its box, and its flow loop.
//! 3. Then the supply air loop, whose one output opens the heating valve, the outdoor air damper and the cooling valve
//!    one after the other. When the occupancy begins, the damper stays where it is, or goes to its least opening if it
//!    stood below that.
//!
//! Otherwise no loop runs: every valve and damper is commanded to 0, and every output, airflow setpoint and integral is
//! 0. So the fan is off at night, and the morning begins with nothing of the evening.
//!
//! # Overrides
//!
//! Each step is given its overrides beside its commands ([`StepInput::overrides`]), and the plant keeps no time of them:
//! one that the next step does not give has ended. What is given holds for the commands, the positions and the water of
//! the step and for the readings at its end, on which the loops act in the next step. [`Overrides`] has all of them. A
//! step that is refused was not made, so no override begins or ends in it.
//!
//! # The same bytes in every run
//!
//! The same start, commands, overrides and time give the same bytes, on x86-64 and on Arm, however the calls are spaced,
//! and with the loops the same tuning and seed. So the plant adds, subtracts, multiplies and divides, and nothing else. The
//! crate is `no_std` without a dependency, so a maths function, a square root or a read of a clock does not compile in
//! it. A build for unit tests or benchmarks loads `std` and would let them in, so the crate has neither, and every test
//! is in `tests/`.
//!
//! `min`, `max`, `clamp` and the `algebraic_` operations do compile and are not used: a limit is a comparison, and a
//! test holds both. Rust leaves the sign of a zero open in the first three. In the others the compiler may fuse a
//! multiplication with an addition, or change their order, so another build could give other bytes. The test also
//! refuses what would bring in code that it does not read, or that only some builds have.
//!
//! [`VERSION`] names the defaults and these bytes with them, so a fault case can say which plant it was written for.
//!
//! # What it leaves out
//!
//! Humidity, the pressure in the ducts, the plants that make the hot and the chilled water, and faults inside
//! equipment such as a fouled coil.

#![no_std]

mod air_loop;
mod balance;
mod box_loops;
mod coil;
mod day;
mod day_type;
mod hours;
mod input;
mod loops;
mod noise;
mod operating_state;
mod overrides;
mod params;
mod pi;
mod plant;
mod points;
mod refusal;
mod sensors;
mod state;
mod tuning;

pub use air_loop::ResetEnd;
pub use box_loops::ZoneControl;
pub use day::{DAY_MS, Day};
pub use day_type::DayType;
pub use hours::{Hours, Period, Setpoints};
pub use input::{Openings, Start, StepInput, Water};
pub use loops::{Control, Loops};
pub use noise::{draw, noise};
pub use overrides::{
    ActuatorOverrides, FanOverrides, Overrides, SensorOverrides, WaterOverride, ZoneOverrides,
};
pub use params::{CoilParams, FAN_MOST_S, Params, ZoneParams};
pub use pi::{LoopState, Pi};
pub use plant::{Moment, Plant};
pub use points::{AIR_HANDLER_POINTS, BOX_POINTS, Point, Points, Value};
pub use refusal::{AdvanceError, OutOfRange, SetupError, TuningError};
pub use sensors::{NoiseSizes, Readings, ZoneReadings};
pub use state::{Coil, Limit, State, Zone};
pub use tuning::Tuning;

/// Which plant this is: what a fault case names as its `source.plant_version`. 16 lower-case hex digits.
///
/// It is a fold over each number of the defaults of [`Params`], [`Tuning`] and [`DayType`], and then over the 62 points after
/// each step of four runs with them: a day of each type, and a winter day in which every override acts once. So it is another
/// one as soon as a default changes, however little and also when no run shows it, or a balance, a loop or an override gives
/// another value in the runs. Nobody raises it by hand: `tests/plant/version.rs` holds it, and prints the new one when it is red.
pub const VERSION: &str = "c5cb864223b2cb1d";

/// How many zones the plant has, each with a VAV box of its own.
pub const ZONES: usize = 5;

/// The length of an inner step, in milliseconds.
pub const STEP_MS: u64 = 10_000;

/// The length of an inner step, in seconds.
pub const STEP_S: f64 = 10.0;

/// Where a value that follows `to` with a lag is at the end of an inner step that it began at `from`.
///
/// The step is implicit, so it never goes past `to`, however short the time constant is: with 0 s the value is there
/// at the end of the step. What moves between 0 and 1 never leaves that range.
fn lagged(from: f64, to: f64, time_constant_s: f64) -> f64 {
    from + STEP_S / (time_constant_s + STEP_S) * (to - from)
}
