//! Point identity, samples, the latest-value table and the command claim ledger.
//!
//! - [`point`]: what a point is. Its id, its name, the values it takes and how long one lasts. The units that those can be
//!   in, and the conversions between them.
//! - [`sample`]: what is known about one value. How it came, when, and what the device says of it.
//! - [`table`]: the latest sample of every point in memory, the intake that fills it with what devices say, the
//!   handle of a service that publishes points, and what a reader gets.
//! - [`collection`]: from a driver's stream into the table.
//! - [`text`]: text that came from the field, made safe to keep.
//! - [`command`]: the one way by which the node changes anything on a device, and the ledger of it.
//!
//! The design is the driver binding note, `docs/design/driver-binding.md` (AIO-8), and for the
//! ledger the command authority note, `docs/design/command-authority.md` (AIO-15). Nothing here is
//! a stable surface before 1.0.

pub mod collection;
pub mod command;
pub mod point;
pub mod sample;
pub mod table;
pub mod text;
