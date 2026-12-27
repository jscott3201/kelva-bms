//! The clock that the bench steps, and the reads of a clock that the gate finds in the node.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod direct_reads;
mod lockstep;
