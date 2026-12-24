//! A read of each clock in `disallowed-methods` (`clippy.toml`), and in each shape that code can give it.
//!
//! Clippy checks this module, and nothing runs it. An `#[expect]` whose lint finds nothing is an error in the gate. So a
//! read that the lint would no longer see, or a path that is gone from the list, fails here, and a path that a new
//! version of a crate no longer has does not compile. The reads in the node are refused by the same lint, and each
//! `#[expect]` here is also what a place on the allow list looks like.

#![expect(dead_code, reason = "Clippy reads these, and nothing calls them")]

use std::time::{Duration, Instant, SystemTime};

use bacnet_transport::runtime_clock;
use kelva_base::clock::Clock;
use kelva_base::clock::trust::{ClockDecider, ClockState};
use rustix::time::{ClockId, DynamicClockId, clock_gettime, clock_gettime_dynamic};
use tokio::time as timers;

/// One for each path, with nothing else in it.
mod each_path {
    use super::*;

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn of_a_production_clock_of_its_own() -> SystemTime {
        Clock::system().now().civil()
    }

    /// No read, but an answer of its own about one.
    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn of_a_trust_of_its_own(state: ClockState) -> bool {
        ClockDecider::new(state).trust().now().is_trusted()
    }

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn of_std() -> Instant {
        Instant::now()
    }

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn of_std_elapsed(since: Instant) -> Duration {
        since.elapsed()
    }

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn of_std_civil() -> SystemTime {
        SystemTime::now()
    }

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn of_std_civil_elapsed(since: SystemTime) -> Option<Duration> {
        since.elapsed().ok()
    }

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn of_tokio() -> timers::Instant {
        timers::Instant::now()
    }

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn of_tokio_elapsed(since: timers::Instant) -> Duration {
        since.elapsed()
    }

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn of_the_bacnet_stack() -> Instant {
        runtime_clock::now()
    }

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn of_the_bacnet_stack_as_a_clock() {
        let _clock = runtime_clock::tokio_clock();
    }

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn of_jiff() -> jiff::Timestamp {
        jiff::Timestamp::now()
    }

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn of_jiff_in_a_time_zone() -> jiff::ZonedDateTime {
        jiff::ZonedDateTime::now()
    }

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn of_the_kernel() -> i64 {
        clock_gettime(ClockId::Monotonic).tv_sec
    }

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn of_the_kernel_by_any_id() -> bool {
        clock_gettime_dynamic(DynamicClockId::Known(ClockId::Monotonic)).is_ok()
    }
}

/// What a search for the words would miss.
mod each_shape {
    use std::time::SystemTime as Label;

    use tokio::time::Instant as Mark;

    use super::*;

    type Wall = SystemTime;

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn under_another_name() -> (Label, Mark) {
        (Label::now(), Mark::now())
    }

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn through_a_type_of_its_own() -> Wall {
        Wall::now()
    }

    fn in_a_closure() -> impl Fn() -> Instant {
        #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
        || Instant::now()
    }

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn as_a_function_that_somebody_else_calls(at: Option<Instant>) -> Instant {
        at.unwrap_or_else(Instant::now)
    }

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    async fn in_a_task() -> Duration {
        let began = Mark::now();
        timers::sleep(Duration::from_secs(1)).await;
        Mark::now() - began
    }

    macro_rules! now {
        () => {
            Instant::now()
        };
    }

    #[expect(clippy::disallowed_methods, reason = "the lint sees it")]
    fn in_a_macro_of_its_own() -> Instant {
        now!()
    }
}

/// What the node may do anywhere. The lint is on here, and finds nothing.
#[deny(clippy::disallowed_methods)]
mod no_read {
    use super::*;

    fn through_the_port(clock: &Clock) -> SystemTime {
        clock.now().civil()
    }

    fn arithmetic(from: Instant, to: Instant, longest: Duration) -> bool {
        to.saturating_duration_since(from) > longest
    }

    async fn a_wait(until: timers::Instant) {
        timers::sleep_until(until).await;
        timers::sleep(Duration::from_secs(1)).await;
    }
}
