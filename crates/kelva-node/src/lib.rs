//! The Kelva site node: the one crate that puts the others together.
//!
//! - [`configuration`]: the configuration file and its check.
//! - [`head`]: the site that the store has, and how a start makes it say what the configuration file does.
//! - [`look_ahead`](mod@look_ahead): what a start would do with a configuration file, said before one.
//! - [`node`]: starts the parts of a node from a checked configuration, watches them and stops them.
//!
//! The design is the configuration and identity note, `docs/design/configuration-identity.md` (AIO-17),
//! and the node lifecycle note, `docs/design/node-lifecycle-security.md` (AIO-177). Nothing here is a
//! stable surface before 1.0.

// `scripts/check-profiles.py` reads the root manifest alone. The compiler knows what the build came to. The binary asks
// for itself, because Cargo can build it in another way than this library.
#[cfg(not(panic = "unwind"))]
compile_error!(
    "this build aborts on a panic. A part of the node that panics would then end the process before the other parts can \
     do anything about the values that the node holds on devices. Leave `panic` at \"unwind\" in the profile, in \
     `.cargo/config.toml`, in `CARGO_PROFILE_*_PANIC` and in `RUSTFLAGS`"
);

pub mod configuration;
pub mod head;
pub mod look_ahead;
pub mod node;
