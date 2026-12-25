//! A bound rule, running.
//!
//! [`Instance::step`] is all there is to it: given a way to read the clock, it runs the frame that is
//! due, if one is, and gives the record of it. It has no clock of its own and starts no thread, so the
//! same steps over the same values give the same records. It waits for nothing but a lock that somebody
//! has for a moment ([`scan`](crate::scan) names them). Whoever calls it waits for the frames: a
//! [`ScanPool`](crate::scan::ScanPool) in the node, and a test with a simulated clock.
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
//! `k`, as one multiplication and never as a sum of steps. A run that goes on from a stored state counts from that state.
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
//!   the engine, because it is late itself, or because one of its inputs was silent for longer than it may be;
//! - when somebody has told of a [loss](crate::losses) that no frame shows. Each frame looks for that once it has copied its
//!   inputs, and the gate refuses what it copied until every input that the loss concerns was read again;
//! - when the answer to the frame before it had a shape that does not fit the program, so that the host
//!   refused it;
//! - when the frame before it was late. Nothing was lost since, and the engine's tracker says so. But a
//!   delay that began in the late frame would count from the time at which that one ran, and the span below
//!   from the instant before it.
//!
//! Either way the run begins in a frame in which every input has passed, and says [why](RunStart). Of several causes it
//! gives the first one of a fixed order, also when they come one after another before it can begin. A silence that only a
//! tracker found gives way to a frame that was missed or late, though a lapse that was told comes before both.
//!
//! In a new run the delays have only begun, and a fault that is there may not show yet. Until the program has run for as
//! long as its delays can take [together](crate::rule::FaultRule::settling), the answer is
//! [`Restarted`](NotEvaluated::Restarted) and never clear. The outputs are in the record all the same.
//!
//! The engine of a run that begins after such a gap is made from the program's seed, on the scan thread and in the frame
//! that needs it. That takes microseconds. When the engine of the run before has run no frame yet, the new run has that
//! one. The first engine and the one after a panic come from the [loader](crate::loader). No engine is made of a program
//! that hung the loader: the frame that needs one parks the instance.
//!
//! # After a start of the node
//!
//! An instance can be [started](Instance::start_from) with the state that it had when the node was stopped. Whether it goes
//! on from that is [decided](crate::restart) by the clocks, once before the engine is ordered and once more in each frame
//! until one is accepted. Only a frame that has all of its inputs can take the state. Until then the state waits, and it is
//! given up when the gap has become too long.
//!
//! - **The first frame** is told the time one period after the last frame before the stop, however long the node was away.
//!   Its answer is [`Restarted`](NotEvaluated::Restarted), because nobody has watched the gap. The time that the program
//!   has run goes on from where it was, so the frame after it can have an answer. When it is late it is told how late, and
//!   the next one on time starts fresh as after any late frame.
//! - **An instant that comes too soon** after the last frame is left out: there is no record of it, it counts as no missed
//!   one but as [left out](Frame::left_out), and the instance starts at the next. It is left out while the loader is at
//!   work too, because the state may come. When there is no state any more, no instant is.
//! - **Only the first engine** of an instance can have the state. Whatever ends its run, or the wait, the next one is
//!   fresh. That is so after a panic of the instance too, and when the engine refuses the first frame.
//!
//! The first run with an accepted frame says what was [decided](Run::decided).
//!
//! # States
//!
//! An instance starts [loading](InstanceState::Loading). It has ordered its first engine from the loader, and nobody
//! waits for it. Meanwhile the gate reads its inputs, and an input that passes has passed. When the engine is there the
//! instance is warming until each input has passed once, and from then on it is running, or holding after a frame that
//! was refused. A frame finds the engine that was handed over since the one before it.
//!
//! # A step that nobody reported
//!
//! The clock of the frames never goes back. When a tracker finds that a time did, and no [report](crate::losses) explains it
//! that the instance has heard since its last accepted frame, something does not hold that all the rest stands on. The frame
//! has no answer then, and the log has an error with the rule. A run begins once every input was read again, and says
//! [why](RunStart::ClockStep). After a second one within an hour the instance is parked. The panics have an hour of their
//! own. The first step that any instance finds in a start of the node is told to all of them.
//!
//! # A panic
//!
//! Everything that a frame does for this one instance is inside a boundary: its gate and trackers, making its engine,
//! the frame, reading the outputs, dropping the engine. A panic there ends neither the thread nor another instance. Its
//! instant has passed, and the frame has a record with the inputs that were read by then. What the panic may have left
//! halfway is made new: the engine, the trackers and the values. Which inputs have passed the gate is kept, and so is
//! what the instance knows of the losses. When making the trackers panics too, that is the second panic.
//!
//! After the first panic another engine is ordered, and the instance is loading until it is there. The run that begins
//! then says [why](RunStart::Panicked). After a second one within an hour the instance is parked. The hour is on the boot
//! clock, and begins with the first of the two. When its program has hung the loader, the first panic parks it, because
//! no other engine will come.
//!
//! One is not counted: a panic while the instance has an engine with a [stored state](self#after-a-start-of-the-node), until
//! that has had an accepted frame. The state can be what is wrong, and the next engine is a fresh one.
//!
//! # Parked
//!
//! A parked instance runs nothing, its gate neither, and only a start of the node ends that. The log says once
//! [why](Parked). The records go on, so whoever takes them sees a rule that is parked and not one that is silent.
//!
//! One whose program [hung the loader](crate::loader) goes on with the engine that it has, or that was handed over to it
//! before, also when its first frame comes after a missed one. It is parked in the frame that needs another one. When its
//! first frame comes late, that one runs and has no answer, and the next frame needs another engine. One that waits for
//! its first engine is parked in its next frame.
//!
//! One can be parked [from its start](Instance::start_parked): when the node cannot read what its store has of the program.

use std::mem;
use std::time::Duration;

use kelva_base::clock::{Moment, MonotonicTime, trust};
use kelva_base::id::{EquipmentId, PointId};
use kelva_points::sample::Arrival;
use kelva_points::table::{LatestValues, Reading};
use oce_cadence::CadenceError;
use tracing::error;

use crate::binding::BoundRule;
use crate::boundary::{TwiceInAnHour, contain, drop_inside};
use crate::continuity::{Continuity, Judged, Placed, WentBack};
use crate::frame::{
    Answer, Frame, HeldInput, HoldCause, InputRecord, NotEvaluated, NotRunning, Output, Parked,
    Run, RunStart,
};
use crate::loader::{Fresh, Handed, OrderBook, Orders, Ticket};
use crate::losses::{Listener, Losses};
use crate::offset::Offset;
use crate::period::Period;
use crate::rule::{Accepted, Made};
use crate::snapshot::{Found, Refusal};
#[cfg(test)]
use crate::tests::faults::{LONG_AFTER, Place};
#[cfg(test)]
use oce_api::{Engine, FrameSlots};

use self::coming_back::ComingBack;
use self::running::Running;

mod capture;
mod coming_back;
mod outputs;
mod running;
mod state;

pub use capture::NotCaptured;
pub use state::InstanceState;
pub(crate) use state::Shown;

/// How long warming may take before it is reported as unable to start. It counts from the first
/// instant: nothing looks for the inputs before it.
const WARMING_LIMIT: Duration = Duration::from_secs(5 * 60);

/// A bound rule with an engine of its own and the state it has reached.
///
/// Dropping it retires it.
pub struct Instance {
    rule: BoundRule,
    equipment: EquipmentId,
    /// When the first frame is due: instant 0 of the grid.
    first_due: MonotonicTime,
    /// The last instant of the grid that was looked at.
    last_seen: Option<u64>,
    /// The instants since the last frame that were [left out](self#after-a-start-of-the-node).
    left_out: u64,
    /// For each input, whether it has passed the gate since the instance started. No panic changes that.
    was_ok: Vec<bool>,
    program: Running,
    /// What it has of the state from before the start of the node. `None` once a frame was accepted.
    coming_back: Option<ComingBack>,
    /// What it has heard of the losses that show in no frame. No panic changes that either.
    listener: Listener,
    /// The values for one frame. It is empty between frames: no value is kept from one to the next.
    values: Vec<oce_api::Value>,
    /// For each input how the reading came that the last frame let through, or `None`.
    readings: Vec<Option<Arrival>>,
    orders: Orders,
    /// The order that is open. Without an engine the instance is loading while there is one.
    ticket: Option<Ticket>,
    panics: TwiceInAnHour,
    /// The steps that its trackers found and no report explains.
    steps: TwiceInAnHour,
    /// Whether it has found one that it did not tell of yet.
    tells: bool,
    /// Why the instance is parked, if it is.
    parked: Option<Parked>,
    shown: Shown,
}

impl Instance {
    /// Starts an instance of `rule` on `equipment`. Its first frame is due at the first instant of its
    /// [offset](Offset::of) from `now` on, less than a period later.
    ///
    /// It orders its engine in `book` and does not wait for it. An instance that is stepped before a
    /// [`Loader`](crate::loader::Loader) has done the order says that it is loading.
    ///
    /// Whoever tells `losses` of a loss from now on tells this instance too, wherever it is by then.
    #[must_use]
    pub fn start(
        rule: BoundRule,
        equipment: EquipmentId,
        now: Moment,
        book: &OrderBook,
        losses: &Losses,
    ) -> Self {
        let offset = Offset::of(&rule.id, equipment, rule.grid.period());
        Self::start_with(rule, equipment, offset, now, book, losses)
    }

    /// Starts an instance as [`start`](Self::start) does, with what the start of the node has `found` of it in the store. It
    /// goes on from that when it has [missed nothing](self#after-a-start-of-the-node), and starts fresh otherwise.
    ///
    /// `now` is read after the store was, and with the clock and the trust in it that the instance is stepped with.
    #[must_use]
    pub fn start_from(
        rule: BoundRule,
        equipment: EquipmentId,
        found: Found,
        now: trust::Reading,
        book: &OrderBook,
        losses: &Losses,
    ) -> Self {
        let offset = Offset::of(&rule.id, equipment, rule.grid.period());
        Self::start_with_state(rule, equipment, offset, found, now, book, losses)
    }

    /// Starts an instance that is [parked](Parked::ProgramUnreadable) already, because the node cannot read what its store
    /// has of the program. It orders no engine, and none of its frames runs the program. The frames come all the same, each
    /// at the instant at which that of a [started](Self::start) one would, and say why.
    #[must_use]
    pub fn start_parked(
        rule: BoundRule,
        equipment: EquipmentId,
        now: Moment,
        book: &OrderBook,
        losses: &Losses,
    ) -> Self {
        let offset = Offset::of(&rule.id, equipment, rule.grid.period());
        let mut parked = Self::without_an_order(rule, equipment, offset, now, book, losses);
        parked.park(Parked::ProgramUnreadable);
        parked.shown.set(InstanceState::Parked);
        parked
    }

    fn start_with(
        rule: BoundRule,
        equipment: EquipmentId,
        offset: Offset,
        now: Moment,
        book: &OrderBook,
        losses: &Losses,
    ) -> Self {
        let mut instance = Self::without_an_order(rule, equipment, offset, now, book, losses);
        instance.ticket = Some(instance.orders.order());
        instance
    }

    fn without_an_order(
        rule: BoundRule,
        equipment: EquipmentId,
        offset: Offset,
        now: Moment,
        book: &OrderBook,
        losses: &Losses,
    ) -> Self {
        let inputs = rule.inputs.len();
        let first_due = offset.first_instant(now.monotonic());
        let orders = book.orders(&rule.program);
        let gaps = { rule.inputs.iter() }.map(|input| input.longest_silence);
        Self {
            program: Running {
                run: Run {
                    number: 1,
                    cause: RunStart::Load,
                    offset,
                    origin: first_due,
                    began: now,
                    decided: None,
                },
                first: 0,
                from: 0,
                continuity: Continuity::new(rule.grid, first_due, Duration::ZERO, gaps),
                is_late: false,
                engine: None,
                begins: RunStart::Load,
                next: None,
            },
            ticket: None,
            orders,
            coming_back: Some(ComingBack::with_nothing(&rule, Refusal::NoSnapshot)),
            listener: Listener::new(losses, rule.inputs().map(|input| input.point)),
            rule,
            equipment,
            first_due,
            last_seen: None,
            left_out: 0,
            was_ok: vec![false; inputs],
            values: Vec::with_capacity(inputs),
            readings: Vec::with_capacity(inputs),
            panics: TwiceInAnHour::default(),
            steps: TwiceInAnHour::default(),
            tells: false,
            parked: None,
            shown: Shown::new(InstanceState::Loading),
        }
    }

    /// The state that its last frame left.
    #[must_use]
    pub fn state(&self) -> InstanceState {
        self.shown.get()
    }

    /// The same for whoever does not have the instance.
    pub(crate) fn shown(&self) -> Shown {
        self.shown.clone()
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

    /// Runs the frame that is due, or gives `None` when none is.
    ///
    /// When several are due it runs the last of them and skips the others. The inputs are copied from
    /// `latest`, all at once and for this frame only. It gives `None` for an instant that is [left
    /// out](self#after-a-start-of-the-node) too, and the next one is due a period later.
    ///
    /// `now` reads the clock that `latest` judges ages with, and whether it is trusted. It is called once to
    /// find the frame that is due, and once more when the inputs have been copied. The second reading says
    /// how late the frame is: the thread can be held up between the two, and the inputs then show a later
    /// time than the first reading does. The first one is when the frame was, for a [capture](Self::capture).
    ///
    /// A panic in what works for this instance does not leave this. One in `now` does, and so does one while the others
    /// are told of a step of the clock that the instance found.
    pub fn step(
        &mut self,
        mut now: impl FnMut() -> trust::Reading,
        latest: &LatestValues,
    ) -> Option<Frame> {
        let first_reading = now();
        let looked = first_reading.moment.monotonic();
        // `None` is a time from before the first instant.
        let since_first = looked.checked_duration_since(self.first_due)?;
        let instant = self.rule.grid.last_due(since_first);
        if self.last_seen.is_some_and(|seen| instant <= seen) {
            return None;
        }
        let is_first = self.last_seen.is_none();
        let mut skipped = self.last_seen.map_or(instant, |seen| instant - seen - 1);
        // The instant has passed, whatever comes. An instance that panicked would be due at once again otherwise.
        self.last_seen = Some(instant);

        let mut inputs = Vec::new();
        let due = self.due(instant);
        let passed = self.inside(looked, |it| {
            it.looks_for_its_state(due, first_reading)?;
            Ok(it.pass_gate(latest, instant, &mut inputs))
        });
        let last_reading = now();
        let read_at = last_reading.moment;
        // The clock never goes back, and it was past this instant at the first reading.
        let late_by = read_at.monotonic().checked_duration_since(due);
        let late_by = late_by.unwrap_or_default();
        let passed = passed.and_then(|passed| {
            self.inside(looked, |it| {
                it.take_what_was_handed_over(looked)?;
                it.look_at_the_clocks(due, last_reading, passed.is_ok());
                let leaves_out = it.leaves_out(instant, is_first);
                if leaves_out {
                    it.left_out += skipped + 1;
                }
                Ok((!leaves_out).then_some(passed))
            })
        });
        let passed = passed.transpose()?;
        let ran = passed.and_then(|passed| {
            self.inside(looked, |it| {
                let may_run = passed.is_ok() && it.ticket.is_none();
                let goes_on = may_run && it.goes_on_from_its_state(instant, is_first, read_at);
                let placed = it.place(instant, late_by)?;
                if goes_on {
                    // Each instant before this one came too soon, whether the thread looked at it or not.
                    it.left_out += mem::take(&mut skipped);
                } else if is_first {
                    // The first run began with the instance, and goes on here.
                    it.program.engine = match it.program.next.take() {
                        // The loader had one for a state that is given up.
                        None if may_run => Some(it.another_engine()?),
                        next => next,
                    };
                }
                #[cfg(test)]
                {
                    let Running {
                        engine, continuity, ..
                    } = &mut it.program;
                    go_back(&it.rule, Place::Judge, continuity, engine.as_mut());
                }
                // A frame that is held is judged too. What was lost before it is why the next run begins.
                let judged = it.program.judge(&placed, &it.readings);
                // It comes before anything that can drop the engine. A panic there has new trackers made, and they would
                // know nothing of the step.
                let found = it.listener.unexplained(&judged);
                let found = found.map(|step| it.restart(step, read_at));
                let found = found.transpose()?;
                if !goes_on {
                    it.program.end_after(&judged, skipped);
                }
                if passed.is_err() {
                    it.program.lose(RunStart::InputsBack);
                }
                // While there is no engine it is not the inputs that the instance waits for.
                if it.ticket.is_some() {
                    return Err(NotEvaluated::NotRunning(NotRunning::Loading));
                }
                passed?;
                if let Some(waits) = found {
                    return Err(waits);
                }
                it.run(instant, late_by, placed, judged, first_reading, read_at)
            })
        });
        // What comes of it is no matter of this one instance.
        if mem::take(&mut self.tells) {
            self.listener.tell_of_the_step();
        }
        self.values.clear();

        let Running { run, first, .. } = self.program;
        let number = instant - first;
        // The run may have begun in this frame, or the frame got no place before. A panic here does not count. A frame
        // that did not run has its answer already, and its record only loses the exact time. One that ran needs its
        // place for the answer: without it nobody knows whether the run has settled, so it says that it has not.
        let placed = contain(|| self.find(number, late_by).ok());
        let placed = placed.unwrap_or_default();
        let engine_time = placed.map_or_else(
            || {
                self.rule
                    .grid
                    .reading(self.program_instant(number), late_by)
            },
            |placed| placed.engine_time,
        );
        let is_on_time = placed.is_some_and(|placed| placed.is_on_time());
        // Nobody has watched the time before it, however long the program had run by then.
        let is_first_after_a_restore = run.cause == RunStart::Restored && number == 0;
        let is_settled =
            is_on_time && !is_first_after_a_restore && engine_time >= self.rule.settling;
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
        self.shown.set(InstanceState::after(&answer));
        Some(Frame {
            run,
            number,
            engine_time,
            due,
            read_at,
            skipped,
            left_out: mem::take(&mut self.left_out),
            answer,
            continuous,
            out_of_service_input: ran_at_all && inputs.iter().any(is_out_of_service),
            inputs,
            outputs,
        })
    }

    /// Does `work` for this instance, and nothing when it is parked. A panic ends here and counts, at `looked` on the
    /// boot clock.
    fn inside<T>(
        &mut self,
        looked: MonotonicTime,
        work: impl FnOnce(&mut Self) -> Result<T, NotEvaluated>,
    ) -> Result<T, NotEvaluated> {
        if let Some(why) = &self.parked {
            return Err(NotEvaluated::NotRunning(NotRunning::Parked(why.clone())));
        }
        contain(|| work(self)).unwrap_or_else(|_| Err(self.has_panicked(looked)))
    }

    /// Makes new what the panic may have left halfway, and orders another engine, or parks the instance when it is the
    /// second panic within an hour. One while an engine has the stored state does not count, because that state can be what
    /// is wrong. Gives what the frame says.
    fn has_panicked(&mut self, looked: MonotonicTime) -> NotEvaluated {
        let is_of_the_state = self.has_an_engine_with_its_state();
        self.gives_up_the_state("the instance panicked");
        if !is_of_the_state && self.panics.is_second(looked) {
            return self.park(Parked::Panicked);
        }
        if self.orders.is_marked() {
            return self.park(Parked::EngineBuildStalled);
        }
        error!(
            rule = self.rule.id,
            run = self.program.run.number,
            "a fault rule has panicked, and starts fresh with a new engine"
        );
        self.program.drop_engines(RunStart::Panicked);
        // A panic in here is one more. The first that counts is followed by another try.
        while contain(|| self.program.continuity = self.new_trackers()).is_err() {
            if self.panics.is_second(looked) {
                return self.park(Parked::Panicked);
            }
        }
        self.program.is_late = false;
        self.values.clear();
        if self.ticket.is_none() {
            self.ticket = Some(self.orders.order());
        }
        NotEvaluated::NotRunning(NotRunning::Loading)
    }

    /// Ends the run in a frame that found a step, and had its inputs at `read_at`. The next one begins once every input was
    /// read again. Gives what the frame says when nothing else keeps it from running.
    ///
    /// # Errors
    ///
    /// What the frame says when it is the second one within an hour, which parks the instance.
    fn restart(&mut self, step: WentBack, read_at: Moment) -> Result<NotEvaluated, NotEvaluated> {
        if self.steps.is_second(read_at.monotonic()) {
            return Err(self.park(Parked::ClockOutOfRange(step.to_string())));
        }
        error!(
            rule = self.rule.id,
            run = self.program.run.number,
            %step,
            "a fault rule has found a step of the clock that nobody reported, and starts fresh"
        );
        self.may_have_lost_time();
        self.tells = true;
        self.listener.found_a_step(read_at.monotonic());
        self.program.lose(RunStart::ClockStep);
        // The old ones would give the same step again until a frame is accepted.
        self.program.continuity = self.new_trackers();
        // Every input is too old now. A rule without any only starts fresh.
        let first = self.rule.inputs.first().map(|input| HeldInput {
            input: input.name.clone(),
            cause: HoldCause::Stale,
        });
        Ok(first.map_or(NotEvaluated::Restarted, NotEvaluated::InputHeld))
    }

    /// Parks the instance, and says so in the log. Gives what each frame says from now on.
    fn park(&mut self, why: Parked) -> NotEvaluated {
        error!(
            rule = self.rule.id,
            run = self.program.run.number,
            %why,
            "a fault rule is parked until the node starts again"
        );
        // Nothing is counted any more.
        self.drop_all();
        NotEvaluated::NotRunning(NotRunning::Parked(self.parked.insert(why).clone()))
    }

    /// Drops every engine and whatever may still bring one, each in a boundary of its own.
    fn drop_all(&mut self) {
        self.program.drop_engines(RunStart::Load);
        let _ = drop_inside(self.ticket.take());
        let _ = drop_inside(self.coming_back.take());
    }

    /// Looks whether the order was done, and takes the engine for the next run.
    ///
    /// # Errors
    ///
    /// What the frame says when no engine comes of the order.
    fn take_what_was_handed_over(&mut self, looked: MonotonicTime) -> Result<(), NotEvaluated> {
        let Some(ticket) = &self.ticket else {
            return Ok(());
        };
        let Some(handed) = ticket.look() else {
            // Nobody does the order any more, and there may be no loader that could say so.
            if self.orders.is_marked() {
                return Err(self.park(Parked::EngineBuildStalled));
            }
            return Ok(());
        };
        self.ticket = None;
        let fresh = match handed {
            Handed::Fresh(fresh) => fresh,
            Handed::InsteadOfRestored(why, fresh) => {
                // Before anything that comes of the fresh one, which can park the rule.
                self.has_no_engine_for_its_state(why);
                fresh
            }
            Handed::Restored(made) => {
                self.has_its_state_in(made);
                return Ok(());
            }
        };
        match fresh {
            Fresh::Engine(made) => {
                self.program.next = Some(*made);
                Ok(())
            }
            Fresh::NoEngine(why) => Err(self.park(Parked::EngineNotBuilt(why))),
            Fresh::Panicked => Err(self.has_panicked(looked)),
        }
    }

    fn due(&self, instant: u64) -> MonotonicTime {
        self.first_due
            .saturating_add(self.rule.grid.instant(instant))
    }

    /// The instant of the program's time that this frame of the current run is.
    const fn program_instant(&self, number: u64) -> u64 {
        self.program.from.saturating_add(number)
    }

    /// Copies the inputs, hears of the losses and checks each input. When all pass, their values are in `self.values`.
    /// Each one is added to `records` before it is checked.
    ///
    /// The copy comes first. Otherwise a loss that is told between the two would not be heard of, while a reading from after
    /// it was in the copy already, and the run from before the loss would go on with that. This way every loss that such a
    /// reading can have come after is heard of, and is held against the whole copy. One that is told later came after all of
    /// the copy, and the next frame hears of it, also when a new run begins in this one.
    ///
    /// # Errors
    ///
    /// Why the frame is refused, when one does not pass.
    fn pass_gate(
        &mut self,
        latest: &LatestValues,
        instant: u64,
        records: &mut Vec<InputRecord>,
    ) -> Result<(), NotEvaluated> {
        let points = self.rule.inputs.iter().map(|input| input.binding.point);
        let readings = latest.read_many(points.collect::<Vec<PointId>>());
        #[cfg(test)]
        self.rule.program.faults.meet(Place::Copy);
        let continuity = &mut self.program.continuity;
        self.listener
            .listen(|cause, input| continuity.report(cause, input));
        records.reserve_exact(readings.len());
        let mut held = None;
        let mut waiting_for = None;
        self.values.clear();
        self.readings.clear();
        let known = self.was_ok.iter_mut().zip(self.listener.lost_at());
        for ((input, (was_ok, lost_at)), reading) in
            self.rule.inputs.iter().zip(known).zip(&readings)
        {
            records.push(input.record(reading));
            #[cfg(test)]
            self.rule.program.faults.meet(Place::Gate);
            let checked = input.check(reading, lost_at);
            let arrival = reading.as_ref().ok().and_then(Reading::arrival);
            self.readings
                .push(arrival.copied().filter(|_| checked.is_ok()));
            match checked {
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
        match (waiting_for, held) {
            (Some(waiting_for), _) => Err(NotEvaluated::NotRunning(NotRunning::Warming {
                waiting_for,
                overdue: self.rule.grid.instant(instant) >= WARMING_LIMIT,
            })),
            (None, Some(held)) => Err(NotEvaluated::InputHeld(held)),
            (None, None) => Ok(()),
        }
    }

    /// Where the frame of `instant` lies in the current run.
    ///
    /// # Errors
    ///
    /// What the frame says when the engine has no place for it. The clock or the first instant of the run is wrong then,
    /// and so is every time that the program would be told, so the instance is parked.
    fn place(&mut self, instant: u64, late_by: Duration) -> Result<Placed, NotEvaluated> {
        let placed = self.find(instant - self.program.first, late_by);
        placed.map_err(|error| self.park(Parked::ClockOutOfRange(error.to_string())))
    }

    /// Asks the engine's cadence where a frame lies that ran `late_by` after instant `number` of its run.
    fn find(&self, number: u64, late_by: Duration) -> Result<Placed, CadenceError> {
        #[cfg(test)]
        self.rule.program.faults.meet(Place::Time);
        self.rule.grid.place(self.program_instant(number), late_by)
    }

    /// The trackers for an engine that has run no frame of the current run.
    fn new_trackers(&self) -> Continuity {
        self.trackers_from(self.program.run.origin, self.program.from)
    }

    /// The same for a run whose first frame is due at `origin` and is the instant `from` of the program's time.
    fn trackers_from(&self, origin: MonotonicTime, from: u64) -> Continuity {
        #[cfg(test)]
        self.rule.program.faults.meet(Place::Tracker);
        let gaps = { self.rule.inputs.iter() }.map(|input| input.longest_silence);
        Continuity::new(self.rule.grid, origin, self.rule.grid.instant(from), gaps)
    }

    /// Runs the program once on `self.values`, in a new run when it cannot go on from its state.
    /// `looked` and `read_at` are from before and after the values were copied, and `late_by` is how long after the
    /// instant the later one was.
    /// `placed` is where that is in the current run, and `judged` what the trackers of that run say of it.
    fn run(
        &mut self,
        instant: u64,
        late_by: Duration,
        mut placed: Placed,
        mut judged: Judged,
        looked: trust::Reading,
        read_at: Moment,
    ) -> Result<Ran, NotEvaluated> {
        let made = match &mut self.program.engine {
            Some(made) => made,
            None => {
                let made;
                (placed, made) = self.begin_run(instant, late_by, read_at)?;
                // It has its place before the trackers judge. A panic in them would drop it while it unwinds.
                let made = self.program.engine.insert(made);
                let continuity = &mut self.program.continuity;
                #[cfg(test)]
                go_back(&self.rule, Place::JudgeTheFirst, continuity, Some(made));
                // Nothing came before this frame in its run, so it only has to be on time.
                let last = made.engine.last_frame_time();
                judged = continuity.judge(&placed, last, &self.readings);
                if let Some(step) = self.listener.unexplained(&judged) {
                    return Err(self.restart(step, read_at)?);
                }
                made
            }
        };

        #[cfg(test)]
        self.rule.program.faults.meet(Place::Frame);
        let ran = made
            .engine
            .execute_slots(&made.slots, placed.seconds, &self.values);
        let accepted = match ran {
            Ok(accepted) => accepted,
            // The engine is as it was, and the tracker finds the instant without a frame. One that has a stored state has
            // had its only try.
            Err(error) => {
                let why = error.to_string();
                if self.has_an_engine_with_its_state() {
                    self.program.lose(RunStart::FrameMissed);
                    self.gives_up_the_state(format!("the engine refused the first: {why}"));
                }
                return Err(NotEvaluated::EngineRefused(why));
            }
        };
        let program = &self.rule.program;
        let count = accepted.output_count();
        let read = outputs::read(&program.outputs, program.fault, count, |slot| {
            accepted.output(slot)
        });
        let read = match read {
            Ok(read) => read,
            // It is refused as the engine's own refusals are. But the engine has gone on, to a state that
            // nobody may go on from.
            Err(misfit) => {
                self.program.lose(RunStart::FrameMissed);
                let why = misfit.to_string();
                self.gives_up_the_state(format!("the answer of the first does not fit: {why}"));
                return Err(NotEvaluated::EngineRefused(why));
            }
        };
        let continuous = judged.continuous;
        made.engine.accepted = Some(Accepted {
            instant,
            engine_time: placed.engine_time,
            looked,
        });
        if let Some(coming_back) = self.coming_back.take() {
            self.program.run.decided = Some(coming_back.decided());
        }
        self.program.continuity.accept();
        self.listener.step_since_frame = false;
        self.program.is_late = !placed.is_on_time();
        Ok(Ran {
            outputs: read.outputs,
            fault: read.fault,
            continuous,
        })
    }

    /// Begins another run in the frame of `instant`. Gives where the frame lies in it, and its engine: the one that is
    /// there already, and otherwise one that is made here.
    ///
    /// # Errors
    ///
    /// What the frame says when the instance is parked over it.
    fn begin_run(
        &mut self,
        instant: u64,
        late_by: Duration,
        read_at: Moment,
    ) -> Result<(Placed, Made), NotEvaluated> {
        let number = self.program.run.number.saturating_add(1);
        self.new_run(number, instant, 0, read_at);
        let placed = self.place(instant, late_by)?;
        let made = match self.program.next.take() {
            Some(made) => made,
            None => self.another_engine()?,
        };
        Ok((placed, made))
    }

    /// Writes down that a run with this number begins in the frame of `instant`, which is the instant `from` of the
    /// program's time.
    fn new_run(&mut self, number: u64, instant: u64, from: u64, read_at: Moment) {
        let origin = self.due(instant);
        let program = &mut self.program;
        program.run = Run {
            number,
            cause: program.begins,
            offset: program.run.offset,
            origin,
            began: read_at,
            decided: None,
        };
        program.first = instant;
        program.from = from;
        program.is_late = false;
        self.program.continuity = self.new_trackers();
    }

    /// Makes an engine that has run no frame, on this thread.
    ///
    /// # Errors
    ///
    /// What the frame says when the instance is parked, because there is none.
    fn another_engine(&mut self) -> Result<Made, NotEvaluated> {
        // What hung the loader would hang this thread, and with it the rules that share it.
        if self.orders.is_marked() {
            return Err(self.park(Parked::EngineBuildStalled));
        }
        match self.rule.program.make() {
            Ok(made) => Ok(made),
            Err(why) => Err(self.park(Parked::EngineNotBuilt(why.to_string()))),
        }
    }
}

/// It is gone from its thread for good. A panic in here counts for nobody any more.
impl Drop for Instance {
    fn drop(&mut self) {
        self.drop_all();
        self.shown.set(InstanceState::Retired);
    }
}

/// For an instance that never hears of a loss.
#[cfg(test)]
fn nobody_tells() -> Losses {
    Losses::new(kelva_base::clock::Clock::system())
}

#[cfg(test)]
impl Instance {
    /// [Starts](Self::start) an instance whose engine is made already, unless that panics.
    pub(crate) fn start_made(rule: BoundRule, equipment: EquipmentId, now: Moment) -> Self {
        let book = OrderBook::default();
        let instance = Self::start(rule, equipment, now, &book, &nobody_tells());
        book.work_off();
        instance
    }

    /// Starts an instance whose first frame is due at `now`, whatever its equipment. The tests of this crate that
    /// need frames at known instants start theirs here. Its engine is made already, as above.
    pub(crate) fn start_due(rule: BoundRule, now: Moment) -> Self {
        let book = OrderBook::default();
        let instance = Self::start_due_in(&book, rule, now);
        book.work_off();
        instance
    }

    /// The same without an engine yet. Its orders are in `book`.
    pub(crate) fn start_due_in(book: &OrderBook, rule: BoundRule, now: Moment) -> Self {
        Self::start_due_told(book, &nobody_tells(), rule, now)
    }

    /// The same for one that hears of `losses`.
    pub(crate) fn start_due_told(
        book: &OrderBook,
        losses: &Losses,
        rule: BoundRule,
        now: Moment,
    ) -> Self {
        let offset = Offset::due_at(now.monotonic(), rule.grid.period());
        let equipment = EquipmentId::mint(std::time::UNIX_EPOCH, [1; 10]).unwrap();
        Self::start_with(rule, equipment, offset, now, book, losses)
    }

    /// Gives the frames of the current run, from the next one on, to `engine` in place of the instance's
    /// own. It stands in for an engine that answers otherwise than the program promises. A run that starts
    /// fresh builds its engine from the program again.
    ///
    /// The tracker compares the engine's last frame with the one that it was told of. So the stand-in runs a
    /// frame at the time of the last one first, on `x`, its one input.
    pub(crate) fn answer_with(&mut self, (engine, slots): (Engine, FrameSlots), x: f64) {
        let looked = self.first_due;
        self.take_what_was_handed_over(looked).unwrap();
        // Before the first frame it is the engine for that one, or the one that waits with a stored state.
        let Running {
            engine: own, next, ..
        } = &mut self.program;
        let waiting = self.coming_back.as_mut().and_then(ComingBack::waiting);
        let own = own.as_mut().or(next.as_mut()).or(waiting).unwrap();
        let last = own.engine.last_frame_time();
        (*own.engine, own.slots) = (engine, slots);
        if let Some(last) = last {
            let x = [oce_api::Value::Real(x)];
            own.engine.execute_slots(&own.slots, last, &x).unwrap();
        }
    }
}

/// Makes time go back here when a test wants that.
#[cfg(test)]
fn go_back(rule: &BoundRule, place: Place, continuity: &mut Continuity, made: Option<&mut Made>) {
    match rule.program.faults.goes_back(place) {
        Some(WentBack::Reading) => continuity.has_seen(LONG_AFTER),
        Some(WentBack::Frame) => {
            let Made { engine, slots } = made.unwrap();
            let values = vec![oce_api::Value::Real(1.0); slots.inputs().len()];
            assert!(engine.execute_slots(slots, LONG_AFTER, &values).is_ok());
        }
        None => {}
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
