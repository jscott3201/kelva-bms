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
//! use kelva_base::clock::{BootId, Clock, MonotonicTime};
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
//!     fn start(stale_after: Duration, clock: Clock, _: BootId) -> Self {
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
//!     at_once().set(falls_silent).expect(Fresh(21.5)),
//!     after(14 * SECOND).expect(Fresh(21.5)),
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
//! Row 5 of 7, counted from 1, is not as expected. The rows after it did not run.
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
//! 1. In a row that restarts the program, it goes down.
//! 2. Time passes ([`after`]), on both clocks, and nothing runs in it. [`at_once`] lets none pass.
//! 3. The civil clock is set ([`set_civil`](Unfinished::set_civil)), as a person or a time sync does.
//!    What is measured does not notice.
//! 4. A program that went down starts again.
//! 5. The inputs change ([`set`](Unfinished::set)): at the end of the time of the row, not at its
//!    beginning. A row says only what is new. An input stays as it was until a row sets it again, through
//!    a restart too, because a building does not restart with its node.
//! 6. The thing under test runs one step, and what it gives is compared with what the row expects. It is one
//!    step, however much time has passed: a rule that has to run each of its frames gets a row for each.
//!
//! A row has to say what it expects, or that it expects nothing. One that does not is [`Unfinished`], and
//! does not compile in a case:
//!
//! ```
//! use kelva_base::cases::{Row, at_once};
//!
//! let row: Row<(), u32> = at_once().expect(3);
//! ```
//!
//! ```compile_fail,E0308
//! use kelva_base::cases::{Row, at_once};
//!
//! let row: Row<(), u32> = at_once();
//! ```
//!
//! The compiler that builds the node does not look at the number of the error. What makes this count is the
//! example above it, which differs only in the expectation and compiles.
//!
//! # The two restarts
//!
//! What the program stored lives on, and what it had in memory is gone. What a time that it stored is worth
//! depends on what starts again:
//!
//! - [`restart`](Unfinished::restart): the program alone, as after a crash or an update. The machine ran on. Its
//!   monotonic clock counted the time in between, and its [`BootId`] is the same.
//! - [`power_returns`](Unfinished::power_returns): the machine, which had no power for the time of the row. The
//!   civil clock went on. The monotonic clock begins at its origin again, and the [`BootId`] is another one.
//!
//! So a program that stores a [`MonotonicTime`](crate::clock::MonotonicTime) keeps the `BootId` beside it, and
//! compares it with nothing in another run. A lease that forgets this lasts longer after a loss of power: by the
//! time that the machine had run before, and by the time without power. Whoever stores a time decides what
//! holds when the names differ: a lease can end, a delay can begin again, or a civil end that was stored too
//! can decide, where the civil clock can be trusted. The case then has a row for each restart, here for a light
//! that is on for two hours:
//!
//! ```text
//! at_once().set(press).expect(On),
//! after(HOUR).restart().expect(On),
//! after(MINUTE).power_returns().expect(Off),
//! ```
//!
//! A row that restarts keeps what the program had at the step before it, because the program goes down before the
//! time of the row passes. A delay that is to be cut 20 s after it began has a step at 20 s, and then the restart.
//!
//! The machine has run for a day when a case begins, so a time that was stored in its first run does not look
//! like one from the beginning of the next. A case about a forgotten `BootId` stores its time in that first run.
//!
//! # What can be under test
//!
//! Whatever implements [`UnderTest`], which is most often a small type of the test around the real thing.
//! An instance of a rule is stepped: it runs the frame that is due, and gives nothing when none is. A
//! table of values is only asked, so its step takes in what is new and reads the answer. Code that waits on
//! timers, or runs as a task of its own, is not reached by a step.
//!
//! This module is behind the cargo feature `simulated-clock`, as the clock is, and no release build has it.

mod utc;

use std::fmt::{self, Debug, Display};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::clock::{BootId, Clock, SimulatedClock};

/// What a case is run on.
pub trait UnderTest: Sized {
    /// What it has where a restart does not reach: its settings, and what it wrote to disk.
    type Stored;

    /// What reaches it from outside: the devices, and what people do.
    ///
    /// The default has to mean that nothing was heard yet, because it holds until a row sets something. A
    /// device that reads 0.0 by default would look like a healthy one.
    ///
    /// A state, such as a switch that is on, is a field that stays: an [`Option`] where nothing may have been
    /// heard of it yet. What happens once, such as an order, is an [`Option`] that [`step`](Self::step) takes
    /// out. One that no step has taken waits, through a restart too, and reaches the program that starts then.
    type Inputs: Default;

    /// What comes out of one step. A NaN in it equals nothing, not even the NaN that a row expects.
    type Output: PartialEq + Debug;

    /// Starts it, for the first time or again, on the clock of the case.
    ///
    /// `boot` names the run of the machine that this clock counts in: `machine-run-1`, after the first loss of
    /// power `machine-run-2`, and so on. A stored monotonic time of another run means nothing in this one.
    ///
    /// A [`Clock`] from before a loss of power stands still for good. Keep none in `stored`: on it nothing ages.
    fn start(stored: Self::Stored, clock: Clock, boot: BootId) -> Self;

    /// Ends it as a crash or a loss of power does, and gives back what is on its disk. Anything that it
    /// would lose then must not be in it.
    ///
    /// This comes before the time of the row passes: the program does not know how long it will be down.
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
    let mut machine = Machine::after_a_day(starts_at);
    let mut case_time = Duration::ZERO;
    let mut inputs = T::Inputs::default();
    let mut thing: T = machine.start(stored)?;
    for (row, number) in rows.into_iter().zip(1..) {
        let happens = row.happens;
        thing = match happens.restarts {
            None => {
                machine.pass_time(happens.passes, happens.civil);
                thing
            }
            Some(restarts) => {
                let stored = thing.stop();
                machine.pass_time(happens.passes, happens.civil);
                if restarts == Restarts::Machine {
                    machine.starts_again();
                }
                machine.start(stored)?
            }
        };
        case_time = case_time.saturating_add(happens.passes);
        for change in happens.changes {
            change(&mut inputs);
        }
        let actual = thing.step(&mut inputs);
        if actual != row.expects {
            let now = machine.clock.clock().now();
            let machine_time = now.monotonic().since_origin();
            let rest = if number < count {
                " The rows after it did not run."
            } else {
                ""
            };
            let mut lines = vec![format!(
                "Row {number} of {count}, counted from 1, is not as expected.{rest}"
            )];
            lines.extend(row.because.map(|words| format!("  because:    {words}")));
            lines.push(format!("  case time:  {case_time:?}"));
            if machine.run > 1 {
                lines.push(format!("  machine up: {machine_time:?}"));
            }
            lines.push(format!("  civil time: {}", utc::text(now.civil())));
            lines.push(format!("  expected:   {}", in_words(&row.expects)));
            lines.push(format!("  actual:     {}", in_words(&actual)));
            return Err(Failure(lines.join("\n")));
        }
    }
    Ok(())
}

/// The machine that the program under test runs on.
struct Machine {
    clock: SimulatedClock,
    /// Which run of the machine this is. The first is 1.
    run: u32,
}

impl Machine {
    /// A machine that has run for a day at the civil time `now`. On one that only starts, a time that is stored
    /// at once would be the origin of its clock, which is also the first time after a loss of power.
    fn after_a_day(now: SystemTime) -> Self {
        // The day passes at a civil time that has room for it, which `now` may not have.
        let clock = SimulatedClock::starting_at(UNIX_EPOCH);
        clock.advance(Duration::from_secs(24 * 3600));
        clock.set_civil(now);
        Self { clock, run: 1 }
    }

    fn start<T: UnderTest>(&self, stored: T::Stored) -> Result<T, Failure> {
        let boot = BootId::new(&format!("machine-run-{}", self.run));
        let boot = boot.map_err(|error| Failure(error.to_string()))?;
        Ok(T::start(stored, self.clock.clock(), boot))
    }

    fn pass_time(&self, passes: Duration, civil: Option<SystemTime>) {
        self.clock.advance(passes);
        if let Some(civil) = civil {
            self.clock.set_civil(civil);
        }
    }

    /// A clock whose monotonic time begins again, at the civil time that the old one has now.
    fn starts_again(&mut self) {
        self.clock = SimulatedClock::starting_at(self.clock.clock().now().civil());
        self.run += 1;
    }
}

fn in_words(output: &Option<impl Debug>) -> String {
    match output {
        Some(output) => format!("{output:?}"),
        None => "nothing".into(),
    }
}

/// Begins a row that comes this long after the one before it, or after the start of the case.
///
/// Nothing runs in between, and what the row does happens at the end of this time. Only a program that the row
/// restarts goes down at its beginning.
pub fn after<I>(passes: Duration) -> Unfinished<I> {
    Unfinished {
        passes,
        civil: None,
        restarts: None,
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
    restarts: Option<Restarts>,
    changes: Vec<Change<I>>,
}

type Change<I> = Box<dyn FnOnce(&mut I)>;

/// What starts again in a row.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Restarts {
    Program,
    /// And the program with it.
    Machine,
}

impl<I> Unfinished<I> {
    /// Sets civil time alone, forward or back, once the time of the row has passed.
    pub fn set_civil(mut self, to: SystemTime) -> Self {
        self.civil = Some(to);
        self
    }

    /// The program starts again, after it was down for the time of the row. The machine ran on, and so did its
    /// monotonic clock. A loss of power is [`power_returns`](Self::power_returns).
    pub fn restart(mut self) -> Self {
        // A row that says both is a loss of power.
        self.restarts = self.restarts.or(Some(Restarts::Program));
        self
    }

    /// The machine starts again, and the program with it, after it had no power for the time of the row. Its
    /// monotonic clock begins at its origin, and this run of it has another [`BootId`]. Civil time went on.
    /// On a board whose clock has no battery it did not: [`set_civil`](Self::set_civil) says what it shows.
    pub fn power_returns(mut self) -> Self {
        self.restarts = Some(Restarts::Machine);
        self
    }

    /// Changes the inputs, at the end of the time of the row: nothing ran while it passed. What happened at its
    /// beginning is a row before it, with [`at_once`]. A row can do this more than once, and the changes are
    /// made in their order.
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
