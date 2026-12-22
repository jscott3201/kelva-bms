//! A claim: one write from its request to its end, with what was seen on the device.

use std::error::Error;
use std::fmt;
use std::time::{Duration, SystemTime};

use kelva_base::clock::MonotonicTime;
use kelva_base::id::{ClaimId, PointId};

use super::level::Level;
use super::request::{AskedEnd, RequestKey, Writer, is_visible_ascii};
use crate::point::PointUnit;
use crate::sample::Value;
use crate::text::FieldText;

/// One write that somebody asked for, as the ledger keeps it. It is never deleted.
///
/// [`outcome`](Self::outcome) is what came of the write and stays as it is once it is known.
/// [`state`](Self::state) is how the claim stands now.
///
/// A request that was refused has a claim too. It never was in force, and nothing was sent for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Claim {
    /// The claim's id.
    pub id: ClaimId,
    /// The caller's key of the request. `None` for a request that was refused because its key belongs to
    /// another one, and for one that was refused because the storage failed: that key is free again.
    pub key: Option<RequestKey>,
    /// Who asked for it.
    pub writer: Writer,
    /// The point.
    pub point: PointId,
    /// The level.
    pub level: Level,
    /// The value that was asked for, in `unit`.
    pub value: Value,
    /// The unit of the value.
    pub unit: Option<PointUnit>,
    /// Why, in the writer's words.
    pub reason: FieldText,
    /// The end that was asked for.
    pub asked_end: AskedEnd,
    /// When it was made, or refused.
    pub made: Made,
    /// Where it is written and how long it lasts. `None` for a request that was refused before that was
    /// settled.
    pub hold: Option<Hold>,
    /// The claim that it took the place of, if there was one.
    pub replaces: Option<ClaimId>,
    /// What came of the write.
    pub outcome: Outcome,
    /// How it stands now.
    pub state: ClaimState,
    /// What is known of the write.
    pub write: Attempt,
    /// Why it ends, once that is decided. A claim that is over because a later one took its place has this when
    /// somebody has ended it since: it is released, and not in force again, if the later one never landed.
    pub ending: Option<Ending>,
    /// How long the node has been bringing its end about. It is there exactly when [`ending`](Self::ending) is.
    /// The ending stays as it was decided, and this goes on with time.
    pub under_way: Option<UnderWay>,
    /// What is known of its release.
    pub release: Attempt,
    /// How often a release was tried.
    pub release_tries: u32,
    /// When it was over, in UTC.
    pub over_at: Option<SystemTime>,
    /// Whether the ledger on the disk says the same as this. It does not while the storage fails: a claim
    /// still ends then, and that is recorded as soon as the storage is back.
    pub is_recorded: bool,
}

impl Claim {
    /// Whether the node still has something to do for it: it is in force, or it ends and its slot was not
    /// seen without it yet.
    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.state.is_open()
    }

    /// How long it still lasts, at `now` of the boot clock in its run `boot`. Zero once it is to end.
    ///
    /// `None` for one that was never in force, and for one whose [end](Hold::ends) belongs to another run of
    /// the boot clock: a time of one run says nothing in another.
    #[must_use]
    pub fn time_left(&self, boot: &BootId, now: MonotonicTime) -> Option<Duration> {
        let hold = self.hold.as_ref()?;
        if !self.is_open() || self.ending.is_some() {
            return Some(Duration::ZERO);
        }
        let left = hold.ends.checked_duration_since(now).unwrap_or_default();
        (hold.boot == *boot).then_some(left)
    }
}

/// When a claim was made, by both clocks, and in which run of the boot clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    /// The time in UTC, as a label.
    pub at: SystemTime,
    /// The time on the boot clock, which only compares with others of the same `boot`.
    pub on_boot_clock: MonotonicTime,
    /// The run of the boot clock.
    pub boot: BootId,
    /// Whether the civil clock was trusted then.
    pub clock_was_trusted: bool,
}

/// Where a claim is written and how long it lasts.
#[derive(Clone, Debug, PartialEq)]
pub struct Hold {
    /// The slot of the level when the claim was made.
    pub slot: u8,
    /// The place on the device in the driver's words, with the device's own name in them. The claim is
    /// written and released there and nowhere else, also when the point is given another place later.
    pub place: String,
    /// The value as the device is given it. A device that holds less precise numbers than the node gets
    /// the nearest one, so it may differ from the value that was asked for.
    pub sent: Value,
    /// How long it lasts from when it was made.
    pub length: Duration,
    /// When it ends on the boot clock. Within a run of the node only this ends it.
    pub ends: MonotonicTime,
    /// The run of the boot clock that `ends` belongs to.
    pub boot: BootId,
    /// When it ends in UTC, if the clock was trusted when it was made. It decides only after the machine
    /// started anew, and only if the clock is trusted then.
    pub ends_at: Option<SystemTime>,
}

/// The name of one run of the boot clock: 1 to 64 visible ASCII characters, such as the operating
/// system's boot id.
///
/// Whoever starts the node gives it. Two runs of the node may have the same one only if their clocks count
/// from the same start. On Linux that is so until the machine starts again. On any other system every
/// start of the node needs a new one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BootId(Box<str>);

impl BootId {
    /// Takes `raw` as the name of this run.
    ///
    /// # Errors
    ///
    /// [`NotABootId`] when it is empty, too long, or holds anything but visible ASCII characters.
    pub fn new(raw: &str) -> Result<Self, NotABootId> {
        if is_visible_ascii(raw, 64) {
            Ok(Self(raw.into()))
        } else {
            Err(NotABootId)
        }
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A text that names no run of a boot clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotABootId;

impl fmt::Display for NotABootId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a boot id has 1 to 64 visible ASCII characters")
    }
}

impl Error for NotABootId {}

/// How a claim stands now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimState {
    /// It is in the ledger, and the device is being asked. Nothing is known of the write yet.
    Pending,
    /// Its value was read in its slot, and no stronger slot is in use.
    Applied,
    /// Its value was read in its slot, and a stronger slot decides what the point does.
    Shadowed {
        /// The strongest slot in use.
        by: u8,
    },
    /// It is not known what its slot holds: the device was lost or replaced, the node started anew, the device
    /// did not answer to the write, or it accepted the write and the slot does not show it yet. The write may
    /// still land, so a slot that does not hold the value is read a second time before the claim counts as
    /// failed. The slot is read as soon as the device is there. The claim counts as in force until then, and
    /// ends at its time.
    Unconfirmed,
    /// Its end is decided, and [`Claim::ending`] says why. Its slot was not seen without its value yet, or a
    /// request that was sent for it may still land.
    Ending {
        /// Whether the end has been [under way](Claim::under_way) for a day, counted across starts of the node.
        /// A person should look at it. The node goes on trying, and the mark stays.
        is_abandoned: bool,
    },
    /// It is over, and this is why.
    Over(EndCause),
    /// It was refused, and never was in force.
    Refused,
}

impl ClaimState {
    /// Its one spelling in a record or an answer of the API. What else belongs to the state, such as the
    /// stronger slot or the cause of the end, is not in it.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Applied => "applied",
            Self::Shadowed { .. } => "shadowed",
            Self::Unconfirmed => "unconfirmed",
            Self::Ending { .. } => "ending",
            Self::Over(_) => "over",
            Self::Refused => "refused",
        }
    }

    /// Whether the node still has something to do for a claim in this state.
    #[must_use]
    pub const fn is_open(self) -> bool {
        match self {
            Self::Pending
            | Self::Applied
            | Self::Shadowed { .. }
            | Self::Unconfirmed
            | Self::Ending { .. } => true,
            Self::Over(_) | Self::Refused => false,
        }
    }
}

/// Why a claim ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EndCause {
    /// A person released it.
    Released,
    /// Its time was over.
    Expired,
    /// The machine started anew, and no clock could tell how much of its time was left.
    Restarted,
    /// A later claim took its place. Its slot was not released in between.
    Replaced,
    /// Its slot holds a value that is not the node's. Nothing was written over it.
    ///
    /// It may be the node's after all when the device made another number of the one that it was sent, and no
    /// read told the node so in time:
    ///
    /// - the device was lost, or the node stopped, right after the write;
    /// - the answer to the write was lost, so nobody knows whether the number has anything to do with it;
    /// - the device said yes, and its slot still looked as before at the first read after that;
    /// - every read failed for as long as the write may have been on its way.
    ///
    /// The slot is then [listed](Orphan) for a person.
    ReplacedByAnotherWriter,
    /// Its slot was found empty although nobody ended the claim: the device started anew, or somebody
    /// emptied it. The value is not written again.
    Lost,
    /// The device refused the write, or it took it and the slot does not show it, also some time after the write.
    WriteFailed,
    /// Nothing says that the write ever reached the device, and its slot does not hold the value: it is
    /// empty, or as it was before, also some time after the write.
    WriteNotConfirmed,
}

impl EndCause {
    /// Every cause.
    pub const ALL: [Self; 8] = [
        Self::Released,
        Self::Expired,
        Self::Restarted,
        Self::Replaced,
        Self::ReplacedByAnotherWriter,
        Self::Lost,
        Self::WriteFailed,
        Self::WriteNotConfirmed,
    ];

    /// Its one spelling in a record or an answer of the API.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Released => "released",
            Self::Expired => "expired",
            Self::Restarted => "restarted",
            Self::Replaced => "replaced",
            Self::ReplacedByAnotherWriter => "replaced_by_another_writer",
            Self::Lost => "lost",
            Self::WriteFailed => "write_failed",
            Self::WriteNotConfirmed => "write_not_confirmed",
        }
    }

    /// The cause that is spelled `code`, or `None` when none is.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|cause| cause.code() == code)
    }
}

/// That the end of a claim was decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ending {
    /// Why. The claim may be [over](ClaimState::Over) for another cause in the end: somebody else may have
    /// taken its slot by then.
    pub cause: EndCause,
    /// When, in UTC.
    pub at: SystemTime,
    /// Who decided it. `None` when the node did.
    pub by: Option<Writer>,
    /// Why, in their words.
    pub reason: Option<FieldText>,
}

/// How long the end of a claim has been under way: since it was decided, or since the claim was in force again
/// while it was to end. After a day it is [marked](ClaimState::Ending) for a person.
///
/// It is counted on the boot clock and never on the civil clock, so a clock that is set forward does not make
/// it longer. It is [`spent`](Self::spent) up to [`seen`](Self::seen), a reading of the boot clock in the run
/// [`boot`](Self::boot), and in that run every moment after it as well:
///
/// - A start of the node in the same run counts the time that the node was stopped: the boot clock went on.
/// - A start in another run cannot tell how long the machine was off, and counts on from `spent`. What went by
///   after `seen` is lost, and never added.
///
/// So it is never longer than the time that went by since the end began. The node stores it with every try to
/// bring the end about, and about every 10 minutes while nothing tries, so another run loses about that much
/// beside the time that the machine was off. Nothing is stored while the disk fails, so a failure adds its
/// length to what may be lost. Lost time only makes the mark late, never early.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnderWay {
    /// How long it had been under way at `seen`.
    pub spent: Duration,
    /// When it was last counted, on the boot clock of `boot`.
    pub seen: MonotonicTime,
    /// The run of the boot clock that `seen` belongs to.
    pub boot: BootId,
}

impl UnderWay {
    /// It begins at `now` of the run `boot`.
    #[must_use]
    pub const fn begins(boot: BootId, now: MonotonicTime) -> Self {
        Self {
            spent: Duration::ZERO,
            seen: now,
            boot,
        }
    }

    /// How long it has been under way at `now` of the run `boot`.
    ///
    /// In the run of `seen` the time from `seen` to `now` is added. In another run nothing is, and neither for a
    /// `now` before `seen`, which no run of a boot clock gives: a time of one run says nothing in another.
    #[must_use]
    pub fn at(&self, boot: &BootId, now: MonotonicTime) -> Duration {
        let since = now.checked_duration_since(self.seen);
        let since = since.filter(|_| *boot == self.boot).unwrap_or_default();
        self.spent.saturating_add(since)
    }

    /// The same, counted up to `now` of the run `boot`. In that run it [is](Self::at) as long as before at every
    /// later reading; in a run that is not the one of `seen`, it carries what was spent.
    #[must_use]
    pub fn seen_at(&self, boot: &BootId, now: MonotonicTime) -> Self {
        Self {
            spent: self.at(boot, now),
            seen: now,
            boot: boot.clone(),
        }
    }
}

/// What came of a write.
///
/// It says no more than was read back from the device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It is not known: the device was not asked yet, it did not answer after the write, or the slot does not
    /// show the write and it may still land. The claim is in force until the slot was read and says so.
    Unknown,
    /// The value was read in its slot, and no stronger slot was in use then.
    Applied,
    /// The value was read in its slot, and a stronger slot decided what the point did then.
    Shadowed {
        /// The strongest slot in use.
        by: u8,
    },
    /// It was refused, and nothing was sent that writes.
    Refused(Refused),
    /// It was sent, or may have been, and it is not in force.
    Failed(Failed),
}

impl Outcome {
    /// Its one spelling in a record or an answer of the API.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Applied => "applied",
            Self::Shadowed { .. } => "shadowed",
            Self::Refused(_) => "refused",
            Self::Failed(_) => "failed",
        }
    }
}

/// That a write was refused: by which rule, and the facts in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// The rule.
    pub rule: Refusal,
    /// What was found and what is allowed, in the node's own words. It quotes no text from outside.
    pub text: String,
    /// After how long nothing that the node sent before stands in the way of the same request any more, where that
    /// is known: for some that are refused by [`EarlierClaimOpen`](Refusal::EarlierClaimOpen). Ask again then, with
    /// a new key. The request goes through if the device answers.
    ///
    /// It is in whole seconds, and never zero: a part of a second counts as one. `None` there means that only an
    /// answer of the device is missing, and nobody knows when that comes.
    ///
    /// It counts from the answer to the request and is not stored. So a claim that is looked up has none.
    pub try_again_in: Option<Duration>,
    /// The table of the store that is not as this node makes it, by the node's own [name](kelva_base::store::Shape)
    /// for it, when that is why a write is refused by [`StorageFailed`](Refusal::StorageFailed): somebody altered
    /// it while the node ran.
    ///
    /// It belongs to the answer to the request and is not stored. So a claim that is looked up has none.
    pub altered_table: Option<&'static str>,
}

/// The rule that refused a write. **Nothing was sent that writes.**
///
/// A request is checked against the rules in the order of the list, and refused by the first that it
/// breaks. The last four can come at any time. So can those that concern the device: it is asked again
/// until the write goes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Refusal {
    /// The key belongs to another request.
    KeyOfAnotherRequest,
    /// Nobody has confirmed the level table for the site.
    LevelTableNotConfirmed,
    /// The point is not on the list of those that may be written.
    PointNotAllowed,
    /// The device of the point is not on the loopback interface. This version writes to no other device.
    NotOnLoopback,
    /// The level cannot be written.
    LevelNotOffered,
    /// The value is of another kind than the point's.
    WrongKind,
    /// The value is not a finite number.
    NotFinite,
    /// The value is in another unit than the point's.
    WrongUnit,
    /// The value is out of the point's range. It is not moved into it.
    OutOfRange,
    /// The end is not after now.
    EndNotAfterNow,
    /// The end is more than 7 days away.
    EndTooFar,
    /// No reason was given, or nothing in it can be seen.
    NoReason,
    /// The reason is longer than 256 bytes.
    ReasonTooLong,
    /// The reason has a character that cannot be shown, such as a line break or another control character.
    ReasonNotPlain,
    /// The ledger has an [`UnreadableClaim`] on the point, or one that does not say on which point it is. What
    /// the node left there is not known, and nobody ends it.
    ///
    /// Or the key of the request belongs to a row that cannot be read, in a table that nobody has altered, so that
    /// nobody knows whether the request was carried out already. To ask again with the same key never helps. A new
    /// key is safe: while a claim in such a row is open, nothing is written to its point.
    EarlierClaimUnreadable,
    /// The point is not one that is commanded through slots, or the driver does not collect it now.
    NotCommandable,
    /// The point is at another place now than a moment ago. Or its earlier claim is at another place, or in
    /// another slot than that of the level now, and has to be released there first.
    PointMoved,
    /// The device cannot hold the value, such as the state 0.
    ValueNotHeld,
    /// Another device answers at the address of the point's device.
    AnotherDevice,
    /// The device cannot be asked now, or it did not answer when its slot was to be read.
    DeviceUnreachable,
    /// An earlier claim on the point is still open, and it is not known yet what it left in its slot. Or
    /// something that was sent for it may still land and come over a new value.
    /// [`try_again_in`](Refused::try_again_in) and the text say for how long, or that the device has to answer
    /// first.
    EarlierClaimOpen,
    /// The device has the point in another unit than the node.
    DeviceUnitDiffers,
    /// The slot holds a value and the node has no claim there.
    HeldByAnotherSystem,
    /// The time of the write was over before it could be sent, or the network held it back for too long.
    TooLate,
    /// The claim could not be stored, so it was not made. After a failure the disk is left alone for up to a
    /// minute, and every write is refused until it works again. [`Commands::storage_error`] says when it does.
    ///
    /// [`Commands::storage_error`]: super::Commands::storage_error
    StorageFailed,
    /// Nobody knows whether the claim is stored, so nothing was sent. This is no last word on the request: it
    /// can be made again with the same key.
    StorageNotKnown,
    /// Too many requests wait already. The ledger has no record of this one.
    TooManyWaiting,
}

impl Refusal {
    /// Every rule.
    pub const ALL: [Self; 27] = [
        Self::KeyOfAnotherRequest,
        Self::LevelTableNotConfirmed,
        Self::PointNotAllowed,
        Self::NotOnLoopback,
        Self::LevelNotOffered,
        Self::WrongKind,
        Self::NotFinite,
        Self::WrongUnit,
        Self::OutOfRange,
        Self::EndNotAfterNow,
        Self::EndTooFar,
        Self::NoReason,
        Self::ReasonTooLong,
        Self::ReasonNotPlain,
        Self::EarlierClaimUnreadable,
        Self::NotCommandable,
        Self::PointMoved,
        Self::ValueNotHeld,
        Self::AnotherDevice,
        Self::DeviceUnreachable,
        Self::EarlierClaimOpen,
        Self::DeviceUnitDiffers,
        Self::HeldByAnotherSystem,
        Self::TooLate,
        Self::StorageFailed,
        Self::StorageNotKnown,
        Self::TooManyWaiting,
    ];

    /// Its one spelling in a record or an answer of the API.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::KeyOfAnotherRequest => "key_of_another_request",
            Self::LevelTableNotConfirmed => "level_table_not_confirmed",
            Self::PointNotAllowed => "point_not_allowed",
            Self::NotOnLoopback => "not_on_loopback",
            Self::LevelNotOffered => "level_not_offered",
            Self::WrongKind => "wrong_kind",
            Self::NotFinite => "not_finite",
            Self::WrongUnit => "wrong_unit",
            Self::OutOfRange => "out_of_range",
            Self::EndNotAfterNow => "end_not_after_now",
            Self::EndTooFar => "end_too_far",
            Self::NoReason => "no_reason",
            Self::ReasonTooLong => "reason_too_long",
            Self::ReasonNotPlain => "reason_not_plain",
            Self::EarlierClaimUnreadable => "earlier_claim_unreadable",
            Self::AnotherDevice => "another_device",
            Self::DeviceUnreachable => "device_unreachable",
            Self::NotCommandable => "not_commandable",
            Self::PointMoved => "point_moved",
            Self::ValueNotHeld => "value_not_held",
            Self::EarlierClaimOpen => "earlier_claim_open",
            Self::DeviceUnitDiffers => "device_unit_differs",
            Self::HeldByAnotherSystem => "held_by_another_system",
            Self::TooLate => "too_late",
            Self::StorageFailed => "storage_failed",
            Self::StorageNotKnown => "storage_not_known",
            Self::TooManyWaiting => "too_many_waiting",
        }
    }

    /// The rule that is spelled `code`, or `None` when none is.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|rule| rule.code() == code)
    }
}

/// That a write is not in force although it was sent, or may have been.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    /// Why: [`EndCause::WriteFailed`], [`EndCause::WriteNotConfirmed`] or
    /// [`EndCause::ReplacedByAnotherWriter`].
    pub cause: EndCause,
    /// What was found, in the node's own words. It quotes no text from outside.
    pub text: String,
}

/// Whether a request that writes went out to the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sent {
    /// None went out.
    No,
    /// One went out. It never goes out a second time by itself.
    Yes,
    /// It is not known: the node stopped before it could record it, or its own link did not say that it took
    /// the request.
    Unknown,
}

impl Sent {
    /// Every case.
    pub const ALL: [Self; 3] = [Self::No, Self::Yes, Self::Unknown];

    /// Its one spelling in a record or an answer of the API.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::Yes => "yes",
            Self::Unknown => "unknown",
        }
    }

    /// The case that is spelled `code`, or `None` when none is.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|sent| sent.code() == code)
    }
}

/// What was seen of a write, or of a release. What is `None` was not seen.
///
/// A release may take several tries. `after` is then what was read last, and the rest tells of the last try
/// that sent something.
#[derive(Clone, Debug, PartialEq)]
pub struct Attempt {
    /// Whether a request that writes went out.
    pub sent: Sent,
    /// What the device said to it.
    pub answer: Option<Answered>,
    /// What the slot held right before.
    pub before: Option<Slot>,
    /// What the slot held when it was read after that, as the device reported it.
    pub after: Option<Slot>,
    /// The strongest slot in use after it. `None` also when every slot was empty.
    pub in_control: Option<u8>,
}

impl Attempt {
    /// Nothing was tried, or nothing is known of it.
    #[must_use]
    pub const fn none(sent: Sent) -> Self {
        Self {
            sent,
            answer: None,
            before: None,
            after: None,
            in_control: None,
        }
    }
}

/// What a device said to a request that writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answered {
    /// It took it.
    Accepted,
    /// It refused, with this error in the words of the protocol.
    Refused(String),
    /// It did not answer. The request may have been carried out.
    Nothing,
}

/// What one slot of a device held.
#[derive(Clone, Debug, PartialEq)]
pub enum Slot {
    /// Nothing.
    Empty,
    /// This value, in the device's own unit.
    Holds(Value),
    /// Something that is no value of the point.
    Unreadable,
}

/// A slot of the node's own levels that holds a value without a claim in the ledger.
///
/// An earlier install may have left it, a ledger that was lost, or somebody else who writes there. It is
/// listed for a person and never released by the node.
#[derive(Clone, Debug, PartialEq)]
pub struct Orphan {
    /// The point.
    pub point: PointId,
    /// The level that the slot belongs to.
    pub level: Level,
    /// The slot.
    pub slot: u8,
    /// What it held.
    pub held: Slot,
    /// When it was seen last, in UTC.
    pub seen: SystemTime,
}

/// What the node knows of the slots of its own levels that hold a value without a claim.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Orphans {
    /// Those that it has found, as they were read last.
    pub found: Vec<Orphan>,
    /// The points whose slots were not read since the start, among those that may be written or have a claim.
    /// It is not known whether one of their slots belongs on the list. A point that cannot be read stays here.
    pub not_read: Vec<PointId>,
}

/// A row of the ledger whose claim the node does not take up, although it is not over.
///
/// Something in the row is not what the node writes: the file was damaged, or somebody has changed it. The node
/// does not release the slot of such a claim, because it cannot know that the value there is its own, and it
/// never changes the row. It is listed for a person until the row is put right and the node started again.
///
/// In one case the node takes the claim up all the same, and ends it in time: its `replaces` names a claim that is
/// not in the ledger any more. It is listed because nobody knows what that one left in the slot.
///
/// What is `None` cannot be read either.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadableClaim {
    /// The number of the row: `sequence` in the table `points_claim`.
    pub row: i64,
    /// The first column that cannot be right. It is `point` as well when an earlier row has an open claim on
    /// the same point: a point has one at most.
    pub column: &'static str,
    /// The claim.
    pub claim: Option<ClaimId>,
    /// The point. Nothing new is written to it, and to no point at all when this is `None`.
    pub point: Option<PointId>,
    /// The level.
    pub level: Option<Level>,
    /// The slot on the device.
    pub slot: Option<u8>,
    /// The place on the device, in the driver's words.
    pub place: Option<FieldText>,
    /// When the claim was to end, in UTC, by the clock of the machine when it was made. That clock may have been
    /// wrong.
    pub ends_at: Option<SystemTime>,
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use proptest::collection::vec;
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn every_code_is_found_again_and_no_two_are_the_same() {
        let mut codes = BTreeSet::new();
        for rule in Refusal::ALL {
            assert_eq!(Refusal::from_code(rule.code()), Some(rule));
            assert!(codes.insert(rule.code()), "{rule:?}");
        }
        codes.clear();
        for cause in EndCause::ALL {
            assert_eq!(EndCause::from_code(cause.code()), Some(cause));
            assert!(codes.insert(cause.code()), "{cause:?}");
        }
        for sent in Sent::ALL {
            assert_eq!(Sent::from_code(sent.code()), Some(sent));
        }
        let states = [
            ClaimState::Pending,
            ClaimState::Applied,
            ClaimState::Shadowed { by: 5 },
            ClaimState::Unconfirmed,
            ClaimState::Ending { is_abandoned: true },
            ClaimState::Over(EndCause::Lost),
            ClaimState::Refused,
        ];
        let states = BTreeSet::from(states.map(ClaimState::code));
        assert_eq!(states.len(), 7);
        assert_eq!(Refusal::from_code("other"), None);
        assert_eq!(EndCause::from_code("other"), None);
        assert_eq!(Sent::from_code("other"), None);
    }

    #[test]
    fn a_boot_id_is_short_and_can_be_seen() {
        for raw in ["", "a b", "\u{e9}", &"b".repeat(65)] {
            assert_eq!(BootId::new(raw), Err(NotABootId), "{raw:?}");
        }
        assert!(BootId::new(&"b".repeat(64)).is_ok());
    }

    // How long an end has been under way.

    fn run(number: u32) -> BootId {
        BootId::new(&format!("run-{number}")).unwrap()
    }

    fn reading(seconds: u64) -> MonotonicTime {
        MonotonicTime::from_origin(Duration::from_secs(seconds))
    }

    const fn seconds(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn an_end_under_way_counts_on_in_the_run_of_its_count_and_in_no_other() {
        let under_way = UnderWay::begins(run(1), reading(100));
        assert_eq!(under_way.at(&run(1), reading(100)), Duration::ZERO);
        assert_eq!(under_way.at(&run(1), reading(160)), seconds(60));
        // Another run, whatever its clock reads, and a reading of the same run from before the count.
        for (boot, at) in [(run(2), 1000), (run(2), 10), (run(1), 99)] {
            assert_eq!(under_way.at(&boot, reading(at)), Duration::ZERO, "{at}");
        }
        // Counted again in its run, it is as long as it was at every later reading.
        let again = under_way.seen_at(&run(1), reading(160));
        assert_eq!(again.spent, seconds(60));
        assert_eq!(again.at(&run(1), reading(200)), seconds(100));
        assert_eq!(under_way.at(&run(1), reading(200)), seconds(100));
        // In another run it carries what was spent up to that count, and counts on from there.
        let carried = again.seen_at(&run(2), reading(10));
        assert_eq!(
            carried,
            UnderWay {
                spent: seconds(60),
                seen: reading(10),
                boot: run(2),
            }
        );
        assert_eq!(carried.at(&run(2), reading(70)), seconds(120));
        assert_eq!(carried.at(&run(1), reading(70)), seconds(60));
    }

    #[test]
    fn an_end_under_way_past_the_end_of_time_stays_there() {
        let under_way = UnderWay {
            spent: Duration::MAX,
            seen: reading(1),
            boot: run(1),
        };
        assert_eq!(under_way.at(&run(1), reading(u64::MAX)), Duration::MAX);
        let last = MonotonicTime::from_origin(Duration::MAX);
        assert_eq!(under_way.seen_at(&run(1), last).spent, Duration::MAX);
    }

    /// What happens to the node while an end is under way. Times in seconds.
    #[derive(Clone, Debug)]
    enum Event {
        /// It runs this long.
        Runs(u64),
        /// It counts the end and stores it.
        Stores,
        /// It is off this long and starts again in the same run of the boot clock.
        Restarts(u64),
        /// The machine is off this long and starts in another run, whose clock reads this then.
        Reboots(u64, u64),
    }

    fn any_event() -> impl Strategy<Value = Event> {
        let length = 0..200_000_u64;
        prop_oneof![
            length.clone().prop_map(Event::Runs),
            Just(Event::Stores),
            length.clone().prop_map(Event::Restarts),
            (length, 0..10_000_000_u64).prop_map(|(off, at)| Event::Reboots(off, at)),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

        /// A start takes up what was stored last, and nothing that the node counted after it. The model keeps
        /// its own times; a run of the boot clock tells the time that went by, the time off included.
        #[test]
        fn an_end_under_way_never_counts_more_than_went_by_and_loses_only_what_another_run_cannot_see(
            begins in 0..10_000_000_u64,
            events in vec(any_event(), 0..40),
        ) {
            let mut boot = 0;
            let mut now = begins;
            let mut under_way = UnderWay::begins(run(boot), reading(now));
            let mut stored = under_way.clone();
            // The time since it began, and how long it should be under way.
            let (mut real, mut expected) = (0, 0);
            // When it was stored last, in which run, and what it should have been then.
            let (mut stored_at, mut stored_in, mut stored_expected) = (now, boot, 0);
            for event in events {
                match event {
                    Event::Runs(length) => {
                        now += length;
                        real += length;
                        expected += length;
                    }
                    Event::Stores => {
                        under_way = under_way.seen_at(&run(boot), reading(now));
                        stored = under_way.clone();
                        (stored_at, stored_in, stored_expected) = (now, boot, expected);
                    }
                    Event::Restarts(off) => {
                        now += off;
                        real += off;
                        under_way = stored.seen_at(&run(boot), reading(now));
                        let since_store = if stored_in == boot { now - stored_at } else { 0 };
                        expected = stored_expected + since_store;
                    }
                    Event::Reboots(off, at) => {
                        real += off;
                        boot += 1;
                        now = at;
                        under_way = stored.seen_at(&run(boot), reading(now));
                        expected = stored_expected;
                    }
                }
                prop_assert_eq!(under_way.at(&run(boot), reading(now)), seconds(expected));
                prop_assert!(expected <= real);
                if boot == 0 {
                    prop_assert_eq!(expected, real);
                }
            }
        }
    }
}
