//! Which frames are events.

use std::sync::Arc;
use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use kelva_base::journal::{Stamp, Stamps};
use kelva_runtime::frame::{
    Answer, Frame, HeldInput, InputRecord, NotEvaluated, NotRunning, Output, Parked, Run,
};

use crate::event::{AnswerEvent, Evaluated, Lost, RunRecord, Subject};
use crate::journal::{bounded, to_the_microsecond};

/// What an event has instead of its session while nobody knows that. The first session is 1, and the store takes no event
/// without one.
const UNKNOWN_SESSION: u64 = 0;

/// An event, and why it is one.
#[derive(Debug)]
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

/// What is known of the frames of one session so far.
#[derive(Debug)]
pub(super) struct Changes {
    subject: Subject,
    /// `None` until the events of the sessions before this one can be read.
    session: Option<u64>,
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
    /// The frames that the engine refused in this session.
    all_refused: u64,
    stamps: Stamps,
}

impl Changes {
    pub(super) fn new(subject: Subject, period: Duration, stamps: Stamps) -> Self {
        Self {
            stamps,
            subject,
            session: None,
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

    pub(super) fn subject(&self) -> &Subject {
        &self.subject
    }

    pub(super) fn session(&self) -> Option<u64> {
        self.session
    }

    /// The session is this one, after others that left `before` to know. What was found until now, of which `waiting` has
    /// the events, becomes what it had been if this had been known all the while.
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
        self.session = Some(session);
        after(&mut self.evaluated);
        for Change { event, .. } in waiting {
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

    /// What is missing that no event tells of yet.
    pub(super) fn missing(&self) -> Lost {
        self.missing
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
            ..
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

        let missing = std::mem::take(&mut self.missing);
        // No frame and no run is from before the first run that was seen.
        let since_zero = |time: MonotonicTime| time.checked_duration_since(zero);
        let event = AnswerEvent {
            subject: self.subject.clone(),
            session: self.session.unwrap_or(UNKNOWN_SESSION),
            answer,
            run: RunRecord {
                number,
                cause,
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
            refused: std::mem::take(&mut self.refused),
            lost: Lost {
                frames: frames_lost + missing.frames,
                events: missing.events,
            },
        };
        Some(Change {
            event,
            found: self.stamps.now(),
            is_late: false,
            is_only_a_gap: is_the_same,
            may_be_stored: false,
        })
    }

    /// How many instants between the last frame and this one nobody has told of.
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
        periods.saturating_sub(1).saturating_sub(frame.skipped)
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
