//! Reads a fault case: which faults a simulated building has, on what, and from when to when. And puts them on the gate
//! plant of the bench ([`gate_plant`]).
//!
//! The format is `ocl/fault-case/v1` of the Open Control Library, which defines it in its note
//! `fault-lab-cases-labels-and-scores.md` and has a schema and a reader of its own in `tools/fault_lab/`. They are younger
//! than the library commit that this repository pins, so this reader follows the merged note, and the test on the
//! library's own examples comes with the pin (AIO-1292). The units of points are those of the pinned dictionaries. The
//! bench's part is in `docs/design/simulation-bench.md`, "The adapter and the devices" (AIO-1302).
//!
//! ```
//! use kelva_bench_fault_case::{Case, ErrorName};
//!
//! let error = Case::parse(b"{\n  \"schema\": \"ocl/fault-case/v2\"\n}").unwrap_err();
//! assert_eq!((error.name, error.pointer.as_str(), error.line), (ErrorName::WrongSchema, "/schema", 2));
//! ```
//!
//! # What is refused
//!
//! A case file comes from outside. [`Case::read`] opens that one file and none that it names, reads at most one byte more
//! than a case may have, and stops at the first mistake with a [`CaseError`]: its name in the format, the place as a JSON
//! Pointer and as a line, and what was expected. The order is that of the format's reader:
//!
//! 1. The size, then what `kelva_base::strict_json` finds, which is all `not-json`.
//! 2. The schema.
//! 3. In the whole file, what gives the answer away: the id of a fault rule in a text or a key, and a key of a label file.
//!    A key that is too long is found here too.
//! 4. The fields from top to bottom. One that the format does not know is refused, and so is one in the wrong place.
//!
//! # What is not checked
//!
//! - **Whether a plant can do it.** The reader knows no plant. A runner refuses what its plant does not have, before the
//!   first step: for the gate plant that is the module [`gate_plant`], which puts the faults of a case on it. That the size
//!   of a fault is in the unit of its point is checked here, for every plant.
//! - **What is only passed on.** Nothing acts on `context`, `offered_fix` and the facts of the equipment. Their fields, types
//!   and bounds are checked. Three things are left to the library's reader, although the dictionaries are at hand: whether
//!   the line that `replaces` names is there and was known earlier, the unit of a fix, and whether a dictionary has the
//!   point of a fact, in that unit.
//!
//! A text that people read goes by `kelva_base::text`, which is not quite what the format's reader calls printable: see
//! [`ErrorName::BadValue`].

mod case;
mod error;
pub mod gate_plant;
mod kind;
mod read;
#[cfg(test)]
mod tests;
mod units;

pub use case::{
    Amount, Case, Change, Clock, ContextKind, ContextLine, Equipment, Fact, Fault, Form, Interval,
    OfferedFix, Part, Period, PlantIdentity, Quantity, Readings, Recorded, SeenBy, Simulated,
    Source,
};
pub use error::{CaseError, ErrorName};
pub use kind::{ActsOn, Kind};
pub use units::Unit;
