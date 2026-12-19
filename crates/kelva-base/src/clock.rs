//! The clock port: the one way the node reads time.
//!
//! [`Clock::now`] gives one [`Moment`], which holds two times read together:
//!
//! - [`Moment::monotonic`] measures: ages, deadlines, leases, periods. Nobody can set it and it
//!   never goes back.
//! - [`Moment::civil`] labels: records a person reads, and new ids. It is UTC, so daylight saving
//!   does not move it, but a person or a time sync can set it, forward or back. A difference
//!   between two civil times is not a duration that passed.
//!
//! ```
//! use std::time::Duration;
//!
//! use kelva_base::clock::{Clock, MonotonicTime};
//!
//! struct Lease {
//!     clock: Clock,
//!     ends: MonotonicTime,
//! }
//!
//! impl Lease {
//!     fn take(clock: Clock, length: Duration) -> Self {
//!         let ends = clock.now().monotonic().saturating_add(length);
//!         Self { clock, ends }
//!     }
//!
//!     fn has_ended(&self) -> bool {
//!         self.clock.now().monotonic() >= self.ends
//!     }
//! }
//!
//! let lease = Lease::take(Clock::system(), Duration::from_secs(3600));
//! assert!(!lease.has_ended());
//! ```
//!
//! # Who makes the clock
//!
//! A service takes a [`Clock`] when it is built and reads time from nothing else. `kelva-node`
//! makes the production clock; a test makes a `SimulatedClock` and steps it. `SystemTime::now`,
//! `Instant::now` and the `elapsed` of either read the operating system's clock around this port,
//! and break every run on simulated time.
//!
//! # Waiting
//!
//! The port tells time and does not wait. A service answers what is due at a moment; its caller
//! waits, then asks again. A timer that fired does not show that a deadline passed, because
//! timers need not count the time the machine was suspended, and this clock does.
//!
//! # The simulated clock
//!
//! `SimulatedClock` is behind the cargo feature `simulated-clock`, and a build without the feature
//! does not contain it. A crate of the node enables the feature in its `[dev-dependencies]` only.
//!
//! The design is the simulation bench note, `docs/design/simulation-bench.md` (AIO-212).

#[cfg(any(test, feature = "simulated-clock"))]
mod simulated;
mod system;

use std::time::{Duration, SystemTime};

#[cfg(any(test, feature = "simulated-clock"))]
pub use simulated::SimulatedClock;

/// The node's clock. Clone it freely: every clone tells the same time, and any thread may read it.
///
/// It is a type and not a trait, so that this crate alone decides what a clock is: production
/// code cannot bring one of its own.
#[derive(Clone, Debug)]
pub struct Clock(Source);

#[derive(Clone, Debug)]
enum Source {
    System,
    #[cfg(any(test, feature = "simulated-clock"))]
    Simulated(SimulatedClock),
}

impl Clock {
    /// The operating system's clock. Only `kelva-node` needs it: a service is given its clock.
    ///
    /// On Linux the monotonic time keeps counting while the machine is suspended, so a suspended
    /// node sees a gap when it resumes and not an instant. On other systems, where the node is
    /// developed and not installed, that is not promised.
    #[must_use]
    pub const fn system() -> Self {
        Self(Source::System)
    }

    /// What time it is, on both clocks. It does not block and cannot fail.
    #[must_use]
    pub fn now(&self) -> Moment {
        match &self.0 {
            Source::System => system::now(),
            #[cfg(any(test, feature = "simulated-clock"))]
            Source::Simulated(clock) => clock.now(),
        }
    }
}

/// One reading of a [`Clock`]: its monotonic and its civil time.
///
/// Only a clock makes one, so the two always belong together. The operating system has no call that
/// reads both; they are read back to back, monotonic time first, and a thread held up between the
/// two gets a civil time that is late by as much.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    monotonic: MonotonicTime,
    civil: SystemTime,
}

impl Moment {
    /// The time to measure with.
    #[must_use]
    pub const fn monotonic(self) -> MonotonicTime {
        self.monotonic
    }

    /// The time to label a record with, in UTC. It may be earlier than in a reading before this
    /// one, and before 1970 on a machine whose clock was never set.
    #[must_use]
    pub const fn civil(self) -> SystemTime {
        self.civil
    }
}

/// An instant on a clock's monotonic time.
///
/// It means something only beside another instant of the same clock, in the same run of the node.
/// It has no text and no number, so that none is stored and read back after a restart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MonotonicTime(Duration);

impl MonotonicTime {
    /// How long after `earlier` this instant is, or `None` when it is before `earlier`.
    ///
    /// `None` is an ordinary answer: a sample that arrives while a frame runs is later than the
    /// frame's own reading. The caller says what it means there, for an age most often zero:
    /// `now.checked_duration_since(received).unwrap_or_default()`.
    #[must_use]
    pub const fn checked_duration_since(self, earlier: Self) -> Option<Duration> {
        self.0.checked_sub(earlier.0)
    }

    /// The instant `duration` after this one. Past the last instant the type can hold, over 500
    /// billion years on, it is that last instant: a deadline that never comes.
    #[must_use]
    pub const fn saturating_add(self, duration: Duration) -> Self {
        Self(self.0.saturating_add(duration))
    }
}

#[cfg(test)]
mod tests;
