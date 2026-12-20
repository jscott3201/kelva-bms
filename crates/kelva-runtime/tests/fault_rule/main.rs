//! A fault rule of the library, run from the point table to the record of each frame.
//!
//! The rule is AHU-0039: a supply fan that does not do what it is told. It compares the fan's command
//! with its status, and reports a fault when they have differed for 15 s. Every test moves a simulated
//! clock and none of them sleeps.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod answers;
mod gate;
mod properties;
mod queue;
mod support;
mod time;
mod vectors;
