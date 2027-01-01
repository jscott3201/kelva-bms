//! What the [turns](super::turn) are made of, which is of the standard library.
//!
//! It has a module of its own so that a test can compile the same turns with the locks of another library, which tries the
//! threads in many orders (`docs/testing.md`, "Thread orders").

pub(super) use std::sync::{Mutex, MutexGuard, PoisonError};
