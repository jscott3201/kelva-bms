//! The gate plant as a whole, by what can be read from it.
//!
//! Every test is here and none in `src/`, because a build for unit tests loads `std`, and with it the maths functions
//! that the plant must not have.

#![allow(clippy::unwrap_used, clippy::panic)]

mod balances;
mod coils;
mod digest;
mod energy;
mod every_plant;
mod made_up;
mod no_airflow;
mod no_std;
mod readable;
mod refusals;
mod time;
mod zones_and_lags;
