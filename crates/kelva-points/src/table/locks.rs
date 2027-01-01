//! What the [turns](super::turn) are made of: the locks of the standard library, and the pass of a run.
//!
//! It has a module of its own so that a test can compile the same turns with the locks of another library, which tries the
//! threads in many orders (`tests/thread_orders.rs`).

pub(super) use std::sync::{Mutex, MutexGuard, PoisonError};

pub(super) use kelva_base::supervision::Pass;
