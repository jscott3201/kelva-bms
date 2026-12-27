//! The clock a test or the bench steps.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use super::{Clock, Moment, MonotonicTime, Source};

/// A clock that stands still until it is stepped, for tests and the bench.
///
/// The test keeps this and gives the service under test a [`Clock`] from [`clock`](Self::clock),
/// which can read the time and not move it. Clones share one time.
///
/// ```
/// use std::time::{Duration, UNIX_EPOCH};
///
/// use kelva_base::clock::SimulatedClock;
///
/// let simulated = SimulatedClock::starting_at(UNIX_EPOCH);
/// let clock = simulated.clock();
/// let before = clock.now();
///
/// simulated.advance(Duration::from_secs(5));
/// let after = clock.now();
/// assert_eq!(
///     after.monotonic().checked_duration_since(before.monotonic()),
///     Some(Duration::from_secs(5))
/// );
/// assert_eq!(after.civil(), UNIX_EPOCH + Duration::from_secs(5));
/// ```
#[derive(Clone, Debug)]
pub struct SimulatedClock(Arc<Mutex<Stands>>);

struct Stands {
    at: Moment,
    /// What [happens](SimulatedClock::after_reading) after so many readings more.
    then: Option<(usize, Box<dyn FnOnce() + Send>)>,
}

impl fmt::Debug for Stands {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.at.fmt(f)
    }
}

impl SimulatedClock {
    /// A clock that stands at `civil`.
    #[must_use]
    pub fn starting_at(civil: SystemTime) -> Self {
        let at = Moment {
            monotonic: MonotonicTime(Duration::ZERO),
            civil,
        };
        Self(Arc::new(Mutex::new(Stands { at, then: None })))
    }

    /// The clock to give to a service.
    #[must_use]
    pub fn clock(&self) -> Clock {
        Clock(Source::Simulated(self.clone()))
    }

    /// Moves both times forward by `step`, as one change: no reader sees one moved and not the
    /// other.
    ///
    /// # Panics
    ///
    /// When `step` takes civil time past what a [`SystemTime`] holds. Neither time has moved then.
    #[expect(
        clippy::expect_used,
        reason = "the documented panic: a step past the end of civil time is a defect of the test or \
                  bench that asks for it, and no time it could stand at instead would be true"
    )]
    pub fn advance(&self, step: Duration) {
        let moment = &mut self.lock().at;
        let civil = moment
            .civil
            .checked_add(step)
            .expect("the step ends within the range of civil time");
        *moment = Moment {
            monotonic: moment.monotonic.saturating_add(step),
            civil,
        };
    }

    /// Sets civil time alone, forward or back, as a person or a time sync does. Monotonic time
    /// stays where it is; nothing moves it back.
    pub fn set_civil(&self, civil: SystemTime) {
        self.lock().at.civil = civil;
    }

    /// Has `then` happen once, right after the reading with this number from now on: 1 is the next one. Whoever reads has
    /// the time from before it, and goes on only after it. So a test can put an event between two lines of a function.
    pub fn after_reading(&self, number: usize, then: impl FnOnce() + Send + 'static) {
        self.lock().then = Some((number, Box::new(then)));
    }

    pub(super) fn now(&self) -> Moment {
        let mut stands = self.lock();
        let at = stands.at;
        let is_due = |(left, _): &mut (usize, _)| {
            *left = left.saturating_sub(1);
            *left == 0
        };
        let then = stands.then.take_if(is_due);
        drop(stands);
        if let Some((_, then)) = then {
            then();
        }
        at
    }

    fn lock(&self) -> MutexGuard<'_, Stands> {
        // A step that panics has changed nothing, so the moment is whole.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
