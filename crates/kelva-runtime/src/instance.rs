//! A bound rule, running.
//!
//! [`Instance::step`] is all there is to it: given a way to read the clock, it runs the frame that is
//! due, if one is, and gives the record of it. It has no clock of its own, waits for nothing and starts
//! no thread, so the same steps over the same values give the same records. Whoever calls it does the
//! waiting: [`ScanThread`](crate::scan::ScanThread) in the node, and a test with a simulated clock.
//!
//! # Time
//!
//! Frames are due on a grid, one period apart, that begins when the instance starts and never moves. It
//! is the monotonic clock's, so setting the time of day changes no frame.
//!
//! - **On time.** A frame whose inputs were copied no more than a quarter of the period after it was due
//!   runs on its own instant, and the program cannot tell.
//! - **Late.** A later one is no observation of its instant. It runs by itself in a fresh program that is
//!   told when it really ran, and the next frame starts fresh again. Were it taken for its instant, a
//!   delay that began with it would end too early by as much as it was late.
//! - **Missed.** When the next frame is due already, the one before it is skipped and never made up for.
//!
//! The program is told a time of its own. It is zero in the first frame of a run and `k` periods in frame
//! `k`, as one multiplication and never as a sum of steps.
//!
//! # Runs
//!
//! A program never goes on across a gap. Its delays would take the gap as one step: a rule that asks for
//! 15 seconds of mismatch, and saw one in the last frame before a gap of two minutes and in the first
//! after it, would report a fault at once, though nobody saw what happened between. So the state is
//! dropped, and a new run begins in the frame that finds the gap:
//!
//! - when the inputs pass the gate after a frame in which one did not;
//! - when the [verdict](crate::continuity::Verdict) on the frame is not continuous, because one before it
//!   was missed, late, refused by the engine, or answered in a shape that does not fit the program and so
//!   refused by the host, or because it is late itself.
//!
//! Either way the run begins in a frame in which every input has passed. In a new run the delays have only
//! begun, and a fault that is there may not show yet. Until the program has run for as long as its delays
//! can take [together](crate::rule::FaultRule::settling), the answer is
//! [`Restarted`](NotEvaluated::Restarted) and never clear. The outputs are in the record all the same.

use std::time::Duration;

use kelva_base::clock::{Moment, MonotonicTime};
use kelva_base::id::PointId;
use kelva_points::table::LatestValues;
use oce_api::{Engine, FrameSlots};

use crate::binding::BoundRule;
use crate::continuity::{Break, Cadence, CadenceTracker, FrameContinuity, Reason};
use crate::frame::{
    Answer, Frame, HeldInput, InputRecord, NotEvaluated, NotRunning, Output, Run, RunStart,
};

mod outputs;

/// How long warming may take before it is reported as unable to start.
const WARMING_LIMIT: Duration = Duration::from_secs(5 * 60);

/// A bound rule with an engine of its own and the state it has reached.
pub struct Instance {
    rule: BoundRule,
    cadence: Cadence,
    /// When the first frame is due: instant 0 of the grid.
    started: MonotonicTime,
    /// The last instant of the grid that was looked at.
    last_seen: Option<u64>,
    /// For each input, whether it has passed the gate since the instance started.
    was_ok: Vec<bool>,
    program: Running,
    /// The values for one frame. It is empty between frames: no value is kept from one to the next.
    values: Vec<oce_api::Value>,
}

/// One run of the program.
struct Running {
    run: Run,
    /// The instant of the grid that is frame 0 of the run. It does not move while the run lasts.
    first: u64,
    continuity: CadenceTracker,
    /// `None` once the state is no longer to be gone on from, and when no engine could be built.
    engine: Option<(Engine, FrameSlots)>,
}

impl Instance {
    /// Starts an instance of `rule`. Its first frame is due at `now`.
    #[must_use]
    pub fn start(rule: BoundRule, now: Moment) -> Self {
        let cadence = Cadence::new(rule.period);
        let inputs = rule.inputs.len();
        Self {
            program: Running {
                run: Run {
                    number: 1,
                    cause: RunStart::Load,
                    origin: now.monotonic(),
                    began: now,
                },
                first: 0,
                continuity: CadenceTracker::new(cadence),
                // When it fails the first frame tries again, and reports it.
                engine: rule.program.fresh_engine().ok(),
            },
            rule,
            cadence,
            started: now.monotonic(),
            last_seen: None,
            was_ok: vec![false; inputs],
            values: Vec::with_capacity(inputs),
        }
    }

    /// When the next frame is due. Before that, [`step`](Self::step) does nothing.
    #[must_use]
    pub fn next_due(&self) -> MonotonicTime {
        self.due(self.last_seen.map_or(0, |seen| seen.saturating_add(1)))
    }

    /// Tells of a loss that the clock does not show. The program starts fresh in the next frame that has
    /// its inputs.
    pub fn report(&mut self, cause: Break) {
        self.program.continuity.report(cause);
    }

    /// Runs the frame that is due, or gives `None` when none is.
    ///
    /// When several are due it runs the last of them and skips the others. The inputs are copied from
    /// `latest`, all at once and for this frame only.
    ///
    /// `now` reads the clock that `latest` judges ages with. It is called once to find the frame that is
    /// due, and once more when the inputs have been copied. The second reading says how late the frame
    /// is: the thread can be held up between the two, and the inputs then show a later time than the
    /// first reading does.
    pub fn step(
        &mut self,
        mut now: impl FnMut() -> Moment,
        latest: &LatestValues,
    ) -> Option<Frame> {
        // `None` is a time from before the start.
        let since_start = now().monotonic().checked_duration_since(self.started)?;
        let (instant, _) = self.cadence.locate(since_start);
        if self.last_seen.is_some_and(|seen| instant <= seen) {
            return None;
        }
        let skipped = self.last_seen.map_or(instant, |seen| instant - seen - 1);
        self.last_seen = Some(instant);

        let (inputs, passed) = self.pass_gate(latest, instant);
        let due = self.due(instant);
        let read_at = now();
        // The clock never goes back, and it was past this instant at the first reading.
        let late_by = read_at.monotonic().checked_duration_since(due);
        let late_by = late_by.unwrap_or_default();
        let ran = match passed {
            Ok(()) => self.run(instant, late_by, read_at),
            Err(reason) => {
                // What the program remembers is no longer gone on from.
                self.program.engine = None;
                Err(reason)
            }
        };
        self.values.clear();

        let Running { run, first, .. } = self.program;
        let number = instant - first;
        let engine_time = self.cadence.stamp(number, late_by);
        let is_settled = self.cadence.is_on_time(late_by) && engine_time >= self.rule.settling;
        let ran_at_all = ran.is_ok();
        let (answer, continuous, outputs) = match ran {
            Err(reason) => (Answer::NotEvaluated(reason), false, Vec::new()),
            Ok(Ran {
                outputs,
                fault,
                continuous,
            }) => {
                let answer = if !is_settled {
                    Answer::NotEvaluated(NotEvaluated::Restarted)
                } else if fault {
                    Answer::Fault
                } else {
                    Answer::Clear
                };
                (answer, continuous, outputs)
            }
        };
        Some(Frame {
            run,
            number,
            engine_time,
            due,
            read_at,
            skipped,
            answer,
            continuous,
            out_of_service_input: ran_at_all && inputs.iter().any(is_out_of_service),
            inputs,
            outputs,
        })
    }

    fn due(&self, instant: u64) -> MonotonicTime {
        self.started.saturating_add(self.cadence.instant(instant))
    }

    /// Copies the inputs and checks each of them. When all pass, their values are in `self.values`.
    fn pass_gate(
        &mut self,
        latest: &LatestValues,
        instant: u64,
    ) -> (Vec<InputRecord>, Result<(), NotEvaluated>) {
        let points = self.rule.inputs.iter().map(|input| input.binding.point);
        let readings = latest.read_many(points.collect::<Vec<PointId>>());
        let mut records = Vec::with_capacity(readings.len());
        let mut held = None;
        let mut waiting_for = None;
        self.values.clear();
        for ((input, was_ok), reading) in
            self.rule.inputs.iter().zip(&mut self.was_ok).zip(&readings)
        {
            records.push(input.record(reading));
            match input.check(reading) {
                Ok(value) => {
                    *was_ok = true;
                    self.values.push(value);
                }
                Err(cause) => {
                    let this = HeldInput {
                        input: input.name.clone(),
                        cause,
                    };
                    if !*was_ok {
                        waiting_for.get_or_insert_with(|| this.clone());
                    }
                    held.get_or_insert(this);
                }
            }
        }
        let passed = match (waiting_for, held) {
            (Some(waiting_for), _) => Err(NotEvaluated::NotRunning(NotRunning::Warming {
                waiting_for,
                overdue: self.cadence.instant(instant) >= WARMING_LIMIT,
            })),
            (None, Some(held)) => Err(NotEvaluated::InputHeld(held)),
            (None, None) => Ok(()),
        };
        (records, passed)
    }

    /// Runs the program once on `self.values`, in a new run when it cannot go on from its state.
    /// `read_at` is when the values had been copied, and `late_by` how long after the instant that was.
    fn run(
        &mut self,
        instant: u64,
        late_by: Duration,
        read_at: Moment,
    ) -> Result<Ran, NotEvaluated> {
        let due = self.due(instant);
        let Running {
            run,
            first,
            continuity,
            engine,
        } = &mut self.program;
        let mut verdict = continuity.verdict(instant - *first, late_by);
        let cause = match (verdict.reason, &engine) {
            // The tracker stays through a hold, so a loss that was reported before it or in it is not
            // forgotten.
            (Reason::Pending(_), _) => Some(RunStart::NotContinuous(verdict.reason)),
            (_, None) => Some(RunStart::InputsBack),
            (_, Some(_)) if verdict.continuous => None,
            (_, Some(_)) => Some(RunStart::NotContinuous(verdict.reason)),
        };
        if let Some(cause) = cause {
            *engine = None;
            *run = Run {
                number: run.number.saturating_add(1),
                cause,
                origin: due,
                began: read_at,
            };
            *first = instant;
            *continuity = CadenceTracker::new(self.cadence);
            // Nothing came before this frame in its run, so it only has to be on time.
            verdict = continuity.verdict(0, late_by);
        }
        let (engine, slots) = match engine {
            Some(engine) => engine,
            none => {
                let fresh = self.rule.program.fresh_engine().map_err(|error| {
                    NotEvaluated::NotRunning(NotRunning::Loading(error.to_string()))
                })?;
                none.insert(fresh)
            }
        };

        let number = instant - *first;
        let engine_time = self.cadence.stamp(number, late_by).as_secs_f64();
        let accepted = engine
            .execute_slots(slots, engine_time, &self.values)
            .map_err(|error| NotEvaluated::EngineRefused(error.to_string()))?;
        // An answer that does not fit the program is refused as the engine's own refusals are: it is not
        // accepted, so the next frame is not continuous and starts fresh. That the engine has gone on
        // to a state of its own does not matter, since nothing goes on from it.
        let program = &self.rule.program;
        let read = outputs::read(
            &program.outputs,
            program.fault,
            accepted.output_count(),
            |slot| accepted.output(slot),
        )
        .map_err(|misfit| NotEvaluated::EngineRefused(misfit.to_string()))?;
        if self.cadence.is_on_time(late_by) {
            continuity.accept(number);
        }
        Ok(Ran {
            outputs: read.outputs,
            fault: read.fault,
            continuous: verdict.continuous,
        })
    }
}

#[cfg(test)]
impl Instance {
    /// Gives the frames of the current run, from the next one on, to `engine` in place of the instance's
    /// own. It stands in for an engine that answers otherwise than the program promises. A run that starts
    /// fresh builds its engine from the program again.
    pub(crate) fn answer_with(&mut self, engine: (Engine, FrameSlots)) {
        self.program.engine = Some(engine);
    }
}

/// What a frame that the engine accepted gave.
struct Ran {
    /// Every output, in the program's order.
    outputs: Vec<Output>,
    /// The value of `yFault`.
    fault: bool,
    continuous: bool,
}

fn is_out_of_service(input: &InputRecord) -> bool {
    input.flags.is_some_and(|flags| flags.out_of_service)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod wrong_shape;
