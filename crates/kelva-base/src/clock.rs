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
//! and break every run on simulated time. The gate refuses them in the crates of the node, and what
//! else it knows to read a clock (`disallowed-methods` in `clippy.toml`). It does not see what a
//! dependency reads for itself, nor code for another target than the one it runs on. A pull request is
//! linted on x86-64 Linux alone, and the daily ARM64 run looks at what an ARM64 node ships.
//! `docs/testing.md`, "Clock reads", says what else is left to a reviewer.
//!
//! A place that has to stay says why, with `#[expect(clippy::disallowed_methods, reason = "...")]`
//! at the function or the statement. It is one that measures a wait, a limit of I/O or an order
//! within this process, on the clock that its timers run by. What a person or a record sees, and
//! what decides about a value, an age or a claim, comes from here.
//!
//! # Waiting
//!
//! The port tells time and does not wait. A service answers what is due at a moment; its caller
//! waits, then asks again. A timer that fired does not show that a deadline passed, because
//! timers need not count the time the operating system was suspended, and on Linux this clock does.
//!
//! # The simulated clock
//!
//! `SimulatedClock` is behind the cargo feature `simulated-clock`, and a build without the feature
//! does not contain it. A crate of the node enables the feature in its `[dev-dependencies]` only, and
//! the gate refuses it anywhere else, and once more in the build of each binary that a site runs. So
//! nothing is ever packaged from a build of the tests, which has it.
//!
//! # Whether the time of day is right
//!
//! The port does not know. [`trust`] is where the node says it, for every service alike.
//!
//! The design is the simulation bench note, `docs/design/simulation-bench.md` (AIO-212).

mod boot;
#[cfg(any(test, feature = "simulated-clock"))]
mod simulated;
mod system;
pub mod trust;
mod utc;

use std::time::{Duration, SystemTime};

pub use boot::{BootId, NotABootId};
#[cfg(any(test, feature = "simulated-clock"))]
pub use simulated::SimulatedClock;
pub use utc::utc_text;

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
    /// The operating system's clock. A binary makes it once, where it starts, and hands it on: a service
    /// is given its clock. The gate refuses this call too.
    ///
    /// On Linux the monotonic time keeps counting through a suspend that the operating system itself
    /// goes through, so the node sees the gap when it resumes. On other systems, where the node is
    /// developed and not installed, that is not promised.
    ///
    /// A pause of a virtual machine by its hypervisor is not seen on any system. The guest's clock
    /// stands still with the guest, and a value read before the pause looks as fresh after it.
    #[must_use]
    pub const fn system() -> Self {
        Self(Source::System)
    }

    /// What time it is, on both clocks. It does not block.
    ///
    /// # Panics
    ///
    /// When the operating system cannot tell the time, such as a Linux kernel that refuses to read
    /// the time since boot or gives a negative one. No kernel does so in normal operation, and a
    /// node without a clock must not run on: every old value would look fresh.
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
/// Only a clock makes one, or [`before`](Self::before) from one that a clock made, so the two always
/// belong together. The operating system has no call that reads both; they are read back to back, monotonic time first, and a thread held up between the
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

    /// The moment that lies `duration` before this one on both clocks, for when something began that is known
    /// by its end and by how long it took.
    ///
    /// No clock was read then. If the civil time was set in between, a reading would have had another one. When
    /// `duration` goes back past the origin of the monotonic time, that is the origin, and a civil time that its
    /// type cannot hold stays the one of this moment.
    #[must_use]
    pub fn before(self, duration: Duration) -> Self {
        Self {
            monotonic: MonotonicTime(self.monotonic.0.saturating_sub(duration)),
            civil: self.civil.checked_sub(duration).unwrap_or(self.civil),
        }
    }
}

/// An instant on a clock's monotonic time.
///
/// It means something only beside another instant of the same clock, in the same run of the node.
/// It has no text, so that none is stored and read back after a restart by mistake. Whoever does store
/// one uses [`since_origin`](Self::since_origin), and keeps beside it the [`BootId`] of the run of the clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MonotonicTime(Duration);

impl MonotonicTime {
    /// How long after `earlier` this instant is, or `None` when it is before `earlier`.
    ///
    /// For the age of a sample, copy the sample first and read the clock after it. The receive time
    /// is then at or before `now`, and the age is `now.checked_duration_since(received)`.
    ///
    /// `None` for an age means that the age is unknown: the two instants are swapped, the clock was
    /// read before the sample was copied, or the instants come from two clocks. The value is then
    /// not usable. Never put zero in place of `None`: a value of any age would read as fresh.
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

    /// How long after the clock's origin this instant is, for a record that outlives the process.
    ///
    /// On Linux the origin is the start of the operating system, so the number means the same to every
    /// process until the next one. Elsewhere it is the first reading in this process. **Store the
    /// [`BootId`] of that run of the clock beside it**, and compare the names before anything else.
    #[must_use]
    pub const fn since_origin(self) -> Duration {
        self.0
    }

    /// The instant that was stored as [`since_origin`](Self::since_origin) in this same run of the
    /// clock. One of another run gives an instant that has nothing to do with it.
    #[must_use]
    pub const fn from_origin(since: Duration) -> Self {
        Self(since)
    }
}

#[cfg(test)]
mod tests;
