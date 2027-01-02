//! How the points of hundreds of simulated devices change, for the runs that measure the node.
//!
//! - [`mix`] reads which points a device has, how often each kind changes and by how much, and how a reader is to
//!   get it. The crate brings the first mix, `mix.json`: 50 points for each device, which together change 0.428 times a
//!   second. Nobody measured it at a site, and the file says so.
//! - [`plan`] works out when each point of a device changes, and to what, from a seed.
//! - [`rate`] says whether the points of a run changed about as often as the mix has it.
//!
//! # What can be relied on
//!
//! - **The same seed gives the same changes**, on every machine and in whatever order the devices are asked.
//! - **The rates do not drift.** Each change has its time from the beginning of the run, and how late the one before
//!   it was made moves nothing.
//! - **Every change moves a point to another value**, and an analog one by more than its COV_Increment. A reader that
//!   polls can still miss some.
//!
//! Nothing here knows of a socket, a clock or a task. The program `kelva-bench-load` serves the devices and makes each
//! change when it is due.

mod fields;
pub mod mix;
pub mod plan;
pub mod rate;

pub use fields::Mistake;
