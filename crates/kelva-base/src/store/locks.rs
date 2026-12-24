//! The locks that the [queue](super::queue) is made of, which are those of the standard library.
//!
//! They have a module of their own so that a test can compile the same queue with others, which try its threads in many
//! orders (`tests/thread_orders.rs`).

pub(super) use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
