//! The bottom crate of the site node: what every other crate may use, and nothing else.
//!
//! It depends on no other node crate, and it holds these things only:
//!
//! 1. [`id`]: entity ids, the one register of their prefixes, and what has the form of an id.
//! 2. [`clock`]: the clock port, the one way the node reads time, the name of a run of the boot clock, and the one
//!    answer to whether the time of day can be trusted.
//! 3. `store`: the one SQLite file that the node's crates share, what a change to it may be believed, and
//!    the count of the node's starts. It is there with the feature `store`.
//! 4. [`digest`] and [`site_revision`]: what names content that never changes, and how a record cites
//!    the site configuration it relied on. The site revisions themselves are in `kelva-model`.
//! 5. [`text`]: which characters of a text from outside are unsafe, and which cannot be seen.
//! 6. `journal`: the one append-only record of what happened on the node and who did it, to which each crate
//!    appends in its own changes, and which each reads from a cursor of its own. Each crate has one closed list of the
//!    kinds that it writes, with a schema of each. It is there with the feature `store` too.
//! 7. `cases`: a test of what turns on time, written as rows on a clock that the test steps. For tests only: it is
//!    there with the feature `simulated-clock`, as that clock is.
//! 8. [`supervision`]: what a part of the node declares of how it is supervised, the heartbeat by which it shows that it
//!    is alive, the states that it goes through, and the fence that keeps a start of it that is over from commanding. The
//!    supervisor itself is in `kelva-node`. The faults that a test puts into a part are there with the feature
//!    `fault-injection`.
//! 9. `time_zone`: the site's time zone, which of the two copies of the zone data its rules come from, and what the
//!    local time is at an instant. It is there with the feature `time-zone`.
//! 10. [`redacted`]: the two types for what may never be in the log, an error or a panic: a secret, and what is
//!     personal, such as the name of a person.
//! 11. `meter`: the one registry of what the node uses itself, such as the bytes that each writer puts on the disk, and
//!     how each number was found. It is there with the feature `store`.
//! 12. [`settings`]: the one register of what a site may want to tune: each setting with its default, its bounds and who
//!     may change it. No value that somebody has set is here.
//! 13. [`told_state`]: the one rule that tells a trouble once when it begins and once when it is over, however often it
//!     comes and goes in between. What the states are, and what becomes of the telling, is its caller's.
//! 14. [`strict_json`]: the one reader for JSON that a person wrote, which gives each key and value with its line and
//!     tells of a key that is there twice.
//!
//! Anything else needs an issue that says so: a shared crate at the bottom is where unrelated
//! code collects.
//!
//! The design is the configuration and identity note, `docs/design/configuration-identity.md`
//! (AIO-17). Nothing here is a stable surface before 1.0.

#[cfg(any(test, feature = "simulated-clock"))]
pub mod cases;
pub mod clock;
pub mod digest;
pub mod id;
#[cfg(feature = "store")]
pub mod journal;
#[cfg(feature = "store")]
pub mod meter;
pub mod redacted;
pub mod settings;
pub mod site_revision;
#[cfg(feature = "store")]
pub mod store;
pub mod strict_json;
pub mod supervision;
pub mod text;
#[cfg(feature = "time-zone")]
pub mod time_zone;
pub mod told_state;
