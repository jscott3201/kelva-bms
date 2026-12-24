//! What the journal has of the clock: its steps, and why it is trusted or not. A process that starts again in the same boot
//! goes on from there.
//!
//! What a kill or the store has kept out of the journal is not known to it. Mostly it trusts the clock less then than the
//! process before. It can trust it more in three cases:
//!
//! - The first synchronisation is missing. The clock chip stays the reason, and that has no end after seven days. It has none
//!   either for a clock that was never synchronised. A step since the look that the journal has still shows.
//! - The change to [`CannotSay`](TrustReason::CannotSay) is missing. The clock counts as kept, for seven days from the last
//!   synchronisation that the journal has. A step shows here too.
//! - Everything of this boot is missing. The chip is looked at again, and holds the clock as it does at a first look.

use std::fmt;
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::trust::{BootWait, ClockState, ClockStep, TrustReason};
use kelva_base::clock::{BootId, MonotonicTime};
use kelva_base::journal::{Body, NoEntry, StoredEntry, newest_entry, newest_of_another_boot};
use kelva_base::store::{StoreError, Writer};
use serde::{Deserialize, Serialize};
use tracing::error;

use super::judge::{Clocks, Found, Known, Newest};
use crate::node::codes::codes;
use crate::node::untold::{News, Untold};

/// Why the clock was stepped, as far as the node can tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::node) enum StepReason {
    /// The time service set it when it was synchronised for the first time in this boot.
    FirstSynchronisation,
    /// It was set while no process of the node looked.
    WhileTheNodeWasDown,
    /// The time service or a person has set it.
    ClockSet,
}

codes! {
    /// Its one spelling, in the log and in the journal.
    StepReason {
        FirstSynchronisation => "first_synchronisation",
        WhileTheNodeWasDown => "while_the_node_was_down",
        ClockSet => "clock_set",
    }
}

/// The word for the direction of a step, in the log and in the journal.
pub(super) const fn direction(step: ClockStep) -> &'static str {
    if step.is_forward { "forward" } else { "back" }
}

fn millis(duration: Duration) -> i64 {
    duration.as_millis().try_into().unwrap_or(i64::MAX)
}

/// Steps of the clock that one entry tells of.
#[derive(Clone, Copy, Debug)]
pub(in crate::node) struct Steps {
    newest: ClockStep,
    reason: StepReason,
    /// The clocks of the look that found the newest one.
    found_at: Clocks,
    /// All of them together, in milliseconds. Below zero when the clock was set back by more than it was set forward.
    sum: i64,
}

impl Steps {
    pub(super) fn of((step, reason): (ClockStep, StepReason), found_at: Clocks) -> Self {
        let amount = millis(step.by);
        Self {
            newest: step,
            reason,
            found_at,
            sum: if step.is_forward { amount } else { -amount },
        }
    }
}

impl News for Steps {
    /// It is over, and an entry of later has nothing new to say of it.
    const COMES_AGAIN: bool = false;

    fn after(self, earlier: Self) -> Self {
        Self {
            sum: self.sum.saturating_add(earlier.sum),
            ..self
        }
    }
}

/// The time of day moved apart from the boot clock by more than two seconds at once. The entry has the time after that.
//
// Every field is a number or a word of ours, and there is no list, so it always fits.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub(in crate::node) struct ClockStepped {
    /// Whether the newest step went forward or back.
    #[cfg_attr(test, schemars(extend("enum" = ["forward", "back"])))]
    direction: &'static str,
    /// By how much, in milliseconds.
    amount_ms: i64,
    /// Why the clock was stepped, as far as the node can tell.
    #[cfg_attr(test, schemars(extend("enum" = StepReason::ALL.map(StepReason::code))))]
    reason: &'static str,
    /// Both clocks at the look that found it, after the step.
    found_at: Reading,
    /// How many steps since the entry of this kind before this one have waited for an entry, because there is one a minute
    /// at most, or because the store refused the entry that was to have them.
    held_back: u64,
    /// The sum of all steps since that entry, this one included, in milliseconds. It is below zero when they set the clock
    /// back.
    sum_ms: i64,
    /// How many entries of this kind before this one, and after the last one that is stored, the journal misses.
    not_stored_before: u64,
}

impl From<&Untold<Steps>> for ClockStepped {
    fn from(untold: &Untold<Steps>) -> Self {
        let Steps {
            newest,
            reason,
            found_at,
            sum,
        } = untold.news;
        Self {
            direction: direction(newest),
            amount_ms: millis(newest.by),
            reason: reason.code(),
            found_at: found_at.into(),
            held_back: untold.held_back(),
            sum_ms: sum,
            not_stored_before: untold.refused,
        }
    }
}

/// Changes of the trust in the clock that one entry tells of.
#[derive(Clone, Copy, Debug)]
pub(in crate::node) struct Change {
    before: Option<ClockState>,
    now: Known,
}

impl Change {
    /// What a look has changed. The first look of a boot always has.
    pub(super) fn of(found: &Found) -> Option<Self> {
        let Found { before, now, .. } = *found;
        (before != Some(now.state)).then_some(Self { before, now })
    }

    /// None at all, for an entry that says again how the clock stands.
    pub(super) const fn none(now: Known) -> Self {
        let before = Some(now.state);
        Self { before, now }
    }

    pub(in crate::node) const fn state(&self) -> ClockState {
        self.now.state
    }
}

impl News for Change {
    fn after(self, earlier: Self) -> Self {
        Self {
            before: earlier.before,
            ..self
        }
    }
}

/// Whether the clock is trusted has changed, or why, or how the wait after the boot stands. The first look at the clock in a
/// boot has an entry too, whatever it finds. So has the last look of a node that is stopped in order while the clock is
/// synchronised: nothing has changed then, and the next start goes on from this last synchronisation.
//
// Every field is a number or a word of ours, and there is no list, so it always fits.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub(in crate::node) struct ClockTrustChanged {
    /// The state that the entry of this kind before this one has. It is null for the first one of a boot, and the same as
    /// the state after it when nothing has changed or when it has changed back.
    before: Option<State>,
    /// The state from here on.
    after: State,
    /// The newest moment in this boot at which the clock was synchronised. It is null when it was not yet.
    last_synchronisation: Option<Reading>,
    /// Both clocks at the look that found the state after it.
    found_at: Reading,
    /// When the node first looked at the clock in this boot, in nanoseconds of the boot clock. The wait began then.
    first_look_ns: u64,
    /// How many changes since the entry of this kind before this one have waited for an entry, because there is one a
    /// minute at most, or because the store refused the entry that was to have them.
    held_back: u64,
    /// How many entries of this kind before this one, and after the last one that is stored, the journal misses.
    not_stored_before: u64,
}

/// Whether the clock is trusted, and why.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
struct State {
    /// Whether it is trusted.
    trusted: bool,
    /// Why, or why not.
    #[cfg_attr(test, schemars(extend("enum" = TrustReason::ALL.map(TrustReason::code))))]
    reason: &'static str,
    /// How the wait for the first trusted clock of the boot stands, or how it has ended.
    #[cfg_attr(test, schemars(extend("enum" = BootWait::ALL.map(BootWait::code))))]
    wait: &'static str,
}

impl From<ClockState> for State {
    fn from(state: ClockState) -> Self {
        Self {
            trusted: state.is_trusted(),
            reason: state.reason.code(),
            wait: state.wait.code(),
        }
    }
}

/// Both clocks at one moment.
#[derive(Debug, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
struct Reading {
    /// On the boot clock, in nanoseconds.
    boot_ns: u64,
    /// The time of day then, in microseconds since 1970.
    utc_us: i64,
}

fn nanos(time: MonotonicTime) -> u64 {
    time.since_origin()
        .as_nanos()
        .try_into()
        .unwrap_or(u64::MAX)
}

impl From<Clocks> for Reading {
    fn from(at: Clocks) -> Self {
        let utc_us = match at.civil.duration_since(UNIX_EPOCH) {
            Ok(since) => since.as_micros().try_into().unwrap_or(i64::MAX),
            Err(before) => {
                let before = before.duration().as_micros().try_into();
                before.map_or(i64::MIN, |before: i64| -before)
            }
        };
        Self {
            boot_ns: nanos(at.boot),
            utc_us,
        }
    }
}

impl Reading {
    fn clocks(&self) -> Option<Clocks> {
        let by = Duration::from_micros(self.utc_us.unsigned_abs());
        let civil = match self.utc_us {
            0.. => UNIX_EPOCH.checked_add(by),
            _ => UNIX_EPOCH.checked_sub(by),
        };
        Some(Clocks {
            boot: MonotonicTime::from_origin(Duration::from_nanos(self.boot_ns)),
            civil: civil?,
        })
    }
}

impl From<&Untold<Change>> for ClockTrustChanged {
    fn from(untold: &Untold<Change>) -> Self {
        let Change { before, now } = untold.news;
        Self {
            before: before.map(State::from),
            after: now.state.into(),
            last_synchronisation: now.last_sync.map(Reading::from),
            found_at: now.last.into(),
            first_look_ns: nanos(now.first_look),
            held_back: untold.held_back(),
            not_stored_before: untold.refused,
        }
    }
}

/// What a process takes back of [`ClockTrustChanged`]. More fields than these are no fault: another build may have them.
#[derive(Deserialize)]
struct Stored {
    after: StoredState,
    last_synchronisation: Option<Reading>,
    found_at: Reading,
    first_look_ns: u64,
}

#[derive(Deserialize)]
struct StoredState {
    reason: String,
    wait: String,
}

impl Stored {
    fn known(&self) -> Option<Known> {
        let reason = |it: &TrustReason| it.code() == self.after.reason;
        let wait = |it: &BootWait| it.code() == self.after.wait;
        Some(Known {
            state: ClockState {
                reason: TrustReason::ALL.into_iter().find(reason)?,
                wait: BootWait::ALL.into_iter().find(wait)?,
            },
            first_look: MonotonicTime::from_origin(Duration::from_nanos(self.first_look_ns)),
            last_sync: match &self.last_synchronisation {
                None => None,
                Some(at) => Some(at.clocks()?),
            },
            last: self.found_at.clocks()?,
            was_stepped: false,
        })
    }
}

/// The same of [`ClockStepped`].
#[derive(Deserialize)]
struct StoredStep {
    found_at: Reading,
}

/// What the journal has of the clock from before this process.
pub(super) struct Recalled {
    /// How the clock stood when it was told of last in this same boot. `None` when the journal has nothing of that, or
    /// something that cannot be read. Nothing is trusted because of it then.
    pub(super) known: Option<Known>,
    /// The newest entry that an earlier boot has left. It is not looked for when the clock chip does not count any more, and
    /// counts as unreadable when nobody knows whether it still does.
    pub(super) newest: Newest,
}

impl Recalled {
    /// Asks the journal in the store of `writer` at `now`.
    pub(super) fn of(writer: &mut Writer, boot: &BootId, now: MonotonicTime) -> Self {
        let recalled = writer.read(|moment| {
            let changed = newest_entry(moment, ClockTrustChanged::KIND.name());
            let stepped = newest_entry(moment, ClockStepped::KIND.name());
            let (known, is_unreadable) = match of_this_boot(changed, stepped, boot, now) {
                Ok(known) => (known, false),
                Err(error) => {
                    cannot_say(&error);
                    (None, true)
                }
            };
            let newest = match known {
                _ if is_unreadable => Newest::Unreadable,
                Some(known) if !known.waits_for_the_chip(now) => Newest::None,
                _ => match newest_of_another_boot(moment, boot) {
                    Ok(entry) => entry.map_or(Newest::None, |entry| Newest::At(entry.civil)),
                    Err(error) => {
                        cannot_say(&error);
                        Newest::Unreadable
                    }
                },
            };
            Ok(Self { known, newest })
        });
        recalled.unwrap_or_else(|error: StoreError| {
            cannot_say(&error);
            Self {
                known: None,
                newest: Newest::Unreadable,
            }
        })
    }
}

fn cannot_say(error: &dyn fmt::Display) {
    error!(%error, "the journal cannot say how the clock stood before");
}

/// How the clock stood at the newest look of this boot that has an entry, by the newest entry of a change and that of a step.
/// `None` when no look of it has one.
///
/// The order of two looks is that of the boot clock. A change that was held back can be stored after a step that was found
/// later, and a step that the same look found is in the change.
fn of_this_boot(
    changed: Result<Option<StoredEntry>, NoEntry>,
    stepped: Result<Option<StoredEntry>, NoEntry>,
    boot: &BootId,
    now: MonotonicTime,
) -> Result<Option<Known>, NotRecalled> {
    let changed = changed?;
    let number = changed.as_ref().map_or(0, |entry| entry.sequence);
    let known = changed.filter(|entry| entry.boot == *boot).map(|entry| {
        let known = serde_json::from_str(&entry.body).ok();
        let known = known.and_then(|stored: Stored| stored.known());
        let known = known.filter(|known| known.last.boot <= now);
        known.ok_or(NotRecalled::NotUnderstood(entry.sequence))
    });
    let known = known.transpose()?;
    let step = match step_of(stepped, boot, now) {
        // The change was stored after it. When that does not have the step, its clocks show it.
        Err(why) if why.is_from_before(number) => None,
        step => step?,
    };
    match (known, step) {
        (known, None) => Ok(known),
        // The store did not take what the first look has found, and the clock was stepped after that.
        (None, Some(_)) => Err(NotRecalled::NoState),
        (Some(known), Some((found_at, _))) if found_at.boot <= known.last.boot => Ok(Some(known)),
        (Some(known), Some((found_at, is_trusted))) => {
            Ok(Some(known.stepped(found_at, is_trusted)))
        }
    }
}

/// The clocks at the look that found the step, when it is one of this boot, and whether the clock was trusted when it got its
/// entry.
fn step_of(
    stepped: Result<Option<StoredEntry>, NoEntry>,
    boot: &BootId,
    now: MonotonicTime,
) -> Result<Option<(Clocks, bool)>, NotRecalled> {
    let Some(entry) = stepped?.filter(|entry| entry.boot == *boot) else {
        return Ok(None);
    };
    let step: Option<StoredStep> = serde_json::from_str(&entry.body).ok();
    let found_at = step.and_then(|step| step.found_at.clocks());
    let found_at = found_at.filter(|found_at| found_at.boot <= now);
    let found_at = found_at.ok_or(NotRecalled::NotUnderstood(entry.sequence))?;
    Ok(Some((found_at, entry.clock_trusted)))
}

/// Why the journal cannot say how the clock stood.
#[derive(Debug)]
enum NotRecalled {
    /// An entry cannot be read, or the store cannot.
    NoEntry(NoEntry),
    /// The entry with this number is whole, and this build can do nothing with it.
    NotUnderstood(u64),
    /// It has a step of this boot, and not what was there before it.
    NoState,
}

impl NotRecalled {
    /// Whether it is an entry from before that with this number.
    fn is_from_before(&self, number: u64) -> bool {
        match self {
            Self::NoEntry(NoEntry::Damaged(broken)) => broken.sequence < number.cast_signed(),
            Self::NotUnderstood(entry) => *entry < number,
            Self::NoEntry(_) | Self::NoState => false,
        }
    }
}

impl From<NoEntry> for NotRecalled {
    fn from(error: NoEntry) -> Self {
        Self::NoEntry(error)
    }
}

impl fmt::Display for NotRecalled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoEntry(error) => error.fmt(f),
            Self::NotUnderstood(entry) => write!(f, "this build cannot read the entry {entry}"),
            Self::NoState => f.write_str("it has a step, and not how the clock stood before that"),
        }
    }
}
