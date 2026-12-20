//! Point identity, samples, the latest-value table and the command claim ledger.
//!
//! - [`point`]: what a point is. Its id, its name, the values it takes and how long one lasts.
//! - [`sample`]: what is known about one value. How it came, when, and what the device says of it.
//! - [`table`]: the latest sample of every point in memory, the one intake that fills it, and what
//!   a reader gets.
//! - [`collection`]: from a driver's stream into the table.
//! - [`text`]: text that came from the field, made safe to keep.
//!
//! The command claim ledger is not here yet (AIO-71).
//!
//! The design is the driver binding note, `docs/design/driver-binding.md` (AIO-8), and for the
//! ledger the command authority note, `docs/design/command-authority.md` (AIO-15). Nothing here is
//! a stable surface before 1.0.

pub mod collection;
pub mod point;
pub mod sample;
pub mod table;
pub mod text;
