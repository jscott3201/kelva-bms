//! The one API of the node: HTTP and JSON, and the event stream.
//!
//! - [`serve()`]: serves the API on a loopback address until it is told to stop.
//! - [`catalog`]: every operation, as data. The routes and the OpenAPI document come from it.
//! - [`openapi`]: writes the OpenAPI document, which is checked in as `openapi.json` beside this crate.
//!
//! It reads points and fault events, and follows both. Commands are not here yet (AIO-72), nor are sign-in,
//! roles and the agent interface.
//!
//! # Serving it
//!
//! ```no_run
//! use kelva_api::{State, WatchedRule, serve};
//! # use kelva_base::{clock::Clock, id::EquipmentId};
//! # use kelva_faults::{reader::EventReader, recorder::Recording};
//! # use kelva_points::table::Intake;
//! # async fn start(
//! #     clock: Clock,
//! #     intake: Intake,
//! #     file: &std::path::Path,
//! #     equipment: EquipmentId,
//! #     recording: Recording,
//! #     stop: tokio::sync::oneshot::Receiver<()>,
//! # ) -> Result<(), Box<dyn std::error::Error>> {
//! let state = State {
//!     clock,
//!     points: intake.latest_values(),
//!     events: EventReader::open(file)?,
//!     rules: vec![WatchedRule {
//!         rule: "AHU-0039".to_owned(),
//!         equipment,
//!         monitor: recording.monitor(),
//!     }],
//! };
//! let listener = tokio::net::TcpListener::bind("127.0.0.1:8470").await?;
//! let stop = async {
//!     let _ = stop.await;
//! };
//! serve(listener, state, stop).await?;
//! # Ok(())
//! # }
//! ```
//!
//! # What an answer never does
//!
//! An answer never makes an old, missing or unjudged value look like a good one:
//!
//! - Only a point whose quality is ok has a `value`. Any other has at most a `last_good`, with its own age.
//! - A fault rule says `fault`, `clear` or `not_evaluated`, and there is no field with a yes or no. What an
//!   event says is what the rule said then. What it says now comes from its monitor, and can be unknown.
//! - A stream ends, with a reason, when it can no longer stand by what it said.
//!
//! # The layers
//!
//! A request goes through the door, which lets no foreign web page in, to the handler of its operation. That
//! reads the request and calls one function that knows nothing of HTTP. The agent interface will call the
//! same functions.
//!
//! The design is the API and agent interface note, `docs/design/api-agent-interface.md` (AIO-18). Nothing here
//! is a stable surface before 1.0.

mod answer;
mod app;
mod body;
pub mod catalog;
mod door;
mod event_id;
mod http;
mod limits;
pub mod openapi;
mod place;
mod problem;
mod serve;
mod stream;

pub use app::{State, WatchedRule};
pub use problem::Code;
pub use serve::{ServeError, serve};

#[cfg(test)]
mod tests;
