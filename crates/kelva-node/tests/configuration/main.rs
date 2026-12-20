//! The configuration file: what the check takes and refuses, and `kelva-node --check` as a process.
#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod accepted;
mod command;
mod fixture;
mod guide;
mod hostile;
mod properties;
mod reading;
mod refused_fields;
mod refused_references;
mod refused_whole;
mod simulated;
