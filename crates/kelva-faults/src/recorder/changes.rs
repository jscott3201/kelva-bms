//! Which frames are events.

use std::mem;
use std::sync::Arc;
use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use kelva_base::journal::{Stamp, Stamps};
use kelva_runtime::frame::{
    Answer, Frame, HeldInput, InputRecord, NotEvaluated, NotRunning, Output, Parked, Run,
};

use crate::event::{AnswerEvent, Evaluated, Lost, RunRecord, StoredState, Subject};
use crate::journal::stopped::SessionEnd;
use crate::journal::{bounded, to_the_microsecond};

/// What an event has instead of its session while nobody knows that. The first session is 1, and the store takes no event
/// without one.
const UNKNOWN_SESSION: u64 = 0;

/// An event, and why it is one.
#[derive(Clone, Debug)]
pub(super) struct Change {
    pub(super) event: AnswerEvent,
    /// When it was found. Every try to store it has this one.
    pub(super) found: Stamp,
    /// Whether it is no longer stored as it is found: a try to store it has failed, or it waits behind one that had.
    pub(super) is_late: bool,
    /// Whether the frame said the same as the one before it, and is an event only for the frames that are
    /// lost between them.
    pub(super) is_only_a_gap: bool,
    /// Whether it may be in the file already, from a try of which nobody knows how it ended.
    pub(super) may_be_stored: bool,
}

/// What makes a frame an event when it is another than in the frame before.
#[derive(Clone, Debug, PartialEq)]
struct Says {
    answer: Answer,
    /// The number of its run, unless the engine took no frame in it.
    run: Option<u64>,
    out_of_service_input: bool,
}

/// What is known of the frames so far. The recorders of one start of the node have it one after the other.
#[derive(Debug)]
pub(super) struct Changes {
    subject: Subject,
    /// `None` until the events of the sessions before this one can be read.
    session: Option<u64>,
    /// The last one that this start of the node had before. Events of it may still wait.
    before: u64,
    period: Duration,
    /// What the last frame said. `None` until the first one, which is an event whatever it says.
    last: Option<Says>,
    evaluated: Evaluated,
    /// The time from which the session counts.
    zero: Option<MonotonicTime>,
    /// When the last frame was due.
    last_due: Option<MonotonicTime>,
    /// The frames that the engine refused since the last event.
    refused: u64,
    /// What is missing since the last event because an event was given up when no other one waited behind it.
    missing: Lost,
    /// The frames that the engine refused since the start of the node, whichever recorder ran.
    all_refused: u64,
    stamps: Stamps,
}

impl Changes {
    pub(super) fn new(subject: Subject, period: Duration, stamps: Stamps) -> Self {
        Self {
            stamps,
            subject,
            session: None,
            before: 0,
            period,
            last: None,
            evaluated: Evaluated::default(),
            zero: None,
            last_due: None,
            refused: 0,
            missing: Lost::default(),
            all_refused: 0,
        }
    }

    /// For a test that has made its clock later than these.
    #[cfg(test)]
    pub(super) fn has_stamps(&mut self, stamps: Stamps) {
        self.stamps = stamps;
    }

    /// A defect for a test: without a period nobody can work out what is missing before a frame, and the second one panics.
    #[cfg(test)]
    pub(super) fn has_a_period(&mut self, period: Duration) {
        self.period = period;
    }

    pub(super) fn subject(&self) -> &Subject {
        &self.subject
    }

    pub(super) fn session(&self) -> Option<u64> {
        self.session
    }

    /// Another recorder goes on from here. Its first frame is an event whatever it says, as the first one of the node is.
    ///
    /// While nobody knows the session, what is found goes on to be of the one that comes next.
    pub(super) fn goes_on_in_another_session(&mut self) {
        self.last = None;
        if let Some(session) = self.session.take() {
            self.before = session;
            self.zero = None;
        }
    }

    /// The session is this one or a later one, after others that left `before` to know. What was found without a session
    /// until now, of which `waiting` has the events, becomes what it had been if this had been known all the while. An event
    /// of an earlier session stays as it is.
    pub(super) fn is_session<'a>(
        &mut self,
        session: u64,
        before: Evaluated,
        waiting: impl Iterator<Item = &'a mut Change>,
    ) {
        let after = |own: &mut Evaluated| {
            // The first answer of this session leaves nothing of the ones before to say.
            if own.last.is_none() {
                own.last = before.last;
                own.not_since = before.not_since.or(own.not_since);
            }
        };
        // The store may not have the events of the one before yet.
        let session = session.max(self.before.saturating_add(1));
        self.session = Some(session);
        after(&mut self.evaluated);
        for Change { event, .. } in waiting.filter(|it| it.event.session == UNKNOWN_SESSION) {
            event.session = session;
            after(&mut event.evaluated);
        }
    }

    /// This event was given up, and the next one is to tell of that.
    pub(super) fn is_missing(&mut self, event: &AnswerEvent) {
        self.refused += event.refused;
        self.missing.frames += event.lost.frames;
        self.missing.events += event.lost.events + 1;
    }

    /// An event was lost while it was being made. The next one is to tell of that.
    pub(super) const fn is_missing_one(&mut self) {
        self.missing.events += 1;
    }

    /// What is missing that no event tells of yet.
    pub(super) fn missing(&self) -> Lost {
        self.missing
    }

    /// How things stand at the end of `session`, when the queue has dropped so many frames after the last one that is here.
    pub(super) fn end(&self, session: u64, dropped: u64) -> SessionEnd {
        SessionEnd {
            subject: self.subject.clone(),
            session,
            evaluated: self.evaluated,
            refused: self.refused,
            lost: Lost {
                frames: self.missing.frames + dropped,
                events: self.missing.events,
            },
        }
    }

    /// The stamp of what the recorder does now.
    pub(super) fn stamp(&self) -> Stamp {
        self.stamps.now()
    }

    pub(super) fn period(&self) -> Duration {
        self.period
    }

    pub(super) fn evaluated(&self) -> Evaluated {
        self.evaluated
    }

    pub(super) fn all_refused(&self) -> u64 {
        self.all_refused
    }

    /// The event that the frame is, when it says something else than the one before it or when frames are
    /// lost between the two.
    ///
    /// The frames are those of one instance, in their order.
    pub(super) fn take(&mut self, frame: Frame) -> Option<Change> {
        let frames_lost = self.missing_before(&frame);
        self.last_due = Some(frame.due);
        // They are missing until an event tells of them, also when a panic ends this.
        self.missing.frames += frames_lost;
        let zero = *self.zero.get_or_insert(frame.run.origin);

        let answer = bounded_answer(&frame.answer);
        let read_at = to_the_microsecond(frame.read_at.civil());
        match answer {
            Answer::Fault | Answer::Clear => {
                self.evaluated = Evaluated {
                    last: Some(read_at),
                    not_since: None,
                };
            }
            Answer::NotEvaluated(_) => {
                self.evaluated.not_since.get_or_insert(read_at);
            }
        }

        if matches!(answer, Answer::NotEvaluated(NotEvaluated::EngineRefused(_))) {
            self.refused += 1;
            self.all_refused += 1;
        }

        let Run {
            number,
            cause,
            offset,
            origin,
            began: _,
            decided,
        } = frame.run;
        // While the engine refuses its frames each one begins another run. A rule that is loading or parked is in none.
        let run = match answer {
            Answer::NotEvaluated(
                NotEvaluated::EngineRefused(_)
                | NotEvaluated::NotRunning(NotRunning::Loading | NotRunning::Parked(_)),
            ) => None,
            _ => Some(number),
        };
        let says = Says {
            answer: answer.clone(),
            run,
            out_of_service_input: frame.out_of_service_input,
        };
        let is_the_same = self.last.as_ref() == Some(&says);
        if is_the_same && frames_lost == 0 {
            return None;
        }
        self.last = Some(says);

        // No frame and no run is from before the first run that was seen.
        let since_zero = |time: MonotonicTime| time.checked_duration_since(zero);
        let mut event = AnswerEvent {
            subject: self.subject.clone(),
            session: self.session.unwrap_or(UNKNOWN_SESSION),
            answer,
            run: RunRecord {
                number,
                cause,
                stored_state: decided.and_then(StoredState::of),
                offset: offset.as_duration(),
                origin: since_zero(origin).unwrap_or_default(),
            },
            frame: frame.number,
            engine_time: frame.engine_time,
            due: since_zero(frame.due).unwrap_or_default(),
            read_at,
            continuous: frame.continuous,
            out_of_service_input: frame.out_of_service_input,
            inputs: frame.inputs.into_iter().map(bounded_input).collect(),
            outputs: frame.outputs.into_iter().map(bounded_output).collect(),
            evaluated: self.evaluated,
            refused: 0,
            lost: Lost::default(),
        };
        let found = self.stamp();
        // The last step, so that no panic loses a count.
        event.refused = mem::take(&mut self.refused);
        event.lost = mem::take(&mut self.missing);
        Some(Change {
            event,
            found,
            is_late: false,
            is_only_a_gap: is_the_same,
            may_be_stored: false,
        })
    }

    /// How many instants between the last frame and this one nobody has told of. The frame tells of those that were missed,
    /// and of those that the rule left out.
    ///
    /// The count of the queue itself cannot say where the dropped frames were: when a frame comes out of a
    /// full queue, those that were dropped are from after it. A queue never drops its first frame.
    fn missing_before(&self, frame: &Frame) -> u64 {
        let Some(last_due) = self.last_due else {
            return 0;
        };
        let between = frame.due.checked_duration_since(last_due);
        let periods = between.unwrap_or_default().as_nanos() / self.period.as_nanos();
        let periods = u64::try_from(periods).unwrap_or(u64::MAX);
        let told = frame.skipped.saturating_add(frame.left_out);
        periods.saturating_sub(1).saturating_sub(told)
    }
}

/// The answer with every text in it cut to what may be stored. The texts are the engine's and may hold
/// names from a program.
fn bounded_answer(answer: &Answer) -> Answer {
    let held = |held: &HeldInput| HeldInput {
        input: bounded_name(&held.input),
        cause: held.cause,
    };
    let reason = match answer {
        Answer::Fault => return Answer::Fault,
        Answer::Clear => return Answer::Clear,
        Answer::NotEvaluated(reason) => reason,
    };
    Answer::NotEvaluated(match reason {
        NotEvaluated::NotRunning(NotRunning::Loading) => {
            NotEvaluated::NotRunning(NotRunning::Loading)
        }
        NotEvaluated::NotRunning(NotRunning::Parked(why)) => {
            NotEvaluated::NotRunning(NotRunning::Parked(match why {
                Parked::ClockOutOfRange(message) => Parked::ClockOutOfRange(bounded(message)),
                Parked::EngineNotBuilt(message) => Parked::EngineNotBuilt(bounded(message)),
                Parked::Panicked => Parked::Panicked,
                Parked::EngineBuildStalled => Parked::EngineBuildStalled,
                Parked::ProgramUnreadable => Parked::ProgramUnreadable,
            }))
        }
        NotEvaluated::NotRunning(NotRunning::Warming {
            waiting_for,
            overdue,
        }) => NotEvaluated::NotRunning(NotRunning::Warming {
            waiting_for: held(waiting_for),
            overdue: *overdue,
        }),
        NotEvaluated::InputHeld(input) => NotEvaluated::InputHeld(held(input)),
        NotEvaluated::Restarted => NotEvaluated::Restarted,
        NotEvaluated::EngineRefused(message) => NotEvaluated::EngineRefused(bounded(message)),
    })
}

fn bounded_input(input: InputRecord) -> InputRecord {
    InputRecord {
        name: bounded_name(&input.name),
        ..input
    }
}

fn bounded_output(output: Output) -> Output {
    Output {
        name: bounded_name(&output.name),
        ..output
    }
}

fn bounded_name(name: &str) -> Arc<str> {
    bounded(name).into()
}
