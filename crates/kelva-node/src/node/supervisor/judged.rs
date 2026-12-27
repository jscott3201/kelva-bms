//! What the looks make of the two runtimes.
//!
//! | Runtime | What counts | For how long | What follows |
//! | --- | --- | --- | --- |
//! | Core | The silence of its heartbeat | 10 s | The process [ends](super::CoreFault::CoreRuntime), unless a stop was asked for |
//! | Services | That no [wake-up](super::wake) has run | 30 s | A line at `ERROR`. Nothing is given up |
//! | Services | That they were passed over, although wake-ups ran | 30 s | A line at `WARN` |
//!
//! All of it grows with the looks, by a second for each at most. So a machine that slept ends nothing.
//!
//! The heartbeat of a runtime is a task of its own there, and is there from the start of the node on. It wants to run once a
//! second and writes down how late it did. That of the services is only a measurement: a runtime that is busy runs it far
//! later than a wake-up, and still answers.
//!
//! A runtime is no part. It has no state, no step in the stop and no entry in the journal.
//!
//! The design is the supervision note, `docs/design/supervision-recovery.md` (AIO-537), "How each runtime is judged".

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_base::supervision::{Heartbeat, Pulse};
use tokio::task::JoinSet;
use tokio::time::sleep;
use tracing::{error, info, warn};

use super::wake::{Answer, Answers};
use crate::node::runtimes::{CoreRuntime, OneOfTheTwo, ServiceRuntime};

/// How often the heartbeat of a runtime is due.
const BEAT: Duration = Duration::from_secs(1);

/// For how long that of the core runtime may be silent, as for every core part.
const CORE_LIMIT: Duration = Duration::from_secs(10);

/// A core runtime that was silent for this long is named beside a part that is over its own limit. Both mark at least every
/// two seconds. So when the runtime freezes they get there in the same look or a few looks apart, and this is longer than that.
const NAMED_FROM: Duration = Duration::from_secs(5);

/// For how long the runtime of the services may do nothing, or everything too late, before the log says so.
const SERVICES_LIMIT: Duration = Duration::from_secs(30);

/// The heartbeats of both runtimes. They end when this is dropped.
pub(super) struct Beats {
    _tasks: JoinSet<()>,
}

/// What is seen of one heartbeat.
pub(super) struct Beat {
    pulse: Pulse,
    /// By how many milliseconds the last mark came late.
    late: Arc<AtomicU64>,
    silence: Duration,
}

impl Beat {
    pub(super) fn of(heartbeat: &Heartbeat) -> Self {
        Self {
            pulse: heartbeat.pulse(),
            late: Arc::default(),
            silence: Duration::ZERO,
        }
    }

    fn start<Runtime: OneOfTheTwo>(
        runtime: &Runtime,
        clock: Clock,
        tasks: &mut JoinSet<()>,
    ) -> Self {
        let heartbeat = Heartbeat::of(Runtime::NAME);
        let beat = Self::of(&heartbeat);
        let writes = Arc::clone(&beat.late);
        let beats = async move {
            loop {
                let before = clock.now().monotonic();
                sleep(BEAT).await;
                let took = clock.now().monotonic().checked_duration_since(before);
                let late = took.unwrap_or_default().saturating_sub(BEAT);
                writes.store(in_ms(late), Ordering::Relaxed);
                heartbeat.mark();
            }
        };
        tasks.spawn_on(beats, runtime.handle());
        beat
    }

    /// How late the last mark was, or how late the next one is by now, whichever is more.
    fn late_ms(&self) -> u64 {
        let by_now = self.silence.saturating_sub(BEAT);
        self.late.load(Ordering::Relaxed).max(in_ms(by_now))
    }
}

fn in_ms(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

/// The two runtimes, as far as the looks have seen them.
#[derive(Default)]
pub(super) struct Judged {
    pub(super) core: Option<Beat>,
    pub(super) services: Option<Beat>,
    /// For how long no wake-up has run on that of the services.
    does_nothing: Duration,
    /// For how long the services were passed over.
    passed_over: Duration,
    /// Whether the log has that it does nothing, and not yet that it goes on.
    is_told_of_nothing: bool,
    /// Whether the log has that it is late. It is told again only after a look that judged the services.
    is_told_of_late: bool,
}

/// What the line of a core fault tells of the two runtimes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::node) struct Seen {
    /// Whether each of them ran the wake-up of the last look in time.
    pub(super) core_answers: Option<bool>,
    pub(super) services_answer: Option<bool>,
    /// Whether the core runtime was silent for so long that it is named beside a part.
    pub(super) core_is_silent: bool,
    /// How late the heartbeat of each is.
    pub(super) core_late_ms: Option<u64>,
    pub(super) services_late_ms: Option<u64>,
}

impl Judged {
    /// Starts the heartbeat of each runtime.
    pub(super) fn start(
        clock: &Clock,
        core: &CoreRuntime,
        services: &ServiceRuntime,
    ) -> (Self, Beats) {
        let mut tasks = JoinSet::new();
        let judged = Self {
            core: Some(Beat::start(core, clock.clone(), &mut tasks)),
            services: Some(Beat::start(services, clock.clone(), &mut tasks)),
            ..Self::default()
        };
        (judged, Beats { _tasks: tasks })
    }

    /// One look, `passed` after the last one. `services` is what their runtime did with the wake-ups since then.
    pub(super) fn look(&mut self, passed: Duration, services: Option<Answer>) {
        for beat in [&mut self.core, &mut self.services].into_iter().flatten() {
            beat.silence = beat.pulse.look(passed);
        }
        let grown = |time: Duration| time.saturating_add(passed);
        (self.does_nothing, self.passed_over) = match services {
            None | Some(Answer::InTime) => Default::default(),
            Some(Answer::Late) => (Duration::ZERO, grown(self.passed_over)),
            Some(Answer::Nothing) => (grown(self.does_nothing), grown(self.passed_over)),
        };
    }

    /// Says in the log when the runtime of the services does nothing or is late, once for each time. Nobody calls this once
    /// the node stops: there is nothing to do then but to wait for the stop, and the step of the API says how it went.
    pub(super) fn tell(&mut self) {
        let does_nothing = self.does_nothing >= SERVICES_LIMIT;
        if does_nothing && !self.is_told_of_nothing {
            let silent_s = self.does_nothing.as_secs();
            error!(
                silent_s,
                "the runtime of the services does nothing any more, so the API answers nobody; the node goes on with its \
                 automation, and a restart of the node brings the API back"
            );
            self.is_told_of_nothing = true;
        }
        if self.is_told_of_nothing && self.does_nothing.is_zero() {
            info!("the runtime of the services goes on, and the API can answer again");
            self.is_told_of_nothing = false;
        }
        if self.passed_over.is_zero() {
            self.is_told_of_late = false;
        }
        if self.passed_over >= SERVICES_LIMIT && !does_nothing && !self.is_told_of_late {
            let late_s = self.passed_over.as_secs();
            warn!(
                late_s,
                "the runtime of the services does everything late, so nobody can say how the API does, and one that has ended \
                 is not started again before this is over"
            );
            self.is_told_of_late = true;
        }
    }

    /// Whether the node cannot go on because its core runtime does nothing.
    pub(super) fn core_is_over_its_limit(&self) -> bool {
        self.core_silence() >= CORE_LIMIT
    }

    fn core_silence(&self) -> Duration {
        self.core.as_ref().map_or(Duration::ZERO, |it| it.silence)
    }

    /// What the line of a core fault tells.
    pub(super) fn seen(&self, answers: Answers) -> Seen {
        let in_time = |answer: Option<Answer>| answer.map(|it| it == Answer::InTime);
        Seen {
            core_answers: in_time(answers.core),
            services_answer: in_time(answers.services),
            core_is_silent: self.core_silence() >= NAMED_FROM,
            core_late_ms: self.core.as_ref().map(Beat::late_ms),
            services_late_ms: self.services.as_ref().map(Beat::late_ms),
        }
    }
}
