//! Works out whether the clock is trusted. Nothing in here asks the system or the store: what a look has seen goes in, and
//! what is to be told of it comes out.

use std::time::{Duration, SystemTime};

use kelva_base::clock::trust::{BootWait, ClockState, ClockStep, TrustReason};
use kelva_base::clock::{Moment, MonotonicTime};

use super::entries::StepReason;

/// The most that a synchronised clock can be off by the kernel's own count. That count grows by 500 µs a second, and a
/// time service can ask as rarely as every 2,048 s, so a clock with a healthy one stays well below it.
const LARGEST_ERROR: Duration = Duration::from_secs(5);

/// How long the clock is trusted after it was synchronised last. One that runs free is off by a minute at most by then.
const KEPT_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// How far the clock chip and the system clock can have drifted apart without a time server: more than a year at 40 parts
/// in a million. A chip that has lost its power is off by years.
const ROOM: Duration = Duration::from_secs(30 * 60);

/// How long the node waits for a trusted clock after it has first looked in a boot.
const LONGEST_WAIT: Duration = Duration::from_secs(120);

/// A step is more than this. A clock that is put right little by little never moves so far in a second.
const LARGEST_SLEW: Duration = Duration::from_secs(2);

/// Both clocks at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Clocks {
    pub(super) boot: MonotonicTime,
    pub(super) civil: SystemTime,
}

impl From<Moment> for Clocks {
    fn from(moment: Moment) -> Self {
        Self {
            boot: moment.monotonic(),
            civil: moment.civil(),
        }
    }
}

/// What the kernel says of its clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kernel {
    /// A time service keeps it right, and it is off by so much at most.
    Synchronised(Duration),
    NotSynchronised,
    CannotSay,
}

/// What the system says of the clock chip that it took its time from at the boot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Chip {
    /// It took the time from none.
    None,
    /// There can be one, and it has not answered.
    Unreadable,
    /// The time of the chip, and that of the system clock right after it.
    Tells {
        chip: SystemTime,
        system: SystemTime,
    },
}

/// The time of the newest entry that an earlier boot has left in the journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Newest {
    /// There is no such entry.
    None,
    At(SystemTime),
    /// It cannot be read.
    Unreadable,
}

/// What the time of a clock chip is held against.
#[derive(Clone, Copy, Debug)]
pub(super) struct Facts {
    pub(super) build_date: Option<SystemTime>,
    pub(super) newest: Newest,
}

impl Facts {
    /// Whether the chip has kept the time while the machine was off, and the system clock has it.
    fn judge(&self, chip: Chip) -> TrustReason {
        let (chip, system) = match chip {
            Chip::None => return TrustReason::NoBatteryBackedClock,
            Chip::Unreadable => return TrustReason::ChipUnreadable,
            Chip::Tells { chip, system } => (chip, system),
        };
        let (earlier, later) = (chip.min(system), chip.max(system));
        if is_more_than_the_room(earlier, later) {
            return TrustReason::ChipDiffers;
        }
        match self.build_date {
            None => return TrustReason::NoBuildDate,
            Some(build_date) if earlier < build_date => return TrustReason::BeforeTheBuildDate,
            Some(_) => {}
        }
        match self.newest {
            Newest::Unreadable => TrustReason::JournalUnreadable,
            Newest::At(newest) if is_more_than_the_room(earlier, newest) => {
                TrustReason::BeforeTheJournal
            }
            Newest::None | Newest::At(_) => TrustReason::BatteryBackedClock,
        }
    }
}

/// Whether `later` is later than `earlier` by more than two clocks drift apart.
fn is_more_than_the_room(earlier: SystemTime, later: SystemTime) -> bool {
    later.duration_since(earlier).is_ok_and(|by| by > ROOM)
}

/// What is known of the clock after a look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Known {
    pub(super) state: ClockState,
    /// When the node looked for the first time in this boot. The wait begins there.
    pub(super) first_look: MonotonicTime,
    /// The newest look that found the clock synchronised in this boot. The time that is lost in a pause of the machine is to
    /// be worked out from it (AIO-405).
    pub(super) last_sync: Option<Clocks>,
    /// Both clocks at the last look.
    pub(super) last: Clocks,
    /// Whether the journal has a step that a later look has found, and that ended the trust. Never so after a look.
    pub(super) was_stepped: bool,
}

impl Known {
    /// Whether a time service keeps the clock right now.
    pub(super) fn is_synchronised(&self) -> bool {
        self.state.reason == TrustReason::Synchronised
    }

    /// This, when a later look has found a step and has the clocks `at`. `is_trusted` is whether the clock was trusted when
    /// that step got its entry.
    ///
    /// A step ends every trust but that of a synchronisation. So a clock that is trusted after one was synchronised at that
    /// look or since.
    pub(super) fn stepped(self, at: Clocks, is_trusted: bool) -> Self {
        let holds = is_trusted && self.is_synchronised();
        Self {
            last: at,
            was_stepped: !holds,
            ..self
        }
    }

    /// Whether the clock chip still counts at `now`: it has not answered, and the wait goes on.
    pub(super) fn waits_for_the_chip(&self, now: MonotonicTime) -> bool {
        let is_unread = self.state.reason == TrustReason::ChipUnreadable;
        is_unread && self.state.wait == BootWait::Waiting && !self.has_waited(now)
    }

    /// Whether the longest time for the wait is over.
    fn has_waited(&self, now: MonotonicTime) -> bool {
        let waited = now.checked_duration_since(self.first_look);
        waited.is_none_or(|waited| waited >= LONGEST_WAIT)
    }

    /// Whether it was synchronised not too long ago.
    fn is_kept(&self, now: MonotonicTime) -> bool {
        let last = self.last_sync.map(|last| last.boot);
        let since = last.and_then(|last| now.checked_duration_since(last));
        since.is_some_and(|since| since <= KEPT_FOR)
    }

    /// The reason that follows at `now`, when the clock is not synchronised.
    fn on_its_own(
        &self,
        now: MonotonicTime,
        is_stepped: bool,
        judge: impl FnOnce() -> TrustReason,
    ) -> TrustReason {
        let before = self.state.reason;
        match before {
            _ if (before.is_trusted() || self.waits_for_the_chip(now)) && is_stepped => {
                TrustReason::Stepped
            }
            TrustReason::Synchronised | TrustReason::Kept if self.is_kept(now) => TrustReason::Kept,
            TrustReason::Synchronised | TrustReason::Kept => TrustReason::TooLongAgo,
            TrustReason::ChipUnreadable if self.waits_for_the_chip(now) => judge(),
            TrustReason::CannotSay | TrustReason::ErrorTooLarge => TrustReason::NotSynchronised,
            _ => before,
        }
    }
}

/// What a look has seen.
#[derive(Clone, Copy, Debug)]
pub(super) struct Seen {
    pub(super) now: Clocks,
    pub(super) kernel: Kernel,
    /// It is not looked at when the chip [does not count](Judge::wants_the_chip).
    pub(super) chip: Chip,
}

/// What a look has found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) step: Option<(ClockStep, StepReason)>,
    /// The state before it. `None` at the first look of a boot.
    pub(super) before: Option<ClockState>,
    pub(super) now: Known,
}

/// Goes from look to look.
#[derive(Debug)]
pub(super) struct Judge {
    facts: Facts,
    known: Option<Known>,
    /// Both clocks at the last look, or at a reading from before the first one of a boot.
    last: Clocks,
    /// Whether the last look was one of an earlier process.
    was_down: bool,
}

impl Judge {
    /// One that goes on from what the journal has of this boot, or begins with the first look of a boot. `began` is a
    /// reading from before anything was asked for that look.
    pub(super) fn new(facts: Facts, known: Option<Known>, began: Clocks) -> Self {
        Self {
            facts,
            known,
            last: known.map_or(began, |known| known.last),
            was_down: known.is_some(),
        }
    }

    /// The step that a look finds which reads the clocks as `now`.
    pub(super) fn step(&self, now: Clocks) -> Option<ClockStep> {
        step(self.last, now)
    }

    /// Whether the next look needs the clock chip. The kernel comes first, and there is one look at the chip in a boot.
    pub(super) fn wants_the_chip(&self, kernel: Kernel, now: MonotonicTime) -> bool {
        let is_alone = kernel != Kernel::CannotSay && !is_synchronised(kernel);
        is_alone && self.known.is_none_or(|known| known.waits_for_the_chip(now))
    }

    /// Takes what a look has seen.
    pub(super) fn look(&mut self, seen: Seen) -> Found {
        let Seen { now, kernel, chip } = seen;
        let before = self.known;
        let step = self.step(now);
        let is_stepped = step.is_some() || before.is_some_and(|before| before.was_stepped);
        let is_synchronised = is_synchronised(kernel);
        let reason = match (&before, kernel) {
            (_, Kernel::CannotSay) => TrustReason::CannotSay,
            _ if is_synchronised => TrustReason::Synchronised,
            (None, _) => match self.facts.judge(chip) {
                // Whatever the chip says, the system clock does not have its time from there any more.
                TrustReason::BatteryBackedClock | TrustReason::ChipUnreadable if is_stepped => {
                    TrustReason::Stepped
                }
                reason => reason,
            },
            (Some(before), _) => before.on_its_own(now.boot, is_stepped, || self.facts.judge(chip)),
        };
        // The chip may still answer.
        let is_open = reason == TrustReason::ChipUnreadable
            && before.is_none_or(|before| before.waits_for_the_chip(now.boot));
        let reason = match kernel {
            Kernel::Synchronised(_) if !reason.is_trusted() && !is_open => {
                TrustReason::ErrorTooLarge
            }
            _ => reason,
        };
        let wait = match before.map(|before| (before.state.wait, before.has_waited(now.boot))) {
            Some((ended @ (BootWait::Trusted | BootWait::Untrusted), _)) => ended,
            _ if reason.is_trusted() => BootWait::Trusted,
            Some((BootWait::Waiting, true)) => BootWait::Untrusted,
            // Nobody will ever say.
            _ if reason == TrustReason::CannotSay => BootWait::Untrusted,
            _ => BootWait::Waiting,
        };
        let last_sync = before.and_then(|before| before.last_sync);
        let why = match (is_synchronised && last_sync.is_none(), self.was_down) {
            (true, _) => StepReason::FirstSynchronisation,
            (false, true) => StepReason::WhileTheNodeWasDown,
            (false, false) => StepReason::ClockSet,
        };
        let known = Known {
            state: ClockState { reason, wait },
            first_look: before.map_or(now.boot, |before| before.first_look),
            last_sync: if is_synchronised {
                Some(now)
            } else {
                last_sync
            },
            last: now,
            was_stepped: false,
        };
        self.known = Some(known);
        self.last = now;
        self.was_down = false;
        Found {
            step: step.map(|step| (step, why)),
            before: before.map(|before| before.state),
            now: known,
        }
    }
}

fn is_synchronised(kernel: Kernel) -> bool {
    matches!(kernel, Kernel::Synchronised(error) if error <= LARGEST_ERROR)
}

/// The step between two looks: how much further one clock went than the other. However late a look comes, and however long
/// the machine slept, both have gone on by the same.
fn step(last: Clocks, now: Clocks) -> Option<ClockStep> {
    let passed = now.boot.checked_duration_since(last.boot)?;
    let expected = last.civil.checked_add(passed)?;
    let (is_forward, by) = match now.civil.duration_since(expected) {
        Ok(by) => (true, by),
        Err(behind) => (false, behind.duration()),
    };
    (by > LARGEST_SLEW).then_some(ClockStep { is_forward, by })
}

#[cfg(test)]
mod tests;
