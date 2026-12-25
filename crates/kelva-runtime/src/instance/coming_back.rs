//! What an instance has of the state that the stop before it had stored, until its first accepted frame.
//!
//! The [decision](crate::restart) is made anew at each look at the clocks: once at the start, before the engine is ordered,
//! and in each frame, before it copies its inputs and after that. Until a look says no the state waits, first at the loader
//! and then in its engine, which is no engine of a run yet. So a frame in which an input is missing leaves it as it is.
//!
//! The first frame that has every input and an engine ends the wait. It runs on the state, or in a fresh program. When the
//! state fails in it, whether the engine refuses the frame or the instance panics, that is a refusal by the engine.

use std::mem;

use kelva_base::clock::trust::Reading;
use kelva_base::clock::{BootId, Moment, MonotonicTime};
use kelva_base::id::EquipmentId;
use tracing::error;

use super::{Instance, InstanceState};
use crate::binding::BoundRule;
use crate::boundary::drop_inside;
use crate::frame::{NotEvaluated, RunStart};
use crate::gap::{LostTime, WhyUnknown};
use crate::loader::OrderBook;
use crate::losses::Losses;
use crate::offset::Offset;
use crate::restart::{Decided, Decision, NextFrame, decide};
use crate::rule::Made;
use crate::snapshot::{Checked, Found, LastFrame, Refusal};

/// What a start has decided about an instance that has had no accepted frame yet.
pub(super) struct ComingBack {
    /// What the last look said, or what the state failed for since.
    decision: Decision,
    progress: Progress,
}

/// How far it is with the state.
enum Progress {
    /// Each look can change the decision.
    Waits(Offer),
    /// The engine that has the state is that of the run, and it has accepted no frame since.
    Runs,
    /// There is no state any more, and no look changes the decision.
    Settled,
}

/// What there is to hold against the clocks.
struct Offer {
    last: LastFrame,
    /// The run of the boot clock that the instance is in.
    boot: BootId,
    /// The instant of the program's time that comes after its last frame.
    next: u64,
    state: State,
}

/// Where a state is that waits.
enum State {
    /// The loader has it, or the instance has yet to hear what became of it.
    Ordered,
    /// It is in this engine, which has run no frame since.
    There(Box<Made>),
    /// It is gone for good, because of this. That is the decision when a later look finds nothing against the state.
    Gone(Decision),
}

impl ComingBack {
    /// For an instance without a stored state, because of this.
    pub(super) fn with_nothing(rule: &BoundRule, why: Refusal) -> Self {
        let decision = if rule.restart_class.may_go_on() {
            Decision::Refused(why)
        } else {
            Decision::ClassStartsFresh
        };
        Self {
            decision,
            progress: Progress::Settled,
        }
    }

    /// Looks for the first time, at the first instant of the instance, which is `due`. Gives the state too when the first
    /// order has to bring it to the loader. When it does not, it is gone.
    fn with(
        rule: &BoundRule,
        found: Found,
        due: MonotonicTime,
        now: Reading,
        lost: LostTime,
    ) -> (Self, Option<Checked>) {
        let Found { snapshot, boot } = found;
        let snapshot = snapshot.and_then(|snapshot| {
            // No frame that a node captures was told another time than that of an instant.
            let next = rule.grid.after(snapshot.engine_time());
            next.map(|next| (snapshot, next)).ok_or(Refusal::Altered)
        });
        let (snapshot, next) = match snapshot {
            Ok(snapshot) => snapshot,
            Err(why) => return (Self::with_nothing(rule, why), None),
        };
        let mut offer = Offer {
            last: snapshot.last_frame().clone(),
            boot,
            next,
            state: State::Ordered,
        };
        let decision = offer.look(rule, due, now, lost);
        let goes_to_the_loader = matches!(offer.state, State::Ordered);
        let coming_back = Self {
            decision,
            progress: Progress::Waits(offer),
        };
        (coming_back, goes_to_the_loader.then_some(snapshot))
    }

    /// Looks again, in the frame of the instant `due`. It `is_current` when the frame has every input. Then it is the one
    /// that decides, and a clock that is not trusted yet is a no.
    fn look(
        &mut self,
        rule: &BoundRule,
        due: MonotonicTime,
        now: Reading,
        lost: LostTime,
        is_current: bool,
    ) {
        if let Progress::Waits(offer) = &mut self.progress {
            self.decision = offer.look(rule, due, now, lost);
            if is_current && !matches!(self.decision, Decision::Restored { .. }) {
                offer.drop_the_state(self.decision.clone());
            }
        }
    }

    /// Whether the instant `due`, for which it looked last, comes [too soon](crate::restart) for a state that is still
    /// there.
    fn leaves_out(&self, due: MonotonicTime) -> bool {
        // The last look says that only of a state that is still there.
        matches!(self.progress, Progress::Waits(_))
            && matches!(self.decision, Decision::Restored { at, .. } if at != due)
    }

    /// Whether the state is with the loader, as far as anybody has heard.
    const fn waits_for_the_loader(&self) -> bool {
        match &self.progress {
            Progress::Waits(offer) => matches!(offer.state, State::Ordered),
            Progress::Runs | Progress::Settled => false,
        }
    }

    /// The loader has made this engine with the state. It is dropped when the state is not wanted any more.
    fn arrives(&mut self, made: Box<Made>) {
        match &mut self.progress {
            Progress::Waits(Offer { state, .. }) if matches!(state, State::Ordered) => {
                *state = State::There(made);
            }
            _ => drop(drop_inside(made)),
        }
    }

    /// The engine did not take the state at the loader. The gap comes before that, so the looks go on. Gives whether nothing
    /// had been in the way of the state before.
    fn is_refused(&mut self, why: Refusal) -> bool {
        match &mut self.progress {
            Progress::Waits(offer) => offer.drop_the_state(Decision::Refused(why)),
            Progress::Runs | Progress::Settled => false,
        }
    }

    /// Gives the engine that goes on from the state, and the instant of the program's time that this frame is. The frame has
    /// every input, and is the one that it [looked](Self::look) for last. `None` when there is no state any more.
    fn take(&mut self) -> Option<(Made, u64)> {
        let Progress::Waits(offer) = &mut self.progress else {
            return None;
        };
        match mem::replace(&mut offer.state, State::Ordered) {
            State::There(made) => {
                let next = offer.next;
                self.progress = Progress::Runs;
                Some((*made, next))
            }
            before => {
                offer.state = before;
                None
            }
        }
    }

    /// The engine that waits with the state.
    #[cfg(test)]
    pub(super) fn waiting(&mut self) -> Option<&mut Made> {
        match &mut self.progress {
            Progress::Waits(Offer {
                state: State::There(made),
                ..
            }) => Some(made),
            _ => None,
        }
    }

    /// Whether the instance has an engine with the state.
    const fn has_an_engine(&self) -> bool {
        match &self.progress {
            Progress::Waits(offer) => matches!(offer.state, State::There(_)),
            Progress::Runs => true,
            Progress::Settled => false,
        }
    }

    /// The instance cannot go on from the state, because of what happened in this frame. Gives whether there was one. When
    /// a look had ruled it out before, that stays the reason.
    fn fails(&mut self, why: Decision) -> bool {
        let had_one = match &mut self.progress {
            Progress::Waits(offer) => offer.drop_the_state(why.clone()),
            Progress::Runs => true,
            Progress::Settled => false,
        };
        if had_one {
            self.progress = Progress::Settled;
            self.decision = why;
        }
        had_one
    }

    /// What the last look decided, or what the state failed for since.
    pub(super) fn decided(&self) -> Decided {
        (&self.decision).into()
    }
}

impl Offer {
    /// Asks whether the state may go on in the frame of the instant `due`. After a no it is gone, and later looks only say
    /// why there is none: the gap as it is by then, or what the state was lost for.
    fn look(
        &mut self,
        rule: &BoundRule,
        due: MonotonicTime,
        now: Reading,
        lost: LostTime,
    ) -> Decision {
        let next = NextFrame {
            period: rule.grid.period(),
            due,
            boot: &self.boot,
            now,
            lost,
        };
        let decision = decide(rule.restart_class, Ok(&self.last), &next);
        if decision.drops_the_state() {
            self.drop_the_state(decision.clone());
        }
        match &self.state {
            State::Gone(why) if matches!(decision, Decision::Restored { .. }) => why.clone(),
            _ => decision,
        }
    }

    /// Gives whether there was still one.
    fn drop_the_state(&mut self, why: Decision) -> bool {
        let had_one = !matches!(self.state, State::Gone(_));
        if had_one {
            // A panic in here counts for nobody. The engine has had no frame.
            let _ = drop_inside(mem::replace(&mut self.state, State::Gone(why)));
        }
        had_one
    }
}

/// What an instance does about its stored state, at its start and in each step.
impl Instance {
    /// See [`start_from`](Self::start_from).
    pub(super) fn start_with_state(
        rule: BoundRule,
        equipment: EquipmentId,
        offset: Offset,
        found: Found,
        now: Reading,
        book: &OrderBook,
        losses: &Losses,
    ) -> Self {
        let mut instance =
            Self::without_an_order(rule, equipment, offset, now.moment, book, losses);
        let (first_due, lost) = (instance.first_due, instance.listener.lost_time());
        let (coming_back, state) = ComingBack::with(&instance.rule, found, first_due, now, lost);
        instance.coming_back = Some(coming_back);
        instance.ticket = Some(instance.orders.order_with(state));
        instance
    }

    /// What the frame of the instant `due` does before its gate. `now` is its first reading of the clock.
    ///
    /// While the loader has the state, the frame hears it here already, and not only after the gate as any other frame does.
    /// The gate can panic, and a panic does not count towards parking when the instance has an engine with the state. An
    /// engine that was ready before the frame is one that it has. If it heard of that only after the gate, such a panic
    /// would count, and another one within the hour would park the rule.
    ///
    /// # Errors
    ///
    /// What the frame says when no engine comes of the order.
    pub(super) fn looks_for_its_state(
        &mut self,
        due: MonotonicTime,
        now: Reading,
    ) -> Result<(), NotEvaluated> {
        if { self.coming_back.as_ref() }.is_some_and(ComingBack::waits_for_the_loader) {
            self.take_what_was_handed_over(now.moment.monotonic())?;
        }
        // A gap that is too long by now is said before such a panic.
        self.look_at_the_clocks(due, now, false);
        Ok(())
    }

    /// Looks at the clocks again, when a stored state may wait. `now` is a reading of the frame of the instant `due`, which
    /// `is_current` when it has every input.
    pub(super) fn look_at_the_clocks(
        &mut self,
        due: MonotonicTime,
        now: Reading,
        is_current: bool,
    ) {
        if let Some(coming_back) = &mut self.coming_back {
            let lost = self.listener.lost_time();
            coming_back.look(&self.rule, due, now, lost, is_current);
        }
    }

    /// Whether `instant`, for which it looked at the clocks last, is [left out](super#after-a-start-of-the-node). An
    /// instance that has had no frame before starts at the one after it then.
    pub(super) fn leaves_out(&mut self, instant: u64, is_first: bool) -> bool {
        let due = self.due(instant);
        if !{ self.coming_back.as_ref() }.is_some_and(|it| it.leaves_out(due)) {
            return false;
        }
        if is_first {
            // The trackers come first. A panic there has a frame of this instant.
            let first_due = self.due(instant.saturating_add(1));
            self.program.continuity = self.trackers_from(first_due, 0);
            self.program.run.origin = first_due;
            self.first_due = first_due;
            self.last_seen = None;
        }
        self.values.clear();
        if self.ticket.is_none() {
            self.shown.set(InstanceState::Warming);
        }
        true
    }

    /// Begins the run that goes on from the stored state in the frame of `instant`, which has every input. It gives whether
    /// there is one: the last look at the clocks may have ruled the state out.
    pub(super) fn goes_on_from_its_state(
        &mut self,
        instant: u64,
        is_first: bool,
        read_at: Moment,
    ) -> bool {
        let Some((made, from)) = self.coming_back.as_mut().and_then(ComingBack::take) else {
            return false;
        };
        // It has its place before the trackers are made. A panic there would drop it while it unwinds.
        self.program.engine = Some(made);
        let number = self.program.run.number;
        // The first run has frames already when one had to wait for the engine or an input.
        let number = if is_first {
            number
        } else {
            number.saturating_add(1)
        };
        self.program.begins = RunStart::Restored;
        self.new_run(number, instant, from, read_at);
        true
    }

    /// The loader made this engine with the state.
    pub(super) fn has_its_state_in(&mut self, made: Box<Made>) {
        if let Some(coming_back) = &mut self.coming_back {
            coming_back.arrives(made);
        }
    }

    /// The engine did not take the state at the loader, because of this. When the state was given up before, that is told
    /// already.
    pub(super) fn has_no_engine_for_its_state(&mut self, why: Refusal) {
        if { self.coming_back.as_mut() }.is_some_and(|it| it.is_refused(why.clone())) {
            self.tells_of_a_refusal(&why);
        }
    }

    pub(super) fn has_an_engine_with_its_state(&self) -> bool {
        { self.coming_back.as_ref() }.is_some_and(ComingBack::has_an_engine)
    }

    /// Gives up the stored state, when there is one, because of what happened in this frame.
    pub(super) fn gives_up_the_state(&mut self, why: impl Into<String>) {
        let why = Refusal::FailedAfterIt(why.into());
        if { self.coming_back.as_mut() }.is_some_and(|it| it.fails(Decision::Refused(why.clone())))
        {
            self.tells_of_a_refusal(&why);
        }
    }

    /// The same when the frame found a step of the clock that nobody reported.
    pub(super) fn may_have_lost_time(&mut self) {
        if let Some(coming_back) = &mut self.coming_back {
            coming_back.fails(Decision::GapUnknown(WhyUnknown::TimeMayBeLost));
        }
    }

    fn tells_of_a_refusal(&self, why: &Refusal) {
        error!(
            rule = self.rule.id,
            %why,
            "a fault rule does not go on from its stored state"
        );
    }
}
