//! The one clock that the bench steps.
//!
//! The node reads time from its clock port and waits with Tokio's timers. In a compressed run the first is a
//! [`SimulatedClock`] and the second is Tokio's paused clock, and neither follows the other. [`LockstepClock`] moves
//! both by the same step, so what the node reads and what wakes it agree.
//!
//! It is for the scenario runner of the bench (`docs/design/simulation-bench.md`, "Time"). Nothing in `crates/` may
//! build with this crate: `scripts/check-bench-containment.py` checks that, and the gate looks once more at the build
//! that is shipped.

use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, SystemTime};

use kelva_base::clock::{Clock, MonotonicTime, SimulatedClock};
use tokio::task::spawn_blocking;
use tokio::time::{Instant, advance};

/// The node's clock and Tokio's paused clock as one, which stands still until it is stepped.
///
/// Tokio moves a paused clock by itself whenever every task waits, to the next timer. It does not while this exists.
/// So a task that waits for time goes on only when somebody else steps, and a runtime where nobody does waits for good.
///
/// Drop it before its runtime. A runtime waits for its blocking tasks when it is dropped, and the one that keeps
/// Tokio's clock still ends only with this: the other way round, the drop never ends. A value in the future that
/// the runtime blocks on goes first, as in a `#[tokio::test]`.
///
/// ```
/// # tokio::runtime::Builder::new_current_thread().enable_time().start_paused(true).build().unwrap().block_on(async {
/// use std::time::{Duration, UNIX_EPOCH};
///
/// use kelva_bench_clock::LockstepClock;
/// use tokio::time::Instant;
///
/// let lockstep = LockstepClock::starting_at(UNIX_EPOCH);
/// let (clock, before) = (lockstep.clock(), Instant::now());
///
/// lockstep.step(Duration::from_secs(5)).await;
/// assert_eq!(clock.now().civil(), UNIX_EPOCH + Duration::from_secs(5));
/// assert_eq!(before.elapsed(), Duration::from_secs(5));
/// # });
/// ```
#[derive(Debug)]
pub struct LockstepClock {
    simulated: SimulatedClock,
    /// What each of the two told at the start.
    start: (MonotonicTime, Instant),
    /// Tokio leaves its paused clock alone while a blocking task runs. One waits for the end of this.
    _held: Sender<()>,
}

impl LockstepClock {
    /// The two clocks, from now on together. Civil time starts at `civil`.
    ///
    /// Make it before anything waits, in a runtime on one thread whose clock is paused from its start
    /// (`start_paused`). A clock that is paused later stands between two of the milliseconds that Tokio's timers
    /// count, and they fire up to one late.
    ///
    /// # Panics
    ///
    /// Outside a Tokio runtime.
    #[must_use]
    #[expect(
        clippy::disallowed_methods,
        reason = "it reads the clock that it steps"
    )]
    pub fn starting_at(civil: SystemTime) -> Self {
        let (held, end) = channel::<()>();
        // It gets nothing, and ends with an error when the sender goes.
        spawn_blocking(move || end.recv().is_err());
        let simulated = SimulatedClock::starting_at(civil);
        let start = (simulated.clock().now().monotonic(), Instant::now());
        Self {
            simulated,
            start,
            _held: held,
        }
    }

    /// The clock to give to the node. It can be read and not moved.
    #[must_use]
    pub fn clock(&self) -> Clock {
        self.simulated.clock()
    }

    /// Moves both clocks forward by `by`, in whole milliseconds. No task runs between the two, so none sees one moved
    /// and not the other.
    ///
    /// It is one jump: every timer that is due by then fires at its end, and reads the time of the end. Whoever wants
    /// them one after the other takes shorter steps. The tasks that it wakes run when the caller waits.
    ///
    /// Tokio's timers count whole milliseconds, and a wait for a part of one ends with the next. After a step to a
    /// time between two of them, a timer that is due would not have fired.
    ///
    /// # Panics
    ///
    /// - When `by` is not in whole milliseconds. No clock has moved then.
    /// - When Tokio's clock is not where the steps have put it. It was not paused, or something else moved it, and
    ///   what the run has shown since then is worth nothing.
    /// - When the step takes civil time past what a [`SystemTime`] holds.
    #[expect(
        clippy::disallowed_methods,
        reason = "it reads the clock that it steps"
    )]
    pub async fn step(&self, by: Duration) {
        assert_eq!(
            by.subsec_nanos() % 1_000_000,
            0,
            "a step is of whole milliseconds, as Tokio's timers are"
        );
        let (monotonic, tokio) = self.start;
        let told = self.clock().now().monotonic();
        assert_eq!(
            Some(tokio.elapsed()),
            told.checked_duration_since(monotonic),
            "Tokio's clock and the node's have parted: only a step may move them"
        );
        self.simulated.advance(by);
        // It moves the clock when it is first polled, which is before anything else can run.
        advance(by).await;
    }

    /// Sets civil time alone, forward or back, as a person or a time sync does. Tokio's clock has none.
    pub fn set_civil(&self, civil: SystemTime) {
        self.simulated.set_civil(civil);
    }
}
