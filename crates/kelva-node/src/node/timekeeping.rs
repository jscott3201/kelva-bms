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
//! The first look belongs to the start, before the first entry of it: that has the trust in its stamp. Every other look is
//! one of the [supervisor's](super::supervisor), on its thread. Asking the kernel does not block. A [chip](chip) can, so
//! another thread reads it, and only the first look waits for that, for [two seconds](LONGEST_READ) at most.
//!
//! # What is told
//!
//! Every step and every change has one line in the log. The [entries](entries) in the journal have the pace of those of a
//! part: one a minute at most of each of the two kinds, and what was held back in the next one.
//!
//! The design is the note on units, locale and time, `docs/design/units-locale-time.md` (AIO-83), "Clock trust and steps".

mod chip;
pub(super) mod entries;
mod judge;

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::clock::trust::{BootWait, ClockDecider, ClockTrust};
use kelva_base::clock::{BootId, Clock, Moment};
use kelva_base::store::Writer;
use kelva_kernel_clock::KernelClock;
use tracing::{info, warn};

use self::chip::Reader;
use self::entries::{Change, Recalled, Steps, direction};
use self::judge::{Chip, Clocks, Facts, Found, Judge, Kernel, Seen};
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

/// Looks at the clock, and says what it has found.
pub(super) struct Watch {
    clock: Clock,
    kernel: Box<dyn FnMut() -> io::Result<KernelClock> + Send>,
    /// Whether the log has why the kernel cannot say.
    has_told_why: bool,
    chip: Reader,
    judge: Judge,
    trust: ClockDecider,
    /// Both clocks at the last look.
    last: Moment,
    /// What the first look has found, until there is somebody to tell.
    first: Option<Found>,
    steps: Pace<Steps>,
    changes: Pace<Change>,
    on_time_lost: Option<OnTimeLost>,
}

impl Watch {
    /// Looks for the first time in this process. The journal in the store of `writer` has what was found before in this
    /// boot. It may block, for [two seconds](LONGEST_READ) and for as long as the disk takes.
    pub(super) fn begin(
        timekeeping: Timekeeping,
        clock: Clock,
        boot: &BootId,
        writer: &mut Writer,
    ) -> Self {
        let Timekeeping {
            mut kernel,
            chips,
            build_date,
        } = timekeeping;
        let Recalled { known, newest } = Recalled::of(writer, boot, clock.now().monotonic());
        let mut judge = Judge::new(Facts { build_date, newest }, known);
        let mut chip = Reader::new(chips, clock.clone());
        let mut has_told_why = false;
        let kernel_says = ask(&mut kernel, &mut has_told_why);
        let (found, last) = look(&mut judge, &mut chip, &clock, kernel_says, LONGEST_READ);
        #[expect(
            clippy::disallowed_methods,
            reason = "the one place that decides for the node"
        )]
        let trust = ClockDecider::new(found.now.state);
        Self {
            clock,
            kernel,
            has_told_why,
            chip,
            judge,
            trust,
            last,
            first: Some(found),
            steps: Pace::default(),
            changes: Pace::default(),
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
        if let Some(first) = self.first.take() {
            self.tell(&first, entries);
        }
        let kernel = ask(&mut self.kernel, &mut self.has_told_why);
        let no_time = Duration::ZERO;
        let (found, now) = look(
            &mut self.judge,
            &mut self.chip,
            &self.clock,
            kernel,
            no_time,
        );
        let last = std::mem::replace(&mut self.last, now);
        if found.step.is_some_and(|(step, _)| step.is_forward) {
            self.time_may_be_lost(last, now);
        }
        self.tell(&found, entries);
    }

    /// Everybody who asks has the new answer before anything is written of it.
    fn tell(&mut self, found: &Found, entries: &mut Option<Entries>) {
        let Found { step, before, now } = found;
        self.trust.tell(step.map(|(step, _)| step), now.state);
        if let Some((step, reason)) = step {
            let (direction, amount_ms) = (direction(*step), step.by.as_millis());
            let reason = reason.code();
            warn!(direction, amount_ms, reason, "the clock was stepped");
        }
        let change = Change::of(found);
        if change.is_some() {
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
        let step = self.steps.look(step.map(Steps::of), at);
        let change = self.changes.look(change, at);
        if let Some(entries) = entries {
            // In this order: a step that comes after a change says that the change does not have it.
            step.into_iter()
                .for_each(|step| entries.put(Telling::Steps(step)));
            change
                .into_iter()
                .for_each(|change| entries.put(Telling::Trust(change)));
        }
    }

    /// The time of day went forward. It can be time in which the machine stood still and no clock but that one shows it, so
    /// what follows one frame of a rule may not go on from the frame before.
    ///
    /// Nobody [listens](Self::on_time_lost) yet: the call for all rules is AIO-692. A step back is none, because the rules
    /// run by the boot clock. One from before this process is none either, because every rule begins anew with it.
    fn time_may_be_lost(&mut self, before: Moment, after: Moment) {
        if let Some(on_time_lost) = &mut self.on_time_lost {
            on_time_lost(before, after);
        }
    }

    /// Has `listener` told of each step forward from now on, on the thread of the supervisor. It must not block.
    #[cfg_attr(not(test), expect(dead_code, reason = "the rules listen with AIO-692"))]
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
        if let Some(left) = self.changes.left() {
            let (count, reason) = (left.count, left.news.state().reason.code());
            info!(
                count,
                reason, "the last changes of the trust in the clock have no entry in the journal"
            );
        }
    }
}

/// What the kernel says. The log has once why it cannot say.
fn ask(
    kernel: &mut (dyn FnMut() -> io::Result<KernelClock> + Send),
    has_told_why: &mut bool,
) -> Kernel {
    match kernel() {
        Ok(clock) if clock.is_synchronised => Kernel::Synchronised(clock.max_error),
        Ok(_) => Kernel::NotSynchronised,
        Err(error) => {
            if !std::mem::replace(has_told_why, true) {
                warn!(%error, "the system cannot say whether its clock is synchronised");
            }
            Kernel::CannotSay
        }
    }
}

/// Looks once, and waits for the clock chip no longer than `limit`.
fn look(
    judge: &mut Judge,
    chip: &mut Reader,
    clock: &Clock,
    kernel: Kernel,
    limit: Duration,
) -> (Found, Moment) {
    let chip = match judge.wants_the_chip(kernel, clock.now().monotonic()) {
        true => chip.read(limit),
        false => Chip::Unreadable,
    };
    let read = clock.now();
    let now = Clocks::from(read);
    (judge.look(Seen { now, kernel, chip }), read)
}

#[cfg(test)]
mod tests;
