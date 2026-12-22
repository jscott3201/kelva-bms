//! A fault rule of the library, recorded from the frames it gives to the events a reader gets.
//!
//! The rule is AHU-0039: a supply fan that does not do what it is told. It finds a fault when command and
//! status have differed for 15 s, at a period of 5 s. The clock is simulated and nothing sleeps.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

#[path = "../../src/tests/fan.rs"]
mod fan;

mod changes;
mod following;
mod restart;
mod support;
