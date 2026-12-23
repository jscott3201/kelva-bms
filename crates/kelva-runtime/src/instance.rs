//! A bound rule, running.
//!
//! [`Instance::step`] is all there is to it: given a way to read the clock, it runs the frame that is
//! due, if one is, and gives the record of it. It has no clock of its own, waits for nothing and starts
//! no thread, so the same steps over the same values give the same records. Whoever calls it does the
//! waiting: a [`ScanPool`](crate::scan::ScanPool) in the node, and a test with a simulated clock.
//!
//! # Time
//!
//! Frames are due on a grid, one period apart, that never moves. Where in its period it lies is the
//! instance's [offset](crate::offset). The first frame is due at the first such instant from the start of the
//! instance on, so up to a period after it. The grid is the monotonic clock's, so setting the time of day
//! changes no frame.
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
//! - when the frame is not [continuous](crate::continuity), because one before it was missed or refused by
//!   the engine, or because it is late itself;
//! - when the answer to the frame before it had a shape that does not fit the program, so that the host
//!   refused it;
//! - when the frame before it was late. Nothing was lost since, and the engine's tracker says so. But a
//!   delay that began in the late frame would count from the time at which that one ran, and the span below
//!   from the instant before it.
//!
//! Either way the run begins in a frame in which every input has passed. In a new run the delays have only
//! begun, and a fault that is there may not show yet. Until the program has run for as long as its delays
//! can take [together](crate::rule::FaultRule::settling), the answer is
//! [`Restarted`](NotEvaluated::Restarted) and never clear. The outputs are in the record all the same.
//!
//! # Stopped
//!
//! The engine finds the place of each frame among the instants of its run. When there is none, the clock or
//! the first instant is wrong, and so is every time that the program would be told. The instance stops for
//! good: only a new one runs the rule again, which a start of the node makes. The log says so once, and each
//! frame from then on says that the engine [refused](NotEvaluated::EngineRefused) it. The records go on, so
//! whoever takes them sees a rule that is refused and not one that is silent.

use std::mem;
use std::time::Duration;

use kelva_base::clock::{Moment, MonotonicTime};
use kelva_base::id::{EquipmentId, PointId};
use kelva_points::table::LatestValues;
use oce_api::{Engine, FrameSlots};
use oce_cadence::CadenceError;
use tracing::error;

use crate::binding::BoundRule;
use crate::continuity::{Break, Continuity, Judged, Placed};
use crate::frame::{
    Answer, Frame, HeldInput, InputRecord, NotEvaluated, NotRunning, Output, Run, RunStart,
};
use crate::offset::Offset;
use crate::period::Period;

mod outputs;

/// How long warming may take before it is reported as unable to start. It counts from the first frame, which is
/// the first that can find an input missing.
const WARMING_LIMIT: Duration = Duration::from_secs(5 * 60);

/// A bound rule with an engine of its own and the state it has reached.
pub struct Instance {
    rule: BoundRule,
    /// When the first frame is due: instant 0 of the grid.
    first_due: MonotonicTime,
    /// The last instant of the grid that was looked at.
    last_seen: Option<u64>,
    /// For each input, whether it has passed the gate since the instance started.
    was_ok: Vec<bool>,
    program: Running,
    /// The values for one frame. It is empty between frames: no value is kept from one to the next.
    values: Vec<oce_api::Value>,
    /// Why the instance has stopped for good, if it has.
    stopped: Option<String>,
}

/// One run of the program.
struct Running {
    run: Run,
    /// The instant of the grid that is frame 0 of the run. It does not move while the run lasts.
    first: u64,
    continuity: Continuity,
    /// Whether its last frame was late. Then it was its only one, and the next frame begins another run.
    is_late: bool,
    /// Without one there is no state to go on from, and the next run begins because of this.
    engine: Result<(Engine, FrameSlots), RunStart>,
}

impl Instance {
    /// Starts an instance of `rule` on `equipment`. Its first frame is due at the first instant of its
    /// [offset](Offset::of) from `now` on, less than a period later.
    #[must_use]
    pub fn start(rule: BoundRule, equipment: EquipmentId, now: Moment) -> Self {
        let offset = Offset::of(&rule.id, equipment, rule.grid.period());
        Self::start_with(rule, offset, now)
    }

    fn start_with(rule: BoundRule, offset: Offset, now: Moment) -> Self {
        let inputs = rule.inputs.len();
        let first_due = offset.first_instant(now.monotonic());
        Self {
            program: Running {
                run: Run {
                    number: 1,
                    cause: RunStart::Load,
                    offset,
                    origin: first_due,
                    began: now,
                },
                first: 0,
                continuity: Continuity::new(rule.grid),
                is_late: false,
                // When it fails the first frame tries again, and reports it.
                engine: rule
                    .program
                    .fresh_engine()
                    .map_err(|_| RunStart::InputsBack),
            },
            rule,
            first_due,
            last_seen: None,
            was_ok: vec![false; inputs],
            values: Vec::with_capacity(inputs),
            stopped: None,
        }
    }

    /// When the next frame is due. Before that, [`step`](Self::step) does nothing.
    #[must_use]
    pub fn next_due(&self) -> MonotonicTime {
        self.due(self.last_seen.map_or(0, |seen| seen.saturating_add(1)))
    }

    /// How long it is from one frame to the next.
    #[must_use]
    pub const fn period(&self) -> Period {
        self.rule.grid.period()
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
        // `None` is a time from before the first instant.
        let since_first = now().monotonic().checked_duration_since(self.first_due)?;
        let instant = self.rule.grid.last_due(since_first);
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
        let ran = match (self.place(instant, late_by), passed) {
            (Err(stopped), _) => Err(stopped),
            (Ok(placed), Ok(())) => self.run(instant, late_by, placed, skipped, read_at),
            (Ok(_), Err(reason)) => {
                // What the program remembers is no longer gone on from.
                self.program.engine = Err(RunStart::InputsBack);
                Err(reason)
            }
        };
        self.values.clear();

        let Running { run, first, .. } = self.program;
        let number = instant - first;
        // The run may have begun in this frame.
        let placed = self.rule.grid.place(number, late_by).ok();
        let engine_time = placed.map_or_else(
            || self.rule.grid.reading(number, late_by),
            |placed| placed.engine_time,
        );
        let is_on_time = placed.is_some_and(|placed| placed.is_on_time());
        let is_settled = is_on_time && engine_time >= self.rule.settling;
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
        self.first_due
            .saturating_add(self.rule.grid.instant(instant))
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
                overdue: self.rule.grid.instant(instant) >= WARMING_LIMIT,
            })),
            (None, Some(held)) => Err(NotEvaluated::InputHeld(held)),
            (None, None) => Ok(()),
        };
        (records, passed)
    }

    /// Where the frame of `instant` lies in the current run.
    ///
    /// # Errors
    ///
    /// What the frame says when the instance has stopped. It stops here when the engine has no place for the
    /// frame.
    fn place(&mut self, instant: u64, late_by: Duration) -> Result<Placed, NotEvaluated> {
        if let Some(why) = &self.stopped {
            return Err(NotEvaluated::EngineRefused(why.clone()));
        }
        let number = instant - self.program.first;
        let placed = self.rule.grid.place(number, late_by);
        placed.map_err(|error| {
            let since_first = self.rule.grid.reading(number, late_by);
            NotEvaluated::EngineRefused(self.stop(error, since_first))
        })
    }

    /// Stops the instance for good, and says so in the log. `since_first` is how long after the first instant
    /// of its run the frame lies. Gives why, for a person to read.
    fn stop(&mut self, error: CadenceError, since_first: Duration) -> String {
        let (rule, run) = (&self.rule.id, self.program.run.number);
        error!(
            rule,
            run,
            seconds_since_first_instant = since_first.as_secs_f64(),
            %error,
            "a fault rule has stopped until the node starts again: its clock or the first instant of its run \
             is wrong"
        );
        let why = format!(
            "the rule has stopped until the node starts again: its cadence has no place for the frame: {error}"
        );
        self.stopped.insert(why).clone()
    }

    /// Runs the program once on `self.values`, in a new run when it cannot go on from its state.
    /// `read_at` is when the values had been copied, and `late_by` how long after the instant that was.
    /// `placed` is where that is in the current run, and `skipped` how many frames were missed before it.
    fn run(
        &mut self,
        instant: u64,
        late_by: Duration,
        mut placed: Placed,
        skipped: u64,
        read_at: Moment,
    ) -> Result<Ran, NotEvaluated> {
        let (state, mut judged) = self.program.go_on(&placed, skipped);
        let (mut engine, slots) = match state {
            Ok(state) => state,
            Err(cause) => {
                self.program.run = Run {
                    number: self.program.run.number.saturating_add(1),
                    cause,
                    offset: self.program.run.offset,
                    origin: self.due(instant),
                    began: read_at,
                };
                self.program.first = instant;
                self.program.continuity = Continuity::new(self.rule.grid);
                self.program.is_late = false;
                placed = self.place(instant, late_by)?;
                let fresh = self.rule.program.fresh_engine().map_err(|error| {
                    NotEvaluated::NotRunning(NotRunning::Loading(error.to_string()))
                })?;
                // Nothing came before this frame in its run, so it only has to be on time.
                let last = fresh.0.last_frame_time();
                judged = self.program.continuity.judge(&placed, last);
                fresh
            }
        };

        let accepted = match engine.execute_slots(&slots, placed.seconds, &self.values) {
            Ok(accepted) => accepted,
            Err(error) => {
                let refused = NotEvaluated::EngineRefused(error.to_string());
                // It is as it was, and the tracker finds the instant without a frame.
                self.program.engine = Ok((engine, slots));
                return Err(refused);
            }
        };
        let program = &self.rule.program;
        let read = outputs::read(
            &program.outputs,
            program.fault,
            accepted.output_count(),
            |slot| accepted.output(slot),
        )
        .map_err(|misfit| {
            // It is refused as the engine's own refusals are. But the engine has gone on, to a state that
            // nobody may go on from.
            self.program.engine = Err(RunStart::FrameMissed);
            NotEvaluated::EngineRefused(misfit.to_string())
        })?;
        let continuous = judged.continuous;
        self.program.continuity.accept(judged);
        self.program.is_late = !placed.is_on_time();
        self.program.engine = Ok((engine, slots));
        Ok(Ran {
            outputs: read.outputs,
            fault: read.fault,
            continuous,
        })
    }
}

impl Running {
    /// Takes the engine out, to run the frame that lies there on it. The error is why the frame has to
    /// begin a new run instead. `skipped` is how many frames were missed since the last.
    fn go_on(
        &mut self,
        placed: &Placed,
        skipped: u64,
    ) -> (Result<(Engine, FrameSlots), RunStart>, Judged) {
        let mut state = mem::replace(&mut self.engine, Err(RunStart::InputsBack));
        // The host's own fresh start, because the tracker finds nothing lost after a late frame. It comes
        // before the tracker is asked: a late frame can have run past this one's instant, and an engine takes
        // no time before its last.
        if self.is_late && state.is_ok() {
            state = Err(if skipped == 0 {
                RunStart::FrameLate
            } else {
                RunStart::FrameMissed
            });
        }
        let last = state.as_ref().ok();
        let last = last.and_then(|(engine, _)| engine.last_frame_time());
        // Without an engine this still tells of a loss that was reported before a hold, or in it.
        let judged = self.continuity.judge(placed, last);
        let state = match judged.lost {
            Some(RunStart::ClockStep) => Err(RunStart::ClockStep),
            lost => state.and_then(|state| lost.map_or(Ok(state), Err)),
        };
        (state, judged)
    }
}

#[cfg(test)]
impl Instance {
    /// Starts an instance whose first frame is due at `now`, whatever its equipment. The tests of this crate that
    /// need frames at known instants start theirs here.
    pub(crate) fn start_due(rule: BoundRule, now: Moment) -> Self {
        let offset = Offset::due_at(now.monotonic(), rule.grid.period());
        Self::start_with(rule, offset, now)
    }

    /// Gives the frames of the current run, from the next one on, to `engine` in place of the instance's
    /// own. It stands in for an engine that answers otherwise than the program promises. A run that starts
    /// fresh builds its engine from the program again.
    ///
    /// The tracker compares the engine's last frame with the one that it was told of. So the stand-in runs a
    /// frame at the time of the last one first, on `x`, its one input.
    pub(crate) fn answer_with(&mut self, mut engine: (Engine, FrameSlots), x: f64) {
        let last = self.program.engine.as_ref().unwrap().0.last_frame_time();
        if let Some(last) = last {
            let (engine, slots) = &mut engine;
            let x = [oce_api::Value::Real(x)];
            engine.execute_slots(slots, last, &x).unwrap();
        }
        self.program.engine = Ok(engine);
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
