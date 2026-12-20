//! The command path: the one way by which the node changes anything on a device.
//!
//! Somebody asks for a [write](WriteRequest). It becomes a [`Claim`] in the ledger, and only then a request
//! to the device. The claim says what was sent, what the device reported after, and how the write ended.
//!
//! # What a caller gets
//!
//! What came of a write is its [`Outcome`], and whether anything that writes went out is in [`Sent`]. An
//! outcome never says more than was read back from the device:
//!
//! | Outcome | In force | What is known |
//! | --- | --- | --- |
//! | applied | yes | the value was read in its slot, and no stronger slot was in use |
//! | shadowed | yes | the value was read in its slot, and a stronger slot decides |
//! | refused | no | nothing that writes was sent |
//! | failed | no | something was or may have been sent, and the value is not in its slot |
//! | unknown | until its slot was read | something was or may have been sent, and the device did not say more |
//!
//! Every request is kept, also one that was refused. No claim is ever deleted.
//!
//! The design is the command authority note, `docs/design/command-authority.md` (AIO-15).

mod claim;
mod level;
mod request;
mod settings;

pub use claim::{
    Answered, Attempt, BootId, Claim, ClaimState, EndCause, Ending, Failed, Hold, Made, NotABootId,
    Orphan, Outcome, Refusal, Refused, Sent, Slot,
};
pub use level::{Confirmation, Level, LevelTable, TableRefused};
pub use request::{
    AskedEnd, DEFAULT_LEASE, LONGEST_LEASE, NotAKey, NotAName, PersonName, ReleaseRequest,
    RequestKey, WriteRequest, Writer,
};
pub use settings::{Boot, CommandSettings, LedgerError, StartRefused};
