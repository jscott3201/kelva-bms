//! Whether the time of day can be trusted, and why.
//!
//! There is one answer for the whole node. `kelva-node` works it out once a second and gives it to a [`ClockDecider`].
//! Everybody else has a [`ClockTrust`] and asks it [now](ClockTrust::now), at the moment of the act that hangs on it. Keep
//! the handle and never the answer, and decide nothing of this on your own. Whoever records a time along with the answer
//! takes both from one [reading](ClockTrust::read).
//!
//! Whoever has to act on a change [follows](ClockTrust::follow) the steps of the clock and the changes of the answer.
//!
//! # The wait after a boot
//!
//! What a claim from before a boot is worth hangs on the time of day, and a time service needs a while to set it. So the
//! node waits for the first trusted clock of a boot, for a limited time. [`BootWait`] says how that stands. It ends once,
//! and then says for the rest of the boot how it ended, whatever becomes of the trust.
//!
//! The design is the note on units, locale and time, `docs/design/units-locale-time.md` (AIO-83), "Clock trust and steps".

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::{Clock, Moment};

/// How many events are kept for those who follow. More than the clock of a healthy machine makes in years.
const KEPT: usize = 64;

/// Why the time of day is trusted, or why it is not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustReason {
    /// Trusted: the system says that a time service keeps the clock right, and how far off it can be is little enough.
    Synchronised,
    /// Trusted: it was synchronised not long ago in this boot, and nobody has set it since.
    Kept,
    /// Trusted: the system took the time from a clock chip with a battery at this boot, and it was not synchronised yet.
    BatteryBackedClock,
    /// The system cannot say whether its clock is synchronised.
    CannotSay,
    /// The system says that its clock is not synchronised. Before, it could not say so, or the clock could be off by
    /// [too much](Self::ErrorTooLarge). What was so before that does not count.
    NotSynchronised,
    /// The system says that its clock is synchronised, and how far off it can be is too much. No clock chip speaks for it
    /// either.
    ErrorTooLarge,
    /// It was not synchronised in this boot, and the system did not take the time from a clock chip.
    NoBatteryBackedClock,
    /// The same, and the clock chip cannot be read.
    ChipUnreadable,
    /// The same, and the clock chip has another time than the system. It has most likely lost its power.
    ChipDiffers,
    /// The same, and this build does not say how old it is, so nothing shows that the clock chip is right.
    NoBuildDate,
    /// The same, and the clock is earlier than the date of the build.
    BeforeTheBuildDate,
    /// The same, and the clock is earlier than the newest entry that an earlier boot has left in the journal.
    BeforeTheJournal,
    /// The same, and that entry cannot be read.
    JournalUnreadable,
    /// Somebody has set the clock since it was trusted, and it was not synchronised after that.
    Stepped,
    /// It was synchronised in this boot, and that is too long ago.
    TooLongAgo,
}

impl TrustReason {
    /// Every reason.
    pub const ALL: [Self; 15] = [
        Self::Synchronised,
        Self::Kept,
        Self::BatteryBackedClock,
        Self::CannotSay,
        Self::NotSynchronised,
        Self::ErrorTooLarge,
        Self::NoBatteryBackedClock,
        Self::ChipUnreadable,
        Self::ChipDiffers,
        Self::NoBuildDate,
        Self::BeforeTheBuildDate,
        Self::BeforeTheJournal,
        Self::JournalUnreadable,
        Self::Stepped,
        Self::TooLongAgo,
    ];

    /// Whether the clock is trusted for this reason.
    #[must_use]
    pub const fn is_trusted(self) -> bool {
        matches!(
            self,
            Self::Synchronised | Self::Kept | Self::BatteryBackedClock
        )
    }

    /// Its one spelling, in the log and in the entries of the journal, which stay for good.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Synchronised => "synchronised",
            Self::Kept => "kept",
            Self::BatteryBackedClock => "battery_backed_clock",
            Self::CannotSay => "cannot_say",
            Self::NotSynchronised => "not_synchronised",
            Self::ErrorTooLarge => "error_too_large",
            Self::NoBatteryBackedClock => "no_battery_backed_clock",
            Self::ChipUnreadable => "chip_unreadable",
            Self::ChipDiffers => "chip_differs",
            Self::NoBuildDate => "no_build_date",
            Self::BeforeTheBuildDate => "before_the_build_date",
            Self::BeforeTheJournal => "before_the_journal",
            Self::JournalUnreadable => "journal_unreadable",
            Self::Stepped => "stepped",
            Self::TooLongAgo => "too_long_ago",
        }
    }
}

impl fmt::Display for TrustReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// How the wait for the first trusted clock of a boot stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootWait {
    /// It goes on. What hangs on the time of day is not decided yet.
    Waiting,
    /// It has ended, because the clock was trusted.
    Trusted,
    /// It has ended without a trusted clock: the time for it was over, or the system cannot say.
    Untrusted,
}

impl BootWait {
    /// Every phase.
    pub const ALL: [Self; 3] = [Self::Waiting, Self::Trusted, Self::Untrusted];

    /// Its one spelling, in the entries of the journal, which stay for good.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Trusted => "trusted",
            Self::Untrusted => "untrusted_after_the_wait",
        }
    }
}

/// What the node knows of its clock at one moment. The two belong together: nobody sees a new answer with an old phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockState {
    /// Why the clock is trusted or not.
    pub reason: TrustReason,
    /// How the wait after the boot stands.
    pub wait: BootWait,
}

impl ClockState {
    /// Whether the clock is trusted now.
    #[must_use]
    pub const fn is_trusted(self) -> bool {
        self.reason.is_trusted()
    }
}

/// The time of day has moved apart from the boot clock at once: somebody or something has set it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockStep {
    /// Whether the time of day went forward. That can be time that was lost.
    pub is_forward: bool,
    /// By how much.
    pub by: Duration,
}

/// What those who [follow](ClockTrust::follow) the clock are told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockEvent {
    /// The clock was stepped. When that changes the state, the change comes right after it.
    Stepped(ClockStep),
    /// The state has changed, or the phase of the wait alone.
    Changed {
        /// What it was.
        before: ClockState,
        /// What it is.
        after: ClockState,
    },
}

/// Both times of a clock, and whether the time of day was trusted when they were read. Only [`ClockTrust::read`] makes one,
/// so nobody puts a time beside an answer that is not its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Reading {
    /// Both times.
    pub moment: Moment,
    /// Whether [`civil`](Moment::civil) of it is trusted.
    pub is_trusted: bool,
}

/// Says whether the time of day can be trusted. Clone it freely: every clone gives the same answer.
#[derive(Clone, Debug)]
pub struct ClockTrust(Arc<Mutex<Known>>);

#[derive(Debug)]
struct Known {
    state: ClockState,
    /// The newest events.
    events: VecDeque<ClockEvent>,
    /// How many there were in all.
    count: u64,
}

impl ClockTrust {
    /// The answer at this moment, with its reason and the phase of the wait. It does not wait for anything.
    #[must_use]
    pub fn now(&self) -> ClockState {
        self.lock().state
    }

    /// Reads `clock`, and says whether its time of day is trusted. Carry the two on together, and do not ask again for the
    /// same act.
    ///
    /// The answer comes first and the time after it, because the order decides. A clock is set right before it is trusted.
    /// So a time that is read after a yes is from after that. Read the other way round, a time from before the first
    /// synchronisation, which can be years off, could get the yes that came after it. In this order a right time can get a
    /// no, and that is harmless.
    ///
    /// No order helps when somebody sets a clock that is trusted: the node sees that at its next look, a second later.
    #[must_use]
    pub fn read(&self, clock: &Clock) -> Reading {
        let is_trusted = self.now().is_trusted();
        Reading {
            moment: clock.now(),
            is_trusted,
        }
    }

    /// Follows what happens from now on. Whoever wants the state too follows first and asks for it after that: a change
    /// between the two is then told twice, and the other way round it would be missed.
    #[must_use]
    pub fn follow(&self) -> ClockEvents {
        ClockEvents {
            seen: self.lock().count,
            of: self.clone(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Known> {
        // Nothing in here can panic halfway.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Follows the clock from the moment when this was made.
#[derive(Debug)]
pub struct ClockEvents {
    of: ClockTrust,
    seen: u64,
}

impl ClockEvents {
    /// What has happened since the last call, in its order. It does not wait: whoever follows asks again and again, once a
    /// second is often enough. The number counts the events before these that are lost, because nobody asked for so long.
    /// The [state](ClockTrust::now) holds all the same.
    pub fn take(&mut self) -> (Vec<ClockEvent>, u64) {
        let known = self.of.lock();
        let new = known.count - self.seen;
        let kept =
            usize::try_from(new).map_or(known.events.len(), |new| new.min(known.events.len()));
        let events = known.events.range(known.events.len() - kept..);
        self.seen = known.count;
        (events.copied().collect(), new - kept as u64)
    }
}

/// The one end at which the answer is given. `kelva-node` has it, and no service.
#[derive(Debug)]
pub struct ClockDecider(ClockTrust);

impl ClockDecider {
    /// Begins with what the first look at the clock has found.
    #[must_use]
    pub fn new(state: ClockState) -> Self {
        Self(ClockTrust(Arc::new(Mutex::new(Known {
            state,
            events: VecDeque::new(),
            count: 0,
        }))))
    }

    /// The handle for everybody else.
    #[must_use]
    pub fn trust(&self) -> ClockTrust {
        self.0.clone()
    }

    /// Says what a look has found: whether the clock was stepped, and how it stands now. Nobody sees the one without the
    /// other.
    pub fn tell(&self, step: Option<ClockStep>, state: ClockState) {
        let mut known = self.0.lock();
        let before = std::mem::replace(&mut known.state, state);
        let changed = (before != state).then_some(ClockEvent::Changed {
            before,
            after: state,
        });
        for event in step.map(ClockEvent::Stepped).into_iter().chain(changed) {
            known.events.push_back(event);
            known.count += 1;
        }
        let too_many = known.events.len().saturating_sub(KEPT);
        known.events.drain(..too_many);
    }
}

/// The answer that a test gives, in place of the node. Clones of it share one.
#[cfg(any(test, feature = "simulated-clock"))]
#[derive(Clone, Debug)]
pub struct SimulatedTrust(Arc<ClockDecider>);

#[cfg(any(test, feature = "simulated-clock"))]
impl SimulatedTrust {
    /// A clock in this state, until the test [sets](Self::set) another one.
    #[must_use]
    #[expect(
        clippy::disallowed_methods,
        reason = "a test says itself whether its clock is trusted"
    )]
    pub fn new(state: ClockState) -> Self {
        Self(Arc::new(ClockDecider::new(state)))
    }

    /// A clock that is synchronised, and has ended the wait.
    #[must_use]
    pub fn trusted() -> Self {
        Self::new(ClockState {
            reason: TrustReason::Synchronised,
            wait: BootWait::Trusted,
        })
    }

    /// The clock of a system that cannot say, for which nobody waits.
    #[must_use]
    pub fn untrusted() -> Self {
        Self::new(ClockState {
            reason: TrustReason::CannotSay,
            wait: BootWait::Untrusted,
        })
    }

    /// The handle to give to a service.
    #[must_use]
    pub fn trust(&self) -> ClockTrust {
        self.0.trust()
    }

    /// Changes the state.
    pub fn set(&self, state: ClockState) {
        self.0.tell(None, state);
    }

    /// Tells of a step, and leaves the state as it is. The time itself is set with the
    /// [clock](super::SimulatedClock::set_civil).
    pub fn step(&self, step: ClockStep) {
        self.0.tell(Some(step), self.0.trust().now());
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    const WAITS: ClockState = ClockState {
        reason: TrustReason::NoBatteryBackedClock,
        wait: BootWait::Waiting,
    };
    const SYNCHRONISED: ClockState = ClockState {
        reason: TrustReason::Synchronised,
        wait: BootWait::Trusted,
    };
    const FORWARD: ClockStep = ClockStep {
        is_forward: true,
        by: Duration::from_secs(3600),
    };

    #[test]
    fn three_reasons_are_enough_for_trust_and_no_two_have_one_code() {
        let trusted = TrustReason::ALL.into_iter().filter(|it| it.is_trusted());
        let trusted: Vec<_> = trusted.map(TrustReason::code).collect();
        assert_eq!(trusted, ["synchronised", "kept", "battery_backed_clock"]);
        let codes: BTreeSet<_> = TrustReason::ALL.map(TrustReason::code).into();
        assert_eq!(codes.len(), TrustReason::ALL.len());
        let phases: BTreeSet<_> = BootWait::ALL.map(BootWait::code).into();
        assert_eq!(phases.len(), BootWait::ALL.len());
    }

    /// Whoever waits hears that the wait is over, also when the clock is no better than before.
    #[test]
    fn an_end_of_the_wait_alone_is_a_change() {
        let clock = SimulatedTrust::new(WAITS);
        let mut follower = clock.trust().follow();
        let ended = ClockState {
            wait: BootWait::Untrusted,
            ..WAITS
        };
        clock.set(ended);
        let changed = ClockEvent::Changed {
            before: WAITS,
            after: ended,
        };
        assert_eq!(follower.take(), (vec![changed], 0));
    }

    #[test]
    fn a_step_that_changes_the_state_is_told_before_the_change() {
        let decider = ClockDecider::new(SYNCHRONISED);
        let mut follower = decider.trust().follow();
        let stepped = ClockState {
            reason: TrustReason::Stepped,
            ..SYNCHRONISED
        };
        decider.tell(Some(FORWARD), stepped);
        let changed = ClockEvent::Changed {
            before: SYNCHRONISED,
            after: stepped,
        };
        let both = vec![ClockEvent::Stepped(FORWARD), changed];
        assert_eq!(follower.take(), (both, 0));
    }

    #[test]
    fn every_handle_has_the_new_answer_at_once_and_a_follower_hears_what_came_since() {
        let clock = SimulatedTrust::new(WAITS);
        let (early, mut follower) = (clock.trust(), clock.trust().follow());
        clock.set(WAITS);
        assert_eq!(follower.take(), (vec![], 0), "nothing has changed");
        clock.step(FORWARD);
        clock.set(SYNCHRONISED);
        assert_eq!(early.now(), SYNCHRONISED);
        let changed = ClockEvent::Changed {
            before: WAITS,
            after: SYNCHRONISED,
        };
        let both = vec![ClockEvent::Stepped(FORWARD), changed];
        assert_eq!(follower.take(), (both, 0));
        assert_eq!(follower.take(), (vec![], 0), "each is told once");
        assert_eq!(clock.trust().follow().take(), (vec![], 0));
    }

    #[test]
    fn a_follower_that_does_not_ask_for_long_hears_how_many_events_it_has_missed() {
        let clock = SimulatedTrust::trusted();
        let mut follower = clock.trust().follow();
        let step_by = |seconds| ClockStep {
            by: Duration::from_secs(seconds),
            ..FORWARD
        };
        let last = KEPT as u64 + 3;
        for seconds in 1..=last {
            clock.step(step_by(seconds));
        }
        let (events, missed) = follower.take();
        assert_eq!((events.len(), missed), (KEPT, 3));
        let newest = events.last();
        assert_eq!(newest, Some(&ClockEvent::Stepped(step_by(last))));
        clock.step(FORWARD);
        assert_eq!(follower.take(), (vec![ClockEvent::Stepped(FORWARD)], 0));
    }
}
