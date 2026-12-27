//! What the [turns](super::turns) are made of, which is of the standard library.
//!
//! It has a module of its own so that a test can compile the same turns with the locks of another library, which tries the
//! threads in many orders (`tests/thread_orders.rs`).

pub(super) use std::sync::atomic::{AtomicU64, Ordering};
pub(super) use std::sync::{Mutex, MutexGuard, PoisonError};
