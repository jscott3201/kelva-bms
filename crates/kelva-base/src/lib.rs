//! The bottom crate of the site node: what every other crate may use, and nothing else.
//!
//! It depends on no other node crate, and it holds four things only:
//!
//! 1. [`id`]: entity ids and the one register of their prefixes.
//! 2. [`clock`]: the clock port, the one way the node reads time.
//! 3. `store`: the one SQLite file that the node's crates share, what a change to it may be believed, and
//!    the count of the node's starts. It is there with the feature `store`.
//! 4. The node journal. Not here yet (AIO-79).
//!
//! Anything else needs an issue that says so: a shared crate at the bottom is where unrelated
//! code collects.
//!
//! The design is the configuration and identity note, `docs/design/configuration-identity.md`
//! (AIO-17). Nothing here is a stable surface before 1.0.

pub mod clock;
pub mod id;
#[cfg(feature = "store")]
pub mod store;
