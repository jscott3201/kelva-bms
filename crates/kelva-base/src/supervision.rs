//! How a part of the node is supervised: what it declares, how it shows that it is alive, and the states that it goes
//! through.
//!
//! The one supervisor is in `kelva-node`. Whoever wires a part gives it a [`ChildSpec`]. The part takes a [`Heartbeat`]
//! when it is made and [marks](Heartbeat::mark) its progress there, and the supervisor holds the [`Pulse`] of it, which
//! can only look.
//!
//! # When a part marks
//!
//! Each time that it has finished a piece of work, and each time that its idle wait comes round, which is every
//! [`ROUND`] at the latest. One try at the store is one piece of work, although it can take as long as the busy timeout
//! of the store. So a part is never silent for long because it has nothing to do, whatever its periods are.
//!
//! A wait that can be longer than [`ROUND`] marks meanwhile. `Heartbeat::while_idle` is for one that may go on for
//! ever: for news, or for the next poll. `Heartbeat::while_asking` is for the answer of a device. It marks for as long
//! as the call may take by its own limit and no longer, because a call that outlives its limit is a defect of the node
//! and has to show. `Heartbeat::while_calling` is for an order of several such calls. Whoever makes them says when each
//! one begins, and it marks by that. Work is never done in any of them. A computation, a lock or a call that blocks and
//! is marked from beside hides the very thing that a heartbeat is to show.
//!
//! # What a heartbeat does not show
//!
//! It shows that the loop which marks goes round, and nothing else:
//!
//! - Not whether what the part does is right.
//! - Nothing of a task beside that loop. The API marks where it accepts connections, so a reader of the points that
//!   hangs beside that is not seen.
//! - Nothing of another part that this one waits for, until the call that is under way there is over its limit. When an
//!   order hangs in the driver, command authority falls silent, and the task of the network that waits for its turn
//!   behind that order does so within the same [`ROUND`].
//!
//! # A part that has ended or was given up
//!
//! It may still act: a request that hung comes free hours later. So each start of a part that commands has a [`Fence`],
//! which the node closes when that start is over, and whoever carries out what the part asks for looks at its [`Pass`].
//!
//! # Parts that a test makes fail
//!
//! The module `faults` is there with the feature `fault-injection`, which a crate of the node enables in its
//! `[dev-dependencies]` only. With it a test makes a part panic, stall or block where it marks. It finds the part by its
//! [name](Heartbeat::of), also when that is started again. The gate refuses the feature anywhere else, and in the build of
//! each binary that a site runs.
//!
//! The module `dying` is there with it too. It lets a thread die of something that panics again when it is dropped.
//!
//! # The figures of a service
//!
//! How often it may be started again, its waits and its stall limit are [settings](crate::settings). Until somebody can set
//! another value (AIO-553), every service has the default, which its [specification](ChildSpec::service) takes from the
//! declaration. The stall limit of a core part, and how long a part may take to stop, are constants. A core part has the
//! restart limit and the waits of a service as well, but it is never started again, so they have no effect there.
//!
//! The design is the supervision note, `docs/design/supervision-recovery.md` (AIO-537), "The supervisor" and "Fencing a
//! given-up commander".

#[cfg(feature = "tokio")]
mod calls;
#[cfg(any(test, feature = "fault-injection"))]
pub mod dying;
#[cfg(feature = "fault-injection")]
pub mod faults;
mod fence;
mod place;
mod thread;

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::settings::{
    SERVICE_BACK_OFF_CEILING, SERVICE_BACK_OFF_FIRST, SERVICE_RESTART_COUNT,
    SERVICE_RESTART_WINDOW, SERVICE_STALL_LIMIT,
};

#[cfg(feature = "tokio")]
pub use calls::{Call, Calls};
pub use fence::{Fence, Pass};
pub use place::Place;
pub use thread::{Died, Thread, let_go};

/// The longest that an idle part goes without a mark.
pub const ROUND: Duration = Duration::from_secs(2);

/// The span in which the restarts of a part count. One without a [limit](ChildSpec::restart_limit) has it too, for its
/// [back-off](BackOff).
pub const WINDOW: Duration = SERVICE_RESTART_WINDOW.default();

/// What becomes of the node when a part fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Without it the node cannot tell the truth about the equipment, or cannot let go of it. It is never started again
    /// in place.
    Core,
    /// The rest of the node goes on without it.
    Service,
    /// One piece of work with a deadline. It is never started again.
    Job,
}

/// When a part is started again in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestartRule {
    /// Whenever it has ended.
    Always,
    /// When it has ended without being asked.
    AfterAnUnaskedEnd,
    /// Not at all.
    Never,
}

/// What a part has to go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunsOn {
    /// Threads of its own. When one of them is silent, it hangs.
    Threads,
    /// The workers of a runtime, which it shares with other parts. The core parts have one and all others have another, so
    /// the [class](Class) of a part says which one it is. A part can be silent because its runtime is, and one that hangs has
    /// no thread of its own that hangs with it, but keeps a worker.
    ItsRuntime,
}

/// How often a part may be started again before it is parked: this many times in any span as long as the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestartLimit {
    /// How many times.
    pub restarts: u32,
    /// The length of the span.
    pub window: Duration,
}

impl RestartLimit {
    /// What a service has that says nothing else. One [without a limit](ChildSpec::restart_limit) is told by it as well: a
    /// person learns when it has failed more often than this.
    pub const OF_A_SERVICE: Self = Self {
        restarts: SERVICE_RESTART_COUNT.default(),
        window: WINDOW,
    };
}

/// The wait before a part is started again. It doubles each time, and begins with the first one again when a whole
/// [window](RestartLimit::window) has passed without a restart. For a part without a limit that is [`WINDOW`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackOff {
    /// The first wait.
    pub first: Duration,
    /// The longest one.
    pub longest: Duration,
}

impl BackOff {
    /// What a service has that says nothing else.
    pub const OF_A_SERVICE: Self = Self {
        first: SERVICE_BACK_OFF_FIRST.default(),
        longest: SERVICE_BACK_OFF_CEILING.default(),
    };
}

/// What a part declares of how it is supervised. It does so once, where the node is wired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChildSpec {
    /// What becomes of the node when it fails.
    pub class: Class,
    /// What it has to go on. A service on a runtime is not judged while that does nothing for anybody. A core part is
    /// judged all the time, whatever it runs on.
    pub runs_on: RunsOn,
    /// When it is started again.
    pub restart_rule: RestartRule,
    /// How often it may be. `None` for a part that is never parked.
    pub restart_limit: Option<RestartLimit>,
    /// The wait before it is.
    pub back_off: BackOff,
    /// At how many threads that hang at one time no further one is started. A thread that was given up hangs for as long as
    /// it has not ended, and no longer. A part with a [limit](Self::restart_limit) is parked then. One without waits, and
    /// goes on when one of them ends.
    ///
    /// Of a part on [its runtime](RunsOn::ItsRuntime) only the threads count that were to start it. A task that hangs keeps a
    /// worker, and it does so whether the part is started again or not. So it holds up no start.
    pub hanging_limit: usize,
    /// How long its heartbeat may be silent while it runs before it counts as stalled. It says nothing of a part
    /// without a heartbeat, or of one that is starting or stopping.
    pub stall_limit: Duration,
    /// How long it may take to stop before it is given up.
    pub stop_limit: Duration,
    /// The name of the parts that are started again together, because they read what the others write.
    pub group: Option<&'static str>,
}

impl ChildSpec {
    /// A core part with threads of its own, which has this long to stop.
    ///
    /// Its stall limit is 10 s: more than a try at the store and an idle wait after it take together.
    #[must_use]
    pub const fn core(stop_limit: Duration) -> Self {
        Self {
            class: Class::Core,
            runs_on: RunsOn::Threads,
            restart_rule: RestartRule::Never,
            restart_limit: Some(RestartLimit::OF_A_SERVICE),
            back_off: BackOff::OF_A_SERVICE,
            hanging_limit: 2,
            stall_limit: Duration::from_secs(10),
            stop_limit,
            group: None,
        }
    }

    /// A service with threads of its own, which has this long to stop. It may be silent for longer than a core part.
    #[must_use]
    pub const fn service(stop_limit: Duration) -> Self {
        Self {
            class: Class::Service,
            restart_rule: RestartRule::Always,
            stall_limit: SERVICE_STALL_LIMIT.default(),
            ..Self::core(stop_limit)
        }
    }

    /// The same for a part that is a task of [its runtime](RunsOn::ItsRuntime).
    #[must_use]
    pub const fn on_its_runtime(self) -> Self {
        Self {
            runs_on: RunsOn::ItsRuntime,
            ..self
        }
    }
}

/// The state that a part is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChildState {
    /// It is being started.
    Starting,
    /// It does its work, or waits for some.
    Running,
    /// It has ended, and waits until it is started again.
    BackingOff,
    /// It runs, and has not marked its heartbeat for its [stall limit](ChildSpec::stall_limit).
    Stalled,
    /// It is being stopped, or what is left of it is after it ended by itself.
    Stopping,
    /// It stays down until a person says otherwise, because it has failed too often or a person has parked it.
    Parked,
    /// It stays down until a person starts it or the node starts again.
    StoppedByAPerson,
}

impl ChildState {
    /// Every state.
    pub const ALL: [Self; 7] = [
        Self::Starting,
        Self::Running,
        Self::BackingOff,
        Self::Stalled,
        Self::Stopping,
        Self::Parked,
        Self::StoppedByAPerson,
    ];

    /// Its one spelling, in the log and in the entries of the journal, which stay for good.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Running => "running",
            Self::BackingOff => "backing_off",
            Self::Stalled => "stalled",
            Self::Stopping => "stopping",
            Self::Parked => "parked",
            Self::StoppedByAPerson => "stopped_by_a_person",
        }
    }
}

impl fmt::Display for ChildState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// Where a part marks that it goes on. Each part has one of its own and takes it when it is made. One with several threads
/// takes one for each, because a thread that hangs does not show in a heartbeat that another one marks as well.
///
/// One that nobody holds the [`Pulse`] of is as good as any other to the part, such as in a test. The supervisor makes each one
/// [for its part](Self::of), and one without a name is for tests.
#[derive(Debug, Default)]
pub struct Heartbeat(Arc<Marks>);

/// What a heartbeat shares with those who look at it.
#[derive(Debug, Default)]
struct Marks {
    count: AtomicU64,
    #[cfg(feature = "fault-injection")]
    faults: faults::Faults,
}

// What a site runs has the count and nothing else.
#[cfg(not(feature = "fault-injection"))]
const _: () = assert!(size_of::<Marks>() == size_of::<AtomicU64>());

impl Heartbeat {
    /// One for the part with this code, which is its spelling in the journal.
    ///
    /// Only the faults of a test ask for the name. A build without the feature `fault-injection` does not keep it.
    #[must_use]
    pub fn of(part: &'static str) -> Self {
        let _ = part;
        Self(Arc::new(Marks {
            count: AtomicU64::new(0),
            #[cfg(feature = "fault-injection")]
            faults: faults::Faults::of(part),
        }))
    }

    /// Marks that a piece of work is done or that an idle wait has come round.
    ///
    /// It is one count in memory. It reads no clock, takes no lock and never waits.
    pub fn mark(&self) {
        #[cfg(feature = "fault-injection")]
        self.0.faults.strike();
        // Nothing else is read by it, so its order among other changes does not matter.
        self.0.count.fetch_add(1, Ordering::Relaxed);
    }

    /// What the supervisor sees of it.
    #[must_use]
    pub fn pulse(&self) -> Pulse {
        Pulse {
            marks: Arc::clone(&self.0),
            seen: self.0.count.load(Ordering::Relaxed),
            silence: Duration::ZERO,
        }
    }

    /// Waits for `what`, however long that takes, and marks every [`ROUND`] meanwhile. It is for a part that has
    /// nothing to do until then.
    ///
    /// `what` only waits. When it blocks the thread that polls it, nothing marks, and that is how it is to be. When it
    /// waits for a lock of Tokio that never comes free, this goes on marking and hides that, so take a lock outside.
    ///
    /// Nothing of `what` is lost when a round is over. Dropping this drops it.
    ///
    /// It is there with the feature `tokio`.
    ///
    /// # Panics
    ///
    /// Outside of a Tokio runtime with time enabled.
    #[cfg(feature = "tokio")]
    pub async fn while_idle<Wait: Future>(&self, what: Wait) -> Wait::Output {
        self.while_asking(Duration::MAX, what).await
    }

    /// Waits for `what`, which is the end of a call that may take `limit`, and marks every [`ROUND`] until then. After
    /// that it goes on waiting and marks no more, so that a call which never comes back shows.
    ///
    /// Take `limit` from the call itself and not from a figure beside it. Everything else is as for
    /// [`while_idle`](Self::while_idle).
    ///
    /// # Panics
    ///
    /// Outside of a Tokio runtime with time enabled.
    #[cfg(feature = "tokio")]
    pub async fn while_asking<Call: Future>(&self, limit: Duration, what: Call) -> Call::Output {
        let mut what = std::pin::pin!(what);
        let mut left = limit;
        loop {
            #[cfg(feature = "fault-injection")]
            self.0.faults.stall().await;
            self.mark();
            if left.is_zero() {
                break;
            }
            let round = left.min(ROUND);
            if let Ok(done) = tokio::time::timeout(round, what.as_mut()).await {
                self.mark();
                return done;
            }
            left -= round;
        }
        let done = what.await;
        self.mark();
        done
    }
}

/// The side of a [`Heartbeat`] that only looks. It has no way to mark:
///
/// ```compile_fail,E0599
/// let heartbeat = kelva_base::supervision::Heartbeat::default();
/// heartbeat.pulse().mark();
/// ```
#[derive(Debug)]
pub struct Pulse {
    marks: Arc<Marks>,
    /// How many there were at the last look.
    seen: u64,
    /// How long there had been no new one at the last look.
    silence: Duration,
}

impl Pulse {
    /// Looks whether there is a new mark, and gives for how long there has been none.
    ///
    /// `passed` is how much a silence has grown since the last look. Whoever looks decides that, because only it knows
    /// whether it came late itself.
    pub fn look(&mut self, passed: Duration) -> Duration {
        let marks = self.marks.count.load(Ordering::Relaxed);
        if marks == self.seen {
            self.silence = self.silence.saturating_add(passed);
        } else {
            self.seen = marks;
            self.silence = Duration::ZERO;
        }
        self.silence
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::collections::BTreeSet;

    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn a_silence_grows_by_what_the_looker_says_and_ends_with_a_mark() {
        let heartbeat = Heartbeat::default();
        heartbeat.mark();
        let mut pulse = heartbeat.pulse();
        // What was marked before anybody looked is nothing new.
        assert_eq!(pulse.look(SECOND), SECOND);
        assert_eq!(pulse.look(Duration::ZERO), SECOND);
        assert_eq!(pulse.look(3 * SECOND), 4 * SECOND);
        heartbeat.mark();
        assert_eq!(pulse.look(3 * SECOND), Duration::ZERO);
        assert_eq!(pulse.look(SECOND), SECOND);
        assert_eq!(pulse.look(Duration::MAX), Duration::MAX);
        assert_eq!(pulse.look(SECOND), Duration::MAX);
    }

    /// The journal keeps the codes for good, so two states may not share one.
    #[test]
    fn each_state_has_a_code_of_its_own_in_the_spelling_of_the_journal() {
        let codes: BTreeSet<_> = ChildState::ALL.iter().map(|state| state.code()).collect();
        assert_eq!(codes.len(), ChildState::ALL.len());
        let is_plain = |code: &&str| code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
        assert!(codes.iter().all(is_plain), "{codes:?}");
    }

    #[cfg(feature = "tokio")]
    mod waiting {
        use std::future::{pending, ready};
        use std::sync::mpsc;

        use tokio::time::{Instant, sleep, timeout};

        use super::*;

        /// The longest silence of `heartbeat` in `length`, looked at each second, while `wait` goes on without an end.
        async fn longest_silence(
            mut pulse: Pulse,
            length: Duration,
            wait: impl Future<Output = ()>,
        ) -> Duration {
            let looks = async {
                let mut longest = Duration::ZERO;
                for _ in 0..length.as_secs() {
                    sleep(SECOND).await;
                    longest = longest.max(pulse.look(SECOND));
                }
                longest
            };
            tokio::select! {
                () = wait => panic!("it never comes"),
                longest = looks => longest,
            }
        }

        #[tokio::test(start_paused = true)]
        async fn an_idle_wait_marks_for_as_long_as_it_lasts() {
            let heartbeat = Heartbeat::default();
            let idle = heartbeat.while_idle(pending());
            let silence = longest_silence(heartbeat.pulse(), 3600 * SECOND, idle).await;
            assert!(silence <= ROUND, "{silence:?}");
        }

        /// It marks for as long as the call may take, a part of a round included, and is silent from then on.
        #[tokio::test(start_paused = true)]
        async fn a_call_that_never_comes_back_is_silent_from_its_limit_on() {
            for limit in [0, 1, 9, 15, 60] {
                let heartbeat = Heartbeat::default();
                let limit = limit * SECOND;
                let asks = heartbeat.while_asking(limit, pending());
                let silence = longest_silence(heartbeat.pulse(), limit, asks).await;
                assert!(silence <= ROUND, "{silence:?} before {limit:?}");

                let asks = heartbeat.while_asking(limit, pending());
                let after = 10 * SECOND;
                let silence = longest_silence(heartbeat.pulse(), limit + after, asks).await;
                let is_so = (after - SECOND..=after).contains(&silence);
                assert!(is_so, "{silence:?} at {after:?} after {limit:?}");
            }
        }

        #[tokio::test(start_paused = true)]
        async fn a_wait_ends_when_the_answer_comes_also_after_the_limit() {
            let heartbeat = Heartbeat::default();
            for limit in [Duration::ZERO, 3 * SECOND, 5 * SECOND, Duration::MAX] {
                let mut pulse = heartbeat.pulse();
                let began = Instant::now();
                let answer = async {
                    sleep(5 * SECOND).await;
                    "it came"
                };
                assert_eq!(heartbeat.while_asking(limit, answer).await, "it came");
                assert_eq!(began.elapsed(), 5 * SECOND, "{limit:?}");
                assert_eq!(pulse.look(SECOND), Duration::ZERO);
            }
            assert_eq!(heartbeat.while_idle(ready(1)).await, 1);
        }

        /// What blocks its thread is no wait, so nothing marks beside it.
        #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
        async fn a_call_that_blocks_is_not_marked_from_beside() {
            let heartbeat = Heartbeat::default();
            let mut pulse = heartbeat.pulse();
            let (release, held) = mpsc::channel::<()>();
            let (tell, begun) = mpsc::channel();
            let task = tokio::spawn(async move {
                let blocks = async move {
                    tell.send(()).unwrap();
                    let _ = held.recv();
                };
                heartbeat.while_idle(blocks).await;
            });
            begun.recv().unwrap();
            assert_eq!(pulse.look(SECOND), Duration::ZERO);
            for seconds in 1..=20 {
                assert_eq!(pulse.look(SECOND), seconds * SECOND);
            }
            drop(release);
            timeout(30 * SECOND, task).await.unwrap().unwrap();
            assert_eq!(pulse.look(SECOND), Duration::ZERO);
        }
    }
}
