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
//! # What must never happen, and what keeps it from happening
//!
//! **A write without a claim on the disk.** The [`CommandPath`] owns the only write half of the driver, and
//! it makes an order to write in one place: behind the commit of the claim. When nobody knows whether the
//! claim is stored, nothing is sent either.
//!
//! **A write that is sent twice.** An order is made from a request and never from the ledger. A claim that is
//! found there, after a start or for the same key, is read or released and not written. The driver lets one
//! request through for each order, and holds back what its stack would send again.
//!
//! **A write or a release to another device.** The driver asks for the name of the device together with the
//! slot, right before it sends, and lets nothing through once another one was found. A claim whose device was
//! lost counts as [unconfirmed](ClaimState::Unconfirmed) until its slot was read on the right one. A release
//! goes to the [place](Hold::place) that the claim was written to, wherever its point is now.
//!
//! **A release that empties a slot with somebody else's value.** Each try reads the slot first, and is sent
//! only when the slot holds exactly what the device reported after the node's write, or what was sent when
//! it did not report. A slot without a claim is [listed](Commands::orphans) and left alone.
//!
//! **A claim in force that the node does not know of, or one that the ledger does not have, without a sign.**
//! Every claim that is not over is taken up at the start, and one that cannot be read keeps the command path
//! from starting. A later claim takes the place of the one before in one transaction. A state that is not on
//! the disk says so in [`Claim::is_recorded`], and [`Commands::storage_error`] says why.
//!
//! **An outcome that says more than was read back.** Applied and shadowed are said only when the value was
//! read in the slot after the write. Without an answer the outcome stays unknown, until the slot was read at
//! a time when the write cannot land any more.
//!
//! # What nobody can rule out
//!
//! A device has no way to change a slot only if it still holds a certain value. So the node cannot see what
//! somebody does between its last read and its request, which is a few seconds at most. It cannot tell its
//! own value from the same value of somebody else either. A request that a network holds back for longer than
//! the driver [expects](kelva_drivers::contract::WriteHalf::in_flight) lands after its claim is over: a value
//! is then listed as one without a claim, and an emptied slot shows as a claim that was lost.
//!
//! The design is the command authority note, `docs/design/command-authority.md` (AIO-15).

mod check;
mod claim;
mod handle;
mod held;
mod ledger;
mod level;
mod path;
mod request;
mod settings;
mod verdict;

pub use claim::{
    Answered, Attempt, BootId, Claim, ClaimState, EndCause, Ending, Failed, Hold, Made, NotABootId,
    Orphan, Orphans, Outcome, Refusal, Refused, Sent, Slot, UnreadableClaim,
};
pub use handle::{Answer, Commands, ReleaseRefused, Stopped};
pub use level::{Confirmation, Level, LevelTable, TableRefused};
pub use path::CommandPath;
pub use request::{
    AskedEnd, DEFAULT_LEASE, LONGEST_LEASE, NotAKey, NotAName, PersonName, ReleaseRequest,
    RequestKey, WriteRequest, Writer,
};
pub use settings::{Boot, CommandSettings, LedgerError, StartRefused};
