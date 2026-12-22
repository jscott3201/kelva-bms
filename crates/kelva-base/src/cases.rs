//! A test of what turns on time, written as rows.
//!
//! A case is a list of rows. In a row time passes, something happens to the thing under test, it runs one
//! step, and the row says what comes out. Time is a [`SimulatedClock`], so a case over a week is done at
//! once, and nothing here reads the clock of the operating system.
//!
//! A sensor is stale when it has not answered for 15 s:
//!
//! ```
//! use std::time::{Duration, UNIX_EPOCH};
//!
//! use kelva_base::cases::{Failure, UnderTest, after, at_once, run};
//! use kelva_base::clock::{Clock, MonotonicTime};
//!
//! const SECOND: Duration = Duration::from_secs(1);
//!
//! /// Keeps the last answer of a sensor, and says whether it is still good.
//! struct Sensor {
//!     clock: Clock,
//!     stale_after: Duration,
//!     last: Option<(f64, MonotonicTime)>,
//! }
//!
//! #[derive(Debug, PartialEq)]
//! enum Reading {
//!     Fresh(f64),
//!     Stale(f64),
//! }
//! use Reading::{Fresh, Stale};
//!
//! impl UnderTest for Sensor {
//!     type Stored = Duration;
//!     /// What the sensor answers whenever it is polled. `None` is no answer.
//!     type Inputs = Option<f64>;
//!     type Output = Reading;
//!
//!     fn start(stale_after: Duration, clock: Clock) -> Self {
//!         Self { clock, stale_after, last: None }
//!     }
//!
//!     fn stop(self) -> Duration {
//!         self.stale_after
//!     }
//!
//!     fn step(&mut self, answer: &mut Option<f64>) -> Option<Reading> {
//!         let now = self.clock.now().monotonic();
//!         if let Some(value) = *answer {
//!             self.last = Some((value, now));
//!         }
//!         let (value, arrived) = self.last?;
//!         let age = now.checked_duration_since(arrived);
//!         let is_fresh = age.is_some_and(|age| age < self.stale_after);
//!         Some(if is_fresh { Fresh(value) } else { Stale(value) })
//!     }
//! }
//!
//! fn answers(value: f64) -> impl FnOnce(&mut Option<f64>) {
//!     move |answer| *answer = Some(value)
//! }
//!
//! fn falls_silent(answer: &mut Option<f64>) {
//!     *answer = None;
//! }
//!
//! let rows = [
//!     at_once().expect_nothing(),
//!     after(5 * SECOND).set(answers(21.5)).expect(Fresh(21.5)),
//!     after(14 * SECOND).set(falls_silent).expect(Fresh(21.5)),
//!     after(SECOND).expect(Stale(21.5)).because("silent for 15 s"),
//!     after(3600 * SECOND).expect(Stale(21.5)),
//!     after(5 * SECOND).set(answers(20.0)).expect(Fresh(20.0)),
//! ];
//! // From 08:00 on 15 January 2027, with a limit of 15 s.
//! let morning = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
//! run::<Sensor>(morning, 15 * SECOND, rows)?;
//! # Ok::<(), Failure>(())
//! ```
//!
//! A test gives back what [`run`] gives, as `fn a_silent_sensor_goes_stale() -> Result<(), Failure>`. One
//! with more than one case unwraps each of them, so that the line of the panic says which one failed.
//!
//! The first row that is not as expected ends the case. With a limit of 20 s, the case above says:
//!
//! ```text
//! Row 4 of 6, counted from 1, is not as expected. The rows after it did not run.
//!   because:    silent for 15 s
//!   case time:  20s
//!   civil time: 2027-01-15T08:00:20Z
//!   expected:   Stale(21.5)
//!   actual:     Fresh(21.5)
//! ```
//!
//! # What happens in a row
//!
//! In this order, however the row is written:
//!
//! 1. Time passes ([`after`]), on both clocks. [`at_once`] lets none pass.
//! 2. The civil clock is set ([`set_civil`](Unfinished::set_civil)), as a person or a time sync does.
//!    What is measured does not notice.
//! 3. The program restarts ([`restart`](Unfinished::restart)). What it stored lives on, and what it had in
//!    memory is gone.
//! 4. The inputs change ([`set`](Unfinished::set)). A row says only what is new: an input stays as it was
//!    until a row sets it again, through a restart too, because a building does not restart with its node.
//! 5. The thing under test runs one step, and what it gives is compared with what the row expects. It is one
//!    step, however much time has passed: a rule that has to run each of its frames gets a row for each.
//!
//! A row has to say what it expects, or that it expects nothing. One that does not is [`Unfinished`], and
//! a case does not take it: the test does not compile.
//!
//! # What can be under test
//!
//! Whatever implements [`UnderTest`], which is most often a small type of the test around the real thing.
//! An instance of a rule is stepped: it runs the frame that is due, and gives nothing when none is. A
//! table of values is only asked, so its step takes in what is new and reads the answer.
//!
//! This module is behind the cargo feature `simulated-clock`, as the clock is, and no release build has it.

mod utc;

use std::fmt::{self, Debug, Display};
use std::time::{Duration, SystemTime};

use crate::clock::{Clock, SimulatedClock};

/// What a case is run on.
pub trait UnderTest: Sized {
    /// What it has where a restart does not reach: its settings, and what it wrote to disk.
    type Stored;

    /// What reaches it from outside: the devices, and what people do. At its default until a row sets it.
    ///
    /// A state, such as a switch that is on, is a plain field. What happens once, such as an order, is an
    /// [`Option`], and [`step`](Self::step) takes it out.
    type Inputs: Default;

    /// What comes out of one step. A NaN in it equals nothing, not even the NaN that a row expects.
    type Output: PartialEq + Debug;

    /// Starts it, for the first time or again, on the clock of the case.
    fn start(stored: Self::Stored, clock: Clock) -> Self;

    /// Ends it as a loss of power does, and gives back what is on its disk. Anything that it would lose
    /// then must not be in it.
    fn stop(self) -> Self::Stored;

    /// Runs it once at the present time of its clock, or asks it once. `None` when nothing comes out.
    ///
    /// What can go wrong belongs in the output. A panic ends the test too, but does not say in which row.
    fn step(&mut self, inputs: &mut Self::Inputs) -> Option<Self::Output>;
}

/// Runs a case: starts `T` with `stored` at the civil time `starts_at`, and goes through `rows` in their
/// order.
///
/// # Errors
///
/// When a row is not as expected: it is the last that ran. And when there is no row, because such a case
/// tests nothing.
///
/// # Panics
///
/// When a row takes civil time past what a [`SystemTime`] holds.
pub fn run<T: UnderTest>(
    starts_at: SystemTime,
    stored: T::Stored,
    rows: impl IntoIterator<Item = Row<T::Inputs, T::Output>>,
) -> Result<(), Failure> {
    let rows: Vec<_> = rows.into_iter().collect();
    let count = rows.len();
    if count == 0 {
        return Err(Failure("The case has no row, so it tests nothing.".into()));
    }
    let simulated = SimulatedClock::starting_at(starts_at);
    let clock = simulated.clock();
    let mut inputs = T::Inputs::default();
    let mut thing = T::start(stored, clock.clone());
    for (row, number) in rows.into_iter().zip(1..) {
        let happens = row.happens;
        simulated.advance(happens.passes);
        if let Some(civil) = happens.civil {
            simulated.set_civil(civil);
        }
        if happens.restarts {
            thing = T::start(thing.stop(), clock.clone());
        }
        for change in happens.changes {
            change(&mut inputs);
        }
        let actual = thing.step(&mut inputs);
        if actual != row.expects {
            let now = clock.now();
            let rest = if number < count {
                " The rows after it did not run."
            } else {
                ""
            };
            let mut lines = vec![format!(
                "Row {number} of {count}, counted from 1, is not as expected.{rest}"
            )];
            lines.extend(row.because.map(|words| format!("  because:    {words}")));
            lines.push(format!(
                "  case time:  {:?}",
                now.monotonic().since_origin()
            ));
            lines.push(format!("  civil time: {}", utc::text(now.civil())));
            lines.push(format!("  expected:   {}", in_words(&row.expects)));
            lines.push(format!("  actual:     {}", in_words(&actual)));
            return Err(Failure(lines.join("\n")));
        }
    }
    Ok(())
}

fn in_words(output: &Option<impl Debug>) -> String {
    match output {
        Some(output) => format!("{output:?}"),
        None => "nothing".into(),
    }
}

/// Begins a row that comes this long after the one before it, or after the start of the case.
///
/// Nothing runs in between. So a row with a [`restart`](Unfinished::restart) after an hour is also an hour
/// without power.
pub fn after<I>(passes: Duration) -> Unfinished<I> {
    Unfinished {
        passes,
        civil: None,
        restarts: false,
        changes: Vec::new(),
    }
}

/// Begins a row at the time of the one before it, or at the start of the case.
pub fn at_once<I>() -> Unfinished<I> {
    after(Duration::ZERO)
}

/// A row that does not say yet what it expects. Only a [`Row`] can be in a case.
#[must_use = "a row does nothing until it says what it expects and is in a case"]
pub struct Unfinished<I> {
    passes: Duration,
    civil: Option<SystemTime>,
    restarts: bool,
    changes: Vec<Change<I>>,
}

type Change<I> = Box<dyn FnOnce(&mut I)>;

impl<I> Unfinished<I> {
    /// Sets civil time alone, forward or back, once the time of the row has passed.
    pub fn set_civil(mut self, to: SystemTime) -> Self {
        self.civil = Some(to);
        self
    }

    /// Restarts the program under test. The machine runs on, and so does its monotonic clock.
    pub fn restart(mut self) -> Self {
        self.restarts = true;
        self
    }

    /// Changes the inputs. A row can do this more than once, and the changes are made in their order.
    ///
    /// A small function with a name says what happens in the building: `set(answers(21.5))`.
    pub fn set(mut self, change: impl FnOnce(&mut I) + 'static) -> Self {
        self.changes.push(Box::new(change));
        self
    }

    /// The step gives this.
    pub fn expect<O>(self, output: O) -> Row<I, O> {
        self.finish(Some(output))
    }

    /// The step gives nothing. It fails when something does come out.
    pub fn expect_nothing<O>(self) -> Row<I, O> {
        self.finish(None)
    }

    fn finish<O>(self, expects: Option<O>) -> Row<I, O> {
        Row {
            happens: self,
            expects,
            because: None,
        }
    }
}

/// One row of a case: what happens, and what is expected then. [`after`] and [`at_once`] begin one.
#[must_use = "a row does nothing until it is in a case"]
pub struct Row<I, O> {
    happens: Unfinished<I>,
    expects: Option<O>,
    because: Option<String>,
}

impl<I, O> Row<I, O> {
    /// Why this is expected. A failure of the row repeats it.
    pub fn because(mut self, words: impl Into<String>) -> Self {
        self.because = Some(words.into());
        self
    }
}

/// Why a case failed, as a text to read. It looks the same as `{}` and as `{:?}`, which is what a test prints
/// that gives it back or unwraps it.
pub struct Failure(String);

impl Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Debug for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Display::fmt(self, f)
    }
}

impl std::error::Error for Failure {}

#[cfg(test)]
mod tests;
