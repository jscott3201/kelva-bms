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
//! # Nobody waits
//!
//! A loss is written down in one place, and nobody is sent a message. It has a number, and an instance knows the number
//! of the newest one that it has heard of. In each frame it compares the two, which takes one atomic read when nothing was
//! lost. So whoever tells of a loss waits for no frame, and an instance misses none: not when it is held or waits for its
//! engine, nor when it is between two threads. What is written down does not grow past one loss for each point and one
//! step of the clock.
//!
//! A frame compares them right after it has copied its inputs, and before it checks one of them. So a loss that is told
//! before that is held against every reading of the copy. One that is told later is for the next frame, and the one that is
//! under way goes on: all that it has copied came before the loss was told.
//!
//! The design is the runtime host note, `docs/design/runtime-host.md`, "Late and missed frames" and "Lost time".

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kelva_base::clock::{Clock, Moment, MonotonicTime};
use kelva_base::id::PointId;

use crate::continuity::Break;

/// How much further than the boot clock the time of day may go before time counts as lost. It becomes a setting of the
/// site with AIO-405.
const LARGEST_STEP: Duration = Duration::from_secs(2);

/// Where a loss is told, for every instance that was [started](crate::instance::Instance::start) with it.
///
/// Clone it freely: every clone tells the same instances, from any thread. It keeps neither an instance nor a scan
/// thread, and when they are gone a call does nothing.
#[derive(Clone, Debug)]
pub struct Losses(Arc<Shared>);

#[derive(Debug)]
struct Shared {
    clock: Clock,
    /// The number of the newest loss. It is raised when that one can be found in `told`.
    newest: AtomicU64,
    /// Whoever has this lock copies one pointer or swaps one, and does nothing else.
    told: Mutex<Arc<Told>>,
    /// Whoever tells has this through the whole change. No instance takes it.
    telling: Mutex<()>,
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

#[derive(Clone, Copy, Debug)]
struct Loss {
    number: u64,
    /// When it was told, on the boot clock. A reading that arrived later is from after it.
    at: MonotonicTime,
}

impl Losses {
    /// `clock` is the one that the samples of the table have their time of arrival from.
    #[must_use]
    pub fn new(clock: Clock) -> Self {
        Self(Arc::new(Shared {
            clock,
            newest: AtomicU64::new(0),
            told: Mutex::default(),
            telling: Mutex::default(),
        }))
    }

    /// The clock was read twice in the same start of the machine, and in between somebody set the time of day.
    ///
    /// When that went forward by more than 2 seconds further than the boot clock did, the boot clock may have stood
    /// still for as long, and every instance is told. Nothing is done for a shorter step, or for one back: the frames are
    /// due on the boot clock, which nobody sets. When `after` is the earlier reading of the two nobody knows what
    /// happened, and that counts as a loss.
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
            told.lapses.extend(points.into_iter().map(|it| (it, loss)));
        });
    }

    /// Writes down one loss more, as `write` says. Everything that takes longer than a copy of a pointer happens beside
    /// the lock that the instances take.
    fn tell(&self, write: impl FnOnce(&mut Told, Loss)) {
        let Shared {
            clock,
            newest,
            told,
            telling,
        } = &*self.0;
        let _telling = lock(telling);
        let before = Arc::clone(&lock(told));
        let mut now = Told::clone(&before);
        now.newest += 1;
        let loss = Loss {
            number: now.newest,
            at: clock.now().monotonic(),
        };
        write(&mut now, loss);
        // The old one is not freed under the lock, because `before` has it too.
        let now = Arc::new(now);
        *lock(told) = now;
        newest.store(loss.number, Ordering::Release);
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
            inputs: points.map(|point| Input { point, lost_at }).collect(),
        };
        listener.listen(|_, _| {});
        listener
    }

    /// Takes what was told since the last time. Each loss that concerns the instance goes to `report`, with the place of
    /// the input that it concerns, or `None` when it concerns every one. Several of a kind are one by then.
    pub(crate) fn listen(&mut self, mut report: impl FnMut(Break, Option<usize>)) {
        if self.losses.0.newest.load(Ordering::Acquire) == self.heard {
            return;
        }
        let told = Arc::clone(&lock(&self.losses.0.told));
        let is_new = |loss: Option<&Loss>| loss.is_some_and(|loss| loss.number > self.heard);
        for (at, input) in self.inputs.iter_mut().enumerate() {
            let lapse = told.lapses.get(&input.point);
            let concern = told.step.iter().chain(lapse);
            input.lost_at = concern.map(|loss| loss.at).max();
            if is_new(lapse) {
                report(Break::LapsedSubscription, Some(at));
            }
        }
        if is_new(told.step.as_ref()) {
            report(Break::ClockStep, None);
        }
        // It comes last. After a panic before it the next frame hears all of it again.
        self.heard = told.newest;
    }

    /// For each input when the last loss that concerns it was told, if there was one.
    pub(crate) fn lost_at(&self) -> impl Iterator<Item = Option<MonotonicTime>> {
        self.inputs.iter().map(|input| input.lost_at)
    }
}

#[cfg(test)]
mod tests;
