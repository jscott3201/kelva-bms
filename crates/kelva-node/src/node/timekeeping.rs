//! Watches the clock of the system: whether it is trusted, and whether somebody has set it.
//!
//! The node never sets the clock. It asks the kernel once a second whether a time service keeps it right, and compares how
//! far the time of day and the boot clock have gone on since the last look. What follows is for every service alike, which
//! ask the one [handle](kelva_base::clock::trust::ClockTrust) for it.
//!
//! # When it is trusted
//!
//! While it is synchronised, and for seven days after that unless it is stepped. Before the first synchronisation of a boot
//! it is also trusted when the system took the time from a clock chip that has kept it while the machine was off. A chip
//! that lost its power begins somewhere in the past, and Linux takes that as well. So the chip's own time has to agree with
//! the system clock, and neither may be before the build of the node or before what the journal has from an earlier boot.
//!
//! That is judged once, at the first look of a boot. Its answer is in the journal, a no as well, and a process that is
//! started again takes it from there. So nobody gets trust for a clock that was set by hand by starting the node again.
//!
//! # Where it runs
//!
//! The first look belongs to the start, before the first entry of it: that has the trust in its stamp. After that the
//! [supervisor](super::supervisor) looks on its thread, and each scan thread [once more](shared) after its last frame.
//! Asking the kernel does not block. A [chip](chip) can, so another thread reads it, and only the first look waits for that,
//! for [two seconds](LONGEST_READ) at most.
//!
//! # What is told
//!
//! Every step and every change has one line in the log. The [entries](entries) in the journal have the pace of those of a
//! part: one a minute at most of each of the two kinds, and what was held back in the next one.
//!
//! The next process of this boot goes on from them, so a node that is stopped in order leaves one more of the trust. It has
//! the last synchronisation, of which there is no change. After a kill that is not known, and the one of the change before
//! counts.
//!
//! The design is the note on units, locale and time, `docs/design/units-locale-time.md` (AIO-83), "Clock trust and steps".

mod chip;
pub(super) mod entries;
mod judge;
mod shared;

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::clock::trust::{BootWait, ClockDecider, ClockTrust};
use kelva_base::clock::{BootId, Clock, Moment};
use kelva_base::store::Writer;
use kelva_kernel_clock::KernelClock;
use tracing::{info, warn};

use self::chip::Reader;
use self::entries::{Change, Recalled, Steps, direction};
use self::judge::{Chip, Clocks, Facts, Found, Judge, Kernel, Seen};
pub(super) use self::shared::SharedWatch;
use super::StartFailed;
use super::entries::{Entries, Telling};
use super::supervisor::pace::Pace;

/// How long the first look waits for the clock chip.
const LONGEST_READ: Duration = Duration::from_secs(2);

/// When this build was made, in seconds since 1970: the time of its commit. A release sets it, and a build without it
/// trusts no clock chip.
const BUILD_DATE: Option<u64> = match option_env!("SOURCE_DATE_EPOCH") {
    Some(text) => Some(seconds(text)),
    None => None,
};

/// Reads `SOURCE_DATE_EPOCH`. What is no whole number of seconds does not compile.
#[expect(
    clippy::panic,
    reason = "it runs in the compiler, and a build with a wrong date must not be"
)]
const fn seconds(text: &str) -> u64 {
    match u64::from_str_radix(text, 10) {
        Ok(seconds) => seconds,
        Err(_) => panic!("SOURCE_DATE_EPOCH is no whole number of seconds"),
    }
}

/// Where the node learns what the system knows of its clock.
pub struct Timekeeping {
    /// Asks the kernel whether the clock is synchronised. It must not block.
    pub kernel: Box<dyn FnMut() -> io::Result<KernelClock> + Send>,
    /// The folder in which the system has its clock chips.
    pub chips: PathBuf,
    /// The date of the build. Without it no clock chip is trusted.
    pub build_date: Option<SystemTime>,
}

impl Timekeeping {
    /// That of the system on which the node runs.
    #[must_use]
    pub fn of_the_system() -> Self {
        let since = BUILD_DATE.map(Duration::from_secs);
        Self {
            kernel: Box::new(kelva_kernel_clock::read),
            chips: chip::OF_LINUX.into(),
            build_date: since.and_then(|since| UNIX_EPOCH.checked_add(since)),
        }
    }
}

impl fmt::Debug for Timekeeping {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("Timekeeping");
        shown.field("chips", &self.chips);
        shown.field("build_date", &self.build_date);
        shown.finish_non_exhaustive()
    }
}

/// Whoever is told that the time of day went forward, with the reading before that and the one after it.
type OnTimeLost = Box<dyn FnMut(Moment, Moment) + Send>;

/// Asks the system, and works out what follows.
struct Observer {
    clock: Clock,
    kernel: Box<dyn FnMut() -> io::Result<KernelClock> + Send>,
    /// Whether the log has why the kernel cannot say.
    has_told_why: bool,
    chip: Reader,
    judge: Judge,
}

impl Observer {
    /// Looks once, and waits for the clock chip no longer than `limit`. Gives the reading of the clock too.
    ///
    /// The kernel is asked before the clock is read, so that a time service which sets the clock in between is seen with
    /// the step it made. But whoever sets it in between has made the answer worthless, and nobody can tell the two apart by
    /// that answer. So it counts only when the clock was not stepped before the reading, and else the kernel is asked again.
    fn look(&mut self, limit: Duration) -> (Found, Moment) {
        let says = self.ask();
        let now = self.clock.now().monotonic();
        let chip = match self.judge.wants_the_chip(says, now) {
            true => self.chip.read(limit),
            false => Chip::Unreadable,
        };
        let read = self.clock.now();
        let now = Clocks::from(read);
        let kernel = match self.judge.step(now) {
            Some(_) => self.ask(),
            None => says,
        };
        (self.judge.look(Seen { now, kernel, chip }), read)
    }

    /// What the kernel says. The log has once why it cannot say.
    fn ask(&mut self) -> Kernel {
        match (self.kernel)() {
            Ok(clock) if clock.is_synchronised => Kernel::Synchronised(clock.max_error),
            Ok(_) => Kernel::NotSynchronised,
            Err(error) => {
                if !std::mem::replace(&mut self.has_told_why, true) {
                    warn!(%error, "the system cannot say whether its clock is synchronised");
                }
                Kernel::CannotSay
            }
        }
    }
}

/// Which look of a process it is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Turn {
    First,
    Later,
    /// The node stops, and there is no look after it that has an entry.
    Last,
}

/// Whether the first look at the clock goes on. It is for whoever waits for the step of the start that the look belongs to,
/// and is to say what did not answer. A clone says the same.
#[derive(Clone, Default)]
pub(super) struct FirstLook(Arc<AtomicBool>);

impl FirstLook {
    /// Why the start ends, when this is what its step has said: it was the clock and not the disk that did not answer in
    /// time, when the look still goes on.
    pub(super) fn or_the_disk(&self, why: StartFailed) -> StartFailed {
        match why {
            StartFailed::NoAnswer(_) if self.0.load(Ordering::Acquire) => StartFailed::Clock,
            why => why,
        }
    }
}

/// Looks at the clock, and says what it has found.
pub(super) struct Watch {
    observer: Observer,
    trust: ClockDecider,
    /// Both clocks at the last look.
    last: Moment,
    /// What the first look has found, until there is somebody to tell.
    first: Option<Found>,
    steps: Pace<Steps>,
    changes: Pace<Change>,
    /// What is to be stored, until the supervisor takes it. It has the entries.
    waiting: Vec<Telling>,
    on_time_lost: Option<OnTimeLost>,
}

impl Watch {
    /// Looks for the first time in this process. The journal in the store of `writer` has what was found before in this
    /// boot. It may block, for [two seconds](LONGEST_READ) and for as long as the disk takes. `first_look` says meanwhile
    /// whether it is at the clock.
    pub(super) fn begin(
        timekeeping: Timekeeping,
        clock: Clock,
        boot: &BootId,
        writer: &mut Writer,
        first_look: &FirstLook,
    ) -> Self {
        let Timekeeping {
            kernel,
            chips,
            build_date,
        } = timekeeping;
        let began = clock.now();
        let Recalled { known, newest } = Recalled::of(writer, boot, began.monotonic());
        let facts = Facts { build_date, newest };
        let mut observer = Observer {
            chip: Reader::new(chips, clock.clone()),
            clock,
            kernel,
            has_told_why: false,
            judge: Judge::new(facts, known, began.into()),
        };
        first_look.0.store(true, Ordering::Release);
        let (found, last) = observer.look(LONGEST_READ);
        first_look.0.store(false, Ordering::Release);
        #[expect(
            clippy::disallowed_methods,
            reason = "the one place that decides for the node"
        )]
        let trust = ClockDecider::new(found.now.state);
        Self {
            observer,
            trust,
            last,
            first: Some(found),
            steps: Pace::default(),
            changes: Pace::default(),
            waiting: Vec::new(),
            on_time_lost: None,
        }
    }

    /// The handle for everybody who asks.
    pub(super) fn trust(&self) -> ClockTrust {
        self.trust.trust()
    }

    /// Looks again, and waits for nothing. What is to be stored goes into `entries`, and the first time so does what the
    /// first look has found.
    pub(super) fn look(&mut self, entries: &mut Option<Entries>) {
        self.look_in(Turn::Later);
        self.hand_over(entries);
    }

    /// The same on a scan thread, which has no entries. What is to be stored waits for the next look that has.
    fn look_after_the_frames(&mut self) {
        self.look_in(Turn::Later);
    }

    /// Looks for the last time that has an entry. That of the trust does not wait for its minute. There is one when the clock
    /// is synchronised or when the state has no stored entry, and otherwise the next process finds all that it needs.
    pub(super) fn look_at_the_end(&mut self, entries: &mut Option<Entries>) {
        self.look_in(Turn::Last);
        self.hand_over(entries);
    }

    /// Puts what is to be stored into `entries`. Without them it has none, and counts as refused.
    fn hand_over(&mut self, entries: &mut Option<Entries>) {
        let waiting = std::mem::take(&mut self.waiting);
        if let Some(entries) = entries {
            waiting.into_iter().for_each(|telling| entries.put(telling));
        }
    }

    fn look_in(&mut self, turn: Turn) {
        if let Some(first) = self.first.take() {
            self.tell(&first, Turn::First);
        }
        let (found, now) = self.observer.look(Duration::ZERO);
        let last = std::mem::replace(&mut self.last, now);
        if found.step.is_some_and(|(step, _)| step.is_forward) {
            self.time_may_be_lost(last, now);
        }
        self.tell(&found, turn);
    }

    /// Everybody who asks has the new answer before anything is written of it.
    fn tell(&mut self, found: &Found, turn: Turn) {
        let Found { step, before, now } = found;
        self.trust.tell(step.map(|(step, _)| step), now.state);
        if let Some((step, reason)) = step {
            let (direction, amount_ms) = (direction(*step), step.by.as_millis());
            let reason = reason.code();
            warn!(direction, amount_ms, reason, "the clock was stepped");
        }
        let change = Change::of(found);
        // Whoever started the node waits for this line, also when an earlier process of this boot has found the same.
        if change.is_some() || turn == Turn::First {
            let before = before.map(|before| before.reason.code());
            let (reason, wait) = (now.state.reason.code(), now.state.wait.code());
            match (now.state.is_trusted(), now.state.wait) {
                (true, _) => info!(before, reason, wait, "the clock is trusted"),
                // The time service may need a while after each boot.
                (false, BootWait::Waiting) => {
                    info!(before, reason, wait, "the clock is not trusted yet");
                }
                (false, _) => warn!(before, reason, wait, "the clock is not trusted"),
            }
        }
        let at = now.last.boot;
        let step = step.map(|step| Steps::of(step, now.last));
        let step = self.steps.look(step, at);
        let change = match (change, turn) {
            (change, Turn::First | Turn::Later) => self.changes.look(change, at),
            (Some(change), Turn::Last) => Some(self.changes.at_once(change, at)),
            (None, Turn::Last) => {
                let is_wanted = now.is_synchronised() || self.changes.waits();
                is_wanted.then(|| self.changes.once_more(Change::none(*now), at))
            }
        };
        self.waiting.extend(step.map(Telling::Steps));
        self.waiting.extend(change.map(Telling::Trust));
    }

    /// The time of day went forward. It can be time in which the machine stood still and no clock but that one shows it, so
    /// what follows one frame of a rule may not go on from the frame before.
    ///
    /// A step back is none, because the rules run by the boot clock. One from before this process is none either, because every
    /// rule begins anew with it.
    fn time_may_be_lost(&mut self, before: Moment, after: Moment) {
        if let Some(on_time_lost) = &mut self.on_time_lost {
            on_time_lost(before, after);
        }
    }

    /// Has `listener` told of each step forward from now on, on the thread that finds it: that of the supervisor, or a scan
    /// thread after its last frame. It must not block.
    pub(super) fn on_time_lost(&mut self, listener: impl FnMut(Moment, Moment) + Send + 'static) {
        self.on_time_lost = Some(Box::new(listener));
    }

    /// Says in the log how many steps and changes have no entry that is stored. It is for after the end of the journal.
    pub(super) fn tell_of_the_untold(&mut self) {
        if let Some(left) = self.steps.left() {
            let count = left.count;
            info!(
                count,
                "the last steps of the clock have no entry in the journal"
            );
        }
        // An entry that is only there for the last synchronisation has no change.
        if let Some(left) = self.changes.left().filter(|left| left.count > 0) {
            let (count, reason) = (left.count, left.news.state().reason.code());
            info!(
                count,
                reason, "the last changes of the trust in the clock have no entry in the journal"
            );
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
