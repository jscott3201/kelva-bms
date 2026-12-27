//! Fault detection: runs library fault rules and records their results.
//!
//! Today it records what one fault rule says of one piece of equipment:
//!
//! 1. [`event`]: what is kept when the answer of a rule changes.
//! 2. [`recorder`]: takes the records of the frames, finds the changes and stores them, on a thread of its
//!    own. Its [`Monitor`](recorder::Monitor) says what the rule says now.
//! 3. [`reader`]: gives the events back, in their order.
//! 4. [`store`]: where they are, which is the journal of the node, and what can go wrong with it.
//! 5. [`journal`]: what an entry of the journal says of an event, and whether the longest one of a rule fits.
//!
//! # Not evaluated is not clear
//!
//! A rule that could not judge has found nothing, and that is no good news. So an answer is always a
//! [`kelva_runtime::frame::Answer`], which has three cases and nothing that turns two of them into one.
//! An event says what the rule said *then*. Whether it still says so only the monitor knows: after a
//! restart, and when no frame comes any more, the last event is still there and nothing is known.
//!
//! There are no cases, no alarms and no severity here yet, and no rule is tried out before it counts
//! (AIO-210).
//!
//! The design is the fault detection note, `docs/design/fault-detection.md` (AIO-16). Nothing here is a
//! stable surface before 1.0.

pub mod event;
pub mod journal;
pub mod reader;
pub mod recorder;
pub mod store;

#[cfg(test)]
mod tests;
