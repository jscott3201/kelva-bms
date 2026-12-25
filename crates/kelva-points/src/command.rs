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
//! **A write that nobody wants any more.** A part of the node may hang with a request, and is given up. So each start of
//! a part has a [handle of its own](NodeCommands::for_part), and an order through one whose part is over is
//! [refused](Refusal::PartEnded) when its turn comes. A release passes: it takes away what the part has left.
//!
//! **A write or a release to another device.** The driver asks for the name of the device together with the
//! slot, right before it sends, and lets nothing through once another one was found. A claim whose device was
//! lost counts as [unconfirmed](ClaimState::Unconfirmed) until its slot was read on the right one. A release
//! goes to the [place](Hold::place) that the claim was written to, wherever its point is now.
//!
//! **A write or a release to a device that is not on the loopback interface.** Until v0.6 Command closes, such a
//! write is [refused](Refusal::NotOnLoopback), by the address that the device has in the driver's settings. A claim
//! whose device is somewhere else now is neither read nor released. It stays open, and goes on as soon as the node
//! starts with the device on loopback again. Reads are not concerned.
//!
//! **A release that empties a slot with somebody else's value.** Each try reads the slot first, and is sent
//! only when the slot holds exactly the value that was sent or what the device reported after it. Until the
//! claim was seen in its slot, the values of the claim before are the node's as well. A slot without a claim is
//! [listed](Commands::orphans) and left alone.
//!
//! **A value of the node that stays without a claim.** A request may be carried out late, for as long as the
//! driver [says](kelva_drivers::contract::WriteHalf::in_flight). So a claim is over only once its slot was read
//! without a value of the node at a time when neither its write nor a release of it can land any more. Until
//! then nothing new is written to the slot. Whoever ends a claim in whose place a later one may be ends it for
//! good: it does not come back when the later one never landed.
//!
//! **A claim in force that the node does not know of, or one that the ledger does not have, without a sign.**
//! Every claim that is not over is taken up at the start. One that cannot be read is
//! [listed](Commands::unreadable_claims) and left to a person, and nothing new is written to its point. A later
//! claim takes the place of the one before in one transaction, and only in the same slot at the same place. A
//! state that is not on the disk says so in [`Claim::is_recorded`], and [`Commands::storage_error`] says why. There is
//! no error while the store is only slow.
//!
//! **A claim that ends because the clock is not right yet.** After a restart of the machine only a trusted time of day
//! can tell how much of a claim's time is left, and a time service needs a while for it. So as long as the node
//! [waits for its clock](kelva_base::clock::trust::BootWait), it is undecided how long a claim from before lasts, and
//! nothing is written to its slot for the sake of time. Everything that needs no time of day goes ahead: a new write, a
//! release, an end that was decided before, a claim of this run, and what is read in the slot. When the wait is over,
//! every undecided claim is judged by one reading of the clock. None gets more time than it had at the beginning.
//!
//! The wait ends in any case. The clock's own wait is two minutes at most. If nobody says that it is over, because what
//! looks at the clock hangs, the [`CommandPath`] stops waiting ten minutes after it was opened, and says so in the log. No
//! trusted clock is there then, so every claim that is still undecided is released.
//!
//! **An end that waits for the disk.** An end is stored before anything is sent for it. So on a healthy disk the last of
//! many ends goes after the changes of all of them. For a slow one the ends that are due wait about a second, all of them
//! together. While the disk fails, is busy or slow, or never answers, claims end from memory. No claim is made while it
//! fails or never answers. While it is only busy or slow each new write is still tried, after the ends that are due.
//!
//! **An end that waits for a device.** Right before each call to the device, every release that waits is decided
//! and stored, all in one change. So it waits for one call at most, however many requests wait, and a node that
//! stops after that goes on with it when it starts again. The first try for a release that somebody waits for, the
//! tries for other claims that are to end and the reads of slots take turns at the device. So none of the three
//! keeps another away, however much people write and release.
//!
//! **An outcome that says more than was read back.** Applied and shadowed are said only when the value was
//! read in the slot after the write. Without an answer, or when the slot does not show a write that the device
//! accepted, the outcome stays unknown until the slot was read at a time when the write cannot land any more.
//!
//! # What nobody can rule out
//!
//! A device has no way to change a slot only if it still holds a certain value. So the node cannot see what
//! somebody does between its last read and its request, which is a few seconds at most. It cannot tell its
//! own value from the same value of somebody else either. A request that a network holds back for longer than
//! the driver expects lands after its claim is over: a value is then listed as one without a claim, and an
//! emptied slot shows as a claim that was lost.
//!
//! A device may store another number than it was sent. The first read after its answer tells which, if that
//! read comes in time. The number may still be the one of another system that wrote in between, so it does
//! not prove that the write has landed: the claim is in force at once, but for as long as the write may be on
//! its way a new one is refused and a release stays [ending](ClaimState::Ending). That is 6 seconds by
//! default, after each write on a device that rounds and after a start of the node. If no read tells the
//! number in time, nobody can tell it from one of another system. The claim ends as [replaced by another
//! writer](EndCause::ReplacedByAnotherWriter), which says when that can be, and the slot is listed as one
//! without a claim.
//!
//! The design is the command authority note, `docs/design/command-authority.md` (AIO-15).

mod check;
mod claim;
mod footprint;
mod handle;
mod held;
mod ledger;
mod level;
mod loopback;
mod path;
mod request;
mod settings;
mod told;
mod verdict;

pub use claim::{
    Answered, Attempt, Claim, ClaimState, EndCause, Ending, Failed, Hold, Made, Orphan, Orphans,
    Outcome, Refusal, Refused, Sent, Slot, UnderWay, UnreadableClaim,
};
pub use footprint::ClaimsFootprint;
pub use handle::{Answer, Commands, LossRefused, NodeCommands, ReleaseRefused};
pub use ledger::SHAPE as LEDGER_SHAPE;
pub use level::{Confirmation, Level, LevelTable, TableRefused};
pub use path::CommandPath;
pub use request::{
    AskedEnd, DEFAULT_LEASE, LONGEST_LEASE, NotAKey, NotAName, PersonName, ReleaseRequest,
    RequestKey, WriteRequest, Writer,
};
pub use settings::{Boot, CommandSettings, LedgerError, StartRefused};
