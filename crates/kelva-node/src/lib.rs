//! The Kelva site node: the one crate that puts the others together.
//!
//! Today it holds the [`configuration`] file and its check. Starting the parts of a node from a checked
//! configuration comes next (AIO-451).
//!
//! The design is the configuration and identity note, `docs/design/configuration-identity.md` (AIO-17),
//! and the node lifecycle note, `docs/design/node-lifecycle-security.md` (AIO-177). Nothing here is a
//! stable surface before 1.0.

pub mod configuration;
