//! The gate plant as a whole, by what can be read from it.
//!
//! Every test is here and none in `src/`, because a build for unit tests loads `std`, and with it the maths functions
//! that the plant must not have.

#![allow(clippy::unwrap_used, clippy::panic)]

mod actuator_overrides;
mod balances;
mod boxes;
mod coils;
mod days;
mod defaults;
mod digest;
mod digest_of_the_loops;
mod energy;
mod every_plant;
mod fan_overrides;
mod hours;
mod loops;
mod made_up;
mod no_airflow;
mod no_std;
mod operating_state;
mod points;
mod readable;
mod refusals;
mod refused_steps;
mod run;
mod sensor_overrides;
mod sensors;
mod supply_air;
mod time;
mod tuning;
mod version;
mod zones_and_lags;
