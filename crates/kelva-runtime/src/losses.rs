//! What was lost and shows in no frame, told to the instances that it concerns.
//!
//! The frames are due on the boot clock, and each one sees what the table of the latest values has. Two losses show in
//! neither. When a virtual machine is paused its boot clock stands still with it, and only the time of day tells of the
//! pause, once it is corrected. And a subscription that lapsed looks like an input that does not change. Whoever finds
//! such a loss tells [`Losses`] of it, and after that:
//!
//! - The next frame of each instance that it concerns is not [continuous](crate::continuity), so the rule starts fresh.
//! - An input that it concerns counts only with a reading that arrived after the loss was told. Until there is one the
//!   gate holds the frame, and says that the input is [stale](crate::frame::HoldCause::Stale).
//!
//! A step of the clock concerns every input of every instance, and a lapse the inputs that read one of its points.
//!
//! # A step that an instance finds itself
//!
//! The boot clock never goes back. When the trackers of an instance find that a time did, nobody knows whether the node is
//! at fault or this one instance. So the first such step in a start of the node is told to every instance, and no later one:
//! a fault in one instance must not start every rule fresh again and again. The instance holds each step that it finds
//! against its own readings. What it told itself is no report to it, and explains no step that it finds after that.
//!
//! # Nobody waits
//!
//! A loss is written down in one place, and nobody is sent a message. It has a number, and an instance knows the number
//! of the newest one that it has heard of. In each frame it compares the two, under a lock that nobody has for longer than
//! it takes to read the clock or to copy a pointer. So whoever tells of a loss waits for no frame, and an instance misses
//! none: not when it is held or waits for its engine, nor when it is between two threads. What is written down does not
//! grow past one loss for each point and one step of the clock. Only the instance that tells of a step can have to wait,
//! once in a start of the node, for whoever tells of a loss at that moment.
//!
//! # No frame passes a loss by
//!
//! A frame takes that lock right after it has copied its inputs, and before it checks one of them. A loss gets its time
//! from the clock under the same lock, and is written down before the lock is given back. So no frame goes on with a
//! reading that is later than a loss of which it has not heard:
//!
//! - When the loss had the lock first, the frame hears of it, and holds it against every reading of the copy.
//! - When the frame had it first, the loss is for the next frame, and this one goes on. Every reading of its copy had its
//!   time from the clock before the frame asked for the lock, so the loss is not earlier than any of them, and a reading
//!   of the very same time is too old.
//!
//! That is why every frame takes the lock, also when nothing was lost. A look at a number beside it would be cheaper, but
//! a reading could be seen before the number of a loss that came before it.
//!
//! The design is the runtime host note, `docs/design/runtime-host.md`, "Late and missed frames" and "Lost time".

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use kelva_base::clock::{Clock, Moment, MonotonicTime};
use kelva_base::id::PointId;

use crate::continuity::{Break, Judged, WentBack};
use crate::gap::LostTime;
#[cfg(test)]
use crate::tests::faults::{Faults, Place};

/// How much further than the boot clock the time of day may go before time counts as lost, and how much less far before the
/// clock counts as [set back](crate::gap::Mark::saved_at). It becomes a setting of the site with AIO-405.
pub(crate) const LARGEST_STEP: Duration = Duration::from_secs(2);

/// Where a loss is told, for every instance that was [started](crate::instance::Instance::start) with it.
///
/// Clone it freely: every clone tells the same instances, from any thread. It keeps neither an instance nor a scan
/// thread, and when they are gone a call does nothing.
#[derive(Clone, Debug)]
pub struct Losses(Arc<Shared>);

#[derive(Debug)]
struct Shared {
    clock: Clock,
    /// Whoever has this lock copies one pointer, or reads the clock and swaps one, and does nothing else.
    told: Mutex<Arc<Told>>,
    /// Whoever tells has this through the whole change. Otherwise two could start from the same list, and one of their
    /// losses would be gone. It is always taken before `told`. No frame takes it but the one that tells of the step that
    /// it found, which is one in a start of the node.
    telling: Mutex<()>,
    /// Whether an instance has told of a step that it found itself, or is about to.
    one_was_found: AtomicBool,
    #[cfg(test)]
    faults: Faults,
}

/// All that an instance has to know of the losses up to now. It is replaced whole and never changed.
#[derive(Clone, Debug, Default)]
struct Told {
    /// The number of the newest loss of all. The first is 1.
    newest: u64,
    /// The last step of the clock.
    step: Option<Loss>,
    /// The last lapse of each point that had one.
    lapses: BTreeMap<PointId, Loss>,
}

#[derive(Clone, Debug)]
struct Loss {
    number: u64,
    /// When it was told, on the boot clock. A reading that arrived later is from after it. The points that were told of
    /// together share it. It is filled in before anybody can find the loss.
    at: Arc<OnceLock<MonotonicTime>>,
}

impl Loss {
    /// No reading would be from after a loss without a time.
    fn at(&self) -> MonotonicTime {
        let never = MonotonicTime::from_origin(Duration::MAX);
        self.at.get().copied().unwrap_or(never)
    }
}

impl Losses {
    /// `clock` is the one that the samples of the table have their time of arrival from.
    #[must_use]
    pub fn new(clock: Clock) -> Self {
        Self(Arc::new(Shared {
            clock,
            told: Mutex::default(),
            telling: Mutex::default(),
            one_was_found: AtomicBool::new(false),
            #[cfg(test)]
            faults: Faults::default(),
        }))
    }

    /// The clock was read twice in the same start of the machine, and in between somebody set the time of day.
    ///
    /// When that went forward by more than 2 seconds further than the boot clock did, the boot clock may have stood
    /// still for as long, and every instance is told. Nothing is done for a shorter step, or for one back: the frames are
    /// due on the boot clock, which nobody sets. When `after` is the earlier reading of the two nobody knows what
    /// happened, and that counts as a loss.
    ///
    /// The two readings only say how far the clock went. The loss gets its time when it is told, so call this as soon as
    /// the step is found: what arrives in between counts as too old.
    ///
    /// It waits for no frame.
    pub fn clock_stepped(&self, before: Moment, after: Moment) {
        let passed = { after.monotonic() }.checked_duration_since(before.monotonic());
        let furthest = passed.map(|passed| passed.saturating_add(LARGEST_STEP));
        let furthest = furthest.and_then(|furthest| before.civil().checked_add(furthest));
        if furthest.is_none_or(|furthest| after.civil() > furthest) {
            self.tell(|told, loss| told.step = Some(loss));
        }
    }

    /// The subscriptions to these points lapsed, so changes of their values may be lost. The instances that read one of
    /// them are told, and no other. Give all that lapsed together at once.
    ///
    /// It waits for no frame.
    pub fn lapsed(&self, points: impl IntoIterator<Item = PointId>) {
        let points: Vec<_> = points.into_iter().collect();
        self.tell(|told, loss| {
            let lapses = points.into_iter().map(|it| (it, loss.clone()));
            told.lapses.extend(lapses);
        });
    }

    /// Tells of a step that an instance found itself, when it is the first in this start of the node, and gives its number.
    fn found_by_an_instance(&self) -> Option<u64> {
        // Of two at the same moment one swaps first. What is told is passed on under the lock.
        let is_later = self.0.one_was_found.swap(true, Ordering::Relaxed);
        (!is_later).then(|| self.tell(|told, loss| told.step = Some(loss)))
    }

    /// Writes down one loss more, as `write` says, and gives its number. Everything that takes longer than to read the clock
    /// and to swap a pointer happens beside the lock that the frames take.
    fn tell(&self, write: impl FnOnce(&mut Told, Loss)) -> u64 {
        let shared = &*self.0;
        let _telling = lock(&shared.telling);
        let before = Arc::clone(&lock(&shared.told));
        let mut now = Told::clone(&before);
        now.newest += 1;
        let number = now.newest;
        let at = Arc::default();
        let loss = Loss {
            number,
            at: Arc::clone(&at),
        };
        write(&mut now, loss);
        let now = Arc::new(now);
        #[cfg(test)]
        shared.faults.meet(Place::Write);

        let mut told = lock(&shared.told);
        #[cfg(test)]
        shared.faults.meet(Place::Clock);
        // It has none yet, so this cannot fail.
        let _ = at.set(shared.clock.now().monotonic());
        #[cfg(test)]
        shared.faults.meet(Place::Swap);
        // The old one is not freed here, because `before` has it too.
        *told = now;
        number
    }

    /// How many losses were told of.
    #[cfg(test)]
    pub(crate) fn count(&self) -> u64 {
        lock(&self.0.told).newest
    }

    /// Where a test can hold whoever tells of a loss.
    #[cfg(test)]
    pub(crate) fn faults(&self) -> &Faults {
        &self.0.faults
    }
}

/// Nothing is changed in steps under these locks, so what they hold is whole after a panic too.
fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What one instance has heard of the losses. A panic of the instance changes nothing here.
#[derive(Debug)]
pub(crate) struct Listener {
    losses: Losses,
    /// The number of the newest loss that it knows of.
    heard: u64,
    /// The number of the step that it told of itself, if it did.
    own: Option<u64>,
    /// Whether it has heard of a step since the last accepted frame of the instance, which sets this back. Until then such
    /// a report explains a step that a tracker gives.
    pub(crate) step_since_frame: bool,
    /// In the order of the rule's inputs.
    inputs: Vec<Input>,
}

#[derive(Debug)]
struct Input {
    point: PointId,
    /// When the last loss that concerns it was told.
    lost_at: Option<MonotonicTime>,
}

impl Listener {
    /// The listener of an instance that starts now, with the points of its inputs in the order of the rule.
    ///
    /// No loss from before is why a run of it begins, because it had nothing then that could be lost. A reading from
    /// before one counts for it as little as for any other.
    pub(crate) fn new(losses: &Losses, points: impl Iterator<Item = PointId>) -> Self {
        let lost_at = None;
        let mut listener = Self {
            losses: losses.clone(),
            heard: 0,
            own: None,
            step_since_frame: false,
            inputs: points.map(|point| Input { point, lost_at }).collect(),
        };
        listener.listen(|_, _| {});
        listener.step_since_frame = false;
        listener
    }

    /// Takes what was told since the last time. Each loss that concerns the instance goes to `report`, with the place of
    /// the input that it concerns, or `None` when it concerns every one. Several of a kind are one by then.
    pub(crate) fn listen(&mut self, mut report: impl FnMut(Break, Option<usize>)) {
        // The lock is given back before anything else happens.
        let told = {
            let told = lock(&self.losses.0.told);
            if told.newest == self.heard {
                return;
            }
            Arc::clone(&told)
        };
        let is_new = |loss: Option<&Loss>| loss.is_some_and(|loss| loss.number > self.heard);
        for (at, input) in self.inputs.iter_mut().enumerate() {
            let lapse = told.lapses.get(&input.point);
            let concern = told.step.iter().chain(lapse);
            // A step that the instance found itself is in none of them, and can be the later one.
            input.lost_at = input.lost_at.max(concern.map(Loss::at).max());
            if is_new(lapse) {
                report(Break::LapsedSubscription, Some(at));
            }
        }
        let step = told.step.as_ref();
        if is_new(step) && step.map(|step| step.number) != self.own {
            self.step_since_frame = true;
            report(Break::ClockStep, None);
        }
        // It comes last. After a panic before it the next frame hears all of it again.
        self.heard = told.newest;
    }

    /// Whether a loss that concerns the instance was told since the last time that it [listened](Self::listen). It takes
    /// nothing. A step that the instance told of itself is one too: its engine was gone by then.
    pub(crate) fn has_more_to_hear(&self) -> bool {
        let told = Arc::clone(&lock(&self.losses.0.told));
        let points = self.inputs.iter().map(|input| &input.point);
        let lapses = points.filter_map(|point| told.lapses.get(point));
        { told.step.iter().chain(lapses) }.any(|loss| loss.number > self.heard)
    }

    /// What was lost in this start of the node, as far as anybody has told, before the instance began too. Nobody says how
    /// much a step was that may have been a loss, only that it was more than [`LARGEST_STEP`]. So none is confirmed.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "an instance asks this with the next part of AIO-685"
        )
    )]
    pub(crate) fn lost_time(&self) -> LostTime {
        let has_stepped = lock(&self.losses.0.told).step.is_some();
        LostTime {
            confirmed: Duration::ZERO,
            possible: if has_stepped {
                LARGEST_STEP
            } else {
                Duration::ZERO
            },
        }
    }

    /// The step that a tracker found, when no report explains it.
    pub(crate) fn unexplained(&self, judged: &Judged) -> Option<WentBack> {
        let is_explained = |step| step == WentBack::Reading && self.step_since_frame;
        judged.went_back.filter(|step| !is_explained(*step))
    }

    /// The instance found a step that no report explains. No reading that arrived up to `at` counts any more.
    pub(crate) fn found_a_step(&mut self, at: MonotonicTime) {
        for input in &mut self.inputs {
            input.lost_at = input.lost_at.max(Some(at));
        }
    }

    /// Tells the others of the step that the instance found, when it is the first in this start of the node.
    pub(crate) fn tell_of_the_step(&mut self) {
        self.own = self.losses.found_by_an_instance().or(self.own);
    }

    /// For each input when the last loss that concerns it was told, if there was one.
    pub(crate) fn lost_at(&self) -> impl Iterator<Item = Option<MonotonicTime>> {
        self.inputs.iter().map(|input| input.lost_at)
    }
}

#[cfg(test)]
mod tests;
