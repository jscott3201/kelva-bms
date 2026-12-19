//! The bottom crate of the site node: what every other crate may use, and nothing else.
//!
//! It depends on no other node crate, and it holds three things only:
//!
//! 1. [`id`]: entity ids and the one register of their prefixes.
//! 2. The clock port, through which the node reads time. Not here yet (AIO-244).
//! 3. The node journal. Not here yet (AIO-79).
//!
//! Anything else needs an issue that says so: a shared crate at the bottom is where unrelated
//! code collects.
//!
//! The design is the configuration and identity note, `docs/design/configuration-identity.md`
//! (AIO-17). Nothing here is a stable surface before 1.0.

pub mod id;
