//! The check of the configuration file, from the bytes to what the node would start with.
#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod accepted;
mod fixture;
mod hostile;
mod properties;
mod reading;
mod refused_fields;
mod refused_references;
mod refused_whole;
