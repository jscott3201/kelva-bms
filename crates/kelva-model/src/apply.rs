//! Giving a published site revision to the running node, and knowing which part of the node runs which.
//!
//! An [`Applier`] gives the newest revision to every [subsystem](Subsystem), and each [takes](Subsystem::apply) it at a
//! boundary of its own. A [publish](crate::publish) does not wait for any of that: it is stored, and the applier hears of it.
//!
//! # While the node runs
//!
//! Each subsystem is given a revision on a thread of its own, and there is one of those at most for as long as it hangs.
//! What is published meanwhile only takes the place of what it is given next, so it leaves out those between.
//!
//! One that does not take a revision has a [gap](Gap). It stays on the one that it ran, and the others go on. It is given
//! the head again with the next publish, at the next start and when [somebody asks for it](Applier::offer_again), and never
//! by itself: nothing here runs in circles for a cause that only a person can put right. One that has said nothing
//! [60 s](LONGEST_SILENCE) after a publish has a gap as well. What it says later still counts.
//!
//! A gap is one line at WARN in the log, and a taken revision one at INFO. The reason that a subsystem has given is not in
//! them, because it can repeat what a device or a person wrote. [`Applier::applied`] has it.
//!
//! # At a start
//!
//! No subsystem runs anything then. Each is given the head first, and one that cannot take it the revision that it ran
//! before the start. That could give back what somebody has taken away, so one that decides who may do what
//! [never goes back](Subsystem::may_go_back): it stays without a revision and gives nobody anything. A publish that was
//! stored and not applied when the node stopped is finished by that, with nothing else to do.
//!
//! While the head is a revision that the settings file of the node has made, the start is refused instead. Whoever edits
//! that file is at the box.
//!
//! # What is stored
//!
//! The [table](SHAPE) has a row for each subsystem. It says that one runs a revision only after the subsystem has said so.
//! So a row can be behind what is so, after a crash or while the disk is full, and never ahead of it. A start first notes
//! that nothing runs, and which revision each one can go back to. That stays until it has taken one.
//!
//! [Subsystem]: crate::publish::Subsystem
//! [`Applier`]: Applier

mod part;
mod table;
mod told;

use std::error::Error;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, SystemTime};

use kelva_base::clock::{Clock, Moment, MonotonicTime};
use kelva_base::store::{ChangeError, Shape, Store, StoreError, Writer};
use tracing::warn;

use self::part::Part;
pub use self::table::SHAPE;
pub(crate) use self::told::Told;
use self::told::{Answered, News};
use crate::publish::{Asked, LOOK_AGAIN, Publisher, Starts, cleaned, start};
use crate::revision::{self, Revision, Unreadable};

/// How long a subsystem may say nothing after a publish. Then it has a gap.
pub const LONGEST_SILENCE: Duration = Duration::from_secs(60);

/// When the node tries again what the store or the system has refused it.
const TRY_AGAIN: Duration = Duration::from_secs(10);

/// When it looks again whether a subsystem has answered a plan that keeps it from taking a revision.
const PREPARES: Duration = Duration::from_secs(1);

/// The tables that an applier uses.
const SHAPES: [Shape; 3] = [revision::SHAPES[0], revision::SHAPES[1], SHAPE];

/// What a subsystem runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    /// Its [name](Subsystem::name).
    pub subsystem: &'static str,
    /// The number of the revision that it has said it runs. `None` when it runs none.
    pub runs: Option<u64>,
    /// Since when that is so, by the wall clock. It is there to be shown, and nothing is worked out from it.
    pub since: SystemTime,
    /// The newest revision that it did not take. `None` when it runs that one or a later one by now, or when it still has
    /// time to say so.
    pub gap: Option<Gap>,
}

/// That a subsystem did not take a revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    /// The number of the revision.
    pub revision: u64,
    /// Why.
    pub why: NotTaken,
}

/// Why a subsystem did not take a revision. Its debug form does not show the reason that the subsystem gave.
#[derive(Clone, PartialEq, Eq)]
pub enum NotTaken {
    /// It cannot, and this is why: one line, with every character that cannot be seen spelled out.
    Refused(String),
    /// It has said nothing for [`LONGEST_SILENCE`].
    NoAnswer,
    /// It has panicked.
    Failed,
    /// The node could not give it the revision: it cannot be read, or there was no thread to give it on.
    NotOffered,
}

impl NotTaken {
    /// Its one spelling in the store, the log and the API.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Refused(_) => "refused",
            Self::NoAnswer => "no_answer",
            Self::Failed => "failed",
            Self::NotOffered => "not_offered",
        }
    }
}

/// Without the reason, which can repeat what a device or a person wrote, because this goes into the log.
impl fmt::Debug for NotTaken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl fmt::Display for NotTaken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Refused(reason) => reason,
            Self::NoAnswer => "it has not said that it runs it",
            Self::Failed => "it has failed while it took it",
            Self::NotOffered => "the node could not give it to it",
        })
    }
}

/// Who has made the head that a start finds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadBy {
    /// Somebody who published a draft.
    ADraft,
    /// The start itself, from the settings file of the node.
    TheSettingsFile,
}

/// Why a start could not give the head to the subsystems.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotStarted {
    /// The publisher has no subsystem to give it to.
    NothingRuns,
    /// The store refuses to note what is run. The same start can be tried again.
    Store(StoreError),
    /// The head cannot be read. No older one is given in its place: that one may allow what the head no longer does.
    Unreadable(Unreadable),
    /// The settings file of the node has made the head, and not every subsystem runs it. This is what each of them does.
    NotTaken(Vec<Applied>),
}

impl From<StoreError> for NotStarted {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<Unreadable> for NotStarted {
    fn from(error: Unreadable) -> Self {
        Self::Unreadable(error)
    }
}

impl fmt::Display for NotStarted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NothingRuns => f.write_str("there is no subsystem to take a site revision"),
            Self::Store(error) => write!(f, "what the subsystems run cannot be stored: {error}"),
            Self::Unreadable(error) => write!(f, "the site revision cannot be read: {error}"),
            Self::NotTaken(all) => {
                f.write_str("the node cannot run what its settings file says:")?;
                let mut gaps = all.iter().filter_map(|it| Some((it, it.gap.as_ref()?)));
                gaps.try_for_each(|(it, gap)| write!(f, "\n  {}: {}", it.subsystem, gap.why))
            }
        }
    }
}

impl Error for NotStarted {}

/// Gives every subsystem the newest revision, and knows what each of them runs. A node has one of these.
///
/// It has no thread of its own that goes around: somebody calls [`step`](Self::step), as soon as it says and whenever it has
/// [heard](Self::wait) something. Everything can be called from any thread.
pub struct Applier {
    these: Arc<[Asked]>,
    told: Arc<Told>,
    clock: Clock,
    work: Mutex<Work>,
    /// What the last step has left, for whoever reads it while another is at work.
    applied: Mutex<Vec<Applied>>,
}

/// What only a step uses.
struct Work {
    store: Writer,
    /// The number of the newest revision that was heard of.
    head: Option<u64>,
    /// When something was published of which nobody knows whether it is stored.
    unsure_since: Option<MonotonicTime>,
    /// In the order of the subsystems.
    parts: Vec<Part>,
    /// The revisions that somebody may still have in memory.
    given: Vec<Weak<Revision>>,
    /// No revision is read and no thread started before that.
    gives_from: Option<MonotonicTime>,
    /// No row is written before that.
    stores_from: Option<MonotonicTime>,
    start_one: Starts,
}

impl Applier {
    /// Gives the head to the subsystems of `publisher` and waits until each has taken it, or one from before, or has a gap.
    /// That takes [`LONGEST_SILENCE`] at most, and as long again for one that goes back. After that the applier hears of
    /// each publish of this publisher.
    ///
    /// It has a writer of its own in `store`, which is that of the publisher. Nothing else runs an applier on it. When
    /// nothing was published yet there is nothing to give.
    ///
    /// # Errors
    ///
    /// [`NotStarted`]. What a subsystem has taken it still runs then, but the node is not to start.
    pub fn start(
        publisher: &Publisher,
        store: &Store,
        head_by: HeadBy,
    ) -> Result<Self, NotStarted> {
        let these = publisher.subsystems.clone();
        let these = these.ok_or(NotStarted::NothingRuns)?;
        let mut store = store.writer(&SHAPES)?;
        let head = store.read(revision::head)?.map(Arc::new);
        let now = publisher.clock.now();
        let parts = store.change(|change| nothing_runs(change, &these, head_by, now));
        let parts = parts.map_err(|error| match error {
            ChangeError::NotStored(why) | ChangeError::NotKnown(why) => why,
        })?;
        Self::with(publisher, these, store, parts).gives_the_head(head, head_by, now)
    }

    fn with(publisher: &Publisher, these: Arc<[Asked]>, store: Writer, parts: Vec<Part>) -> Self {
        let work = Work {
            store,
            head: None,
            unsure_since: None,
            parts,
            given: Vec::new(),
            gives_from: None,
            stores_from: None,
            start_one: start,
        };
        Self {
            applied: Mutex::new(work.applied()),
            these,
            told: Arc::clone(&publisher.told),
            clock: publisher.clock.clone(),
            work: Mutex::new(work),
        }
    }

    /// The first steps, until every subsystem has said something or had its time.
    fn gives_the_head(
        self,
        head: Option<Arc<Revision>>,
        head_by: HeadBy,
        now: Moment,
    ) -> Result<Self, NotStarted> {
        if let Some(head) = &head {
            let mut work = lock(&self.work);
            work.given.push(Arc::downgrade(head));
            work.is_published(head.digests.revision(), now.monotonic());
        }
        self.step();
        // Only those who take it have it in memory from here on.
        drop(head);
        while !self.has_settled() {
            self.wait(LOOK_AGAIN);
            self.step();
        }
        let applied = self.applied();
        if head_by == HeadBy::TheSettingsFile && applied.iter().any(|it| it.gap.is_some()) {
            return Err(NotStarted::NotTaken(applied));
        }
        Ok(self)
    }

    fn has_settled(&self) -> bool {
        let now = self.clock.now().monotonic();
        lock(&self.work).parts.iter().all(|it| it.has_settled(now))
    }

    /// Does what is due: it takes what the subsystems have said, gives them what was published, notes the gaps and stores
    /// what has changed. It waits for no subsystem.
    ///
    /// It says when it is to be called again at the latest, with nothing for "not before something is
    /// [heard](Self::wait)".
    pub fn step(&self) -> Option<Duration> {
        let mut work = lock(&self.work);
        let now = self.clock.now();
        work.hears(self.told.take(), now);
        work.looks_for_the_head(now.monotonic());
        work.gives(&self.these, &self.told, now.monotonic());
        for (part, asked) in work.parts.iter_mut().zip(&*self.these) {
            part.is_due(now.monotonic(), asked.is_thinking());
        }
        *lock(&self.applied) = work.applied();
        work.stores(now.monotonic());
        work.next(&self.these, now.monotonic())
    }

    /// Waits until a subsystem has said something, something was published or somebody has asked, or until `most` is over.
    pub fn wait(&self, most: Duration) {
        self.told.wait(most);
    }

    /// What each subsystem runs, as the last [step](Self::step) has left it.
    #[must_use]
    pub fn applied(&self) -> Vec<Applied> {
        lock(&self.applied).clone()
    }

    /// Gives the head once more to every subsystem that does not run it, with the next [step](Self::step). For a person who
    /// has put the cause of a gap right. One that still hangs is given it when it has answered.
    pub fn offer_again(&self) {
        self.told.asked_again();
    }
}

/// A lock. A panic of whoever had it has left everything as good as before: each value in it is right by itself.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Notes at a start that no subsystem runs anything, and what each can go back to. The rows of those that are no more go.
fn nothing_runs(
    change: &rusqlite::Transaction<'_>,
    these: &[Asked],
    head_by: HeadBy,
    now: Moment,
) -> Result<Vec<Part>, StoreError> {
    let before = table::ran_last(change)?;
    table::clear(change)?;
    let mut parts = Vec::with_capacity(these.len());
    for Asked { subsystem, .. } in these {
        let mut ran = before.iter().filter(|(name, _)| name == subsystem.name());
        let ran = ran.find_map(|(_, revision)| *revision);
        let ran = ran.filter(|_| subsystem.may_go_back());
        let part = Part::new(subsystem.name(), ran, head_by == HeadBy::ADraft, now);
        table::put(change, &part.applied, part.goes_back_to)?;
        parts.push(part);
    }
    Ok(parts)
}

impl Work {
    fn applied(&self) -> Vec<Applied> {
        self.parts.iter().map(|it| it.applied.clone()).collect()
    }

    /// What was told since the last step.
    fn hears(&mut self, news: News, now: Moment) {
        for Answered {
            at,
            revision,
            answer,
        } in news.answers
        {
            if let Some(part) = self.parts.get_mut(at) {
                part.has_answered(revision, answer, now);
            }
        }
        if let Some(published) = news.published {
            // It is not to wait for what could not be read or stored before.
            (self.gives_from, self.stores_from) = (None, None);
            if published.is_unsure {
                self.unsure_since.get_or_insert(published.since);
            }
            if let Some(revision) = published.revision {
                self.is_published(revision, published.since);
            }
        }
        if let Some(head) = self.head.filter(|_| news.asked_again) {
            self.gives_from = None;
            let parts = self.parts.iter_mut();
            parts.for_each(|it| it.is_to_take(head, now.monotonic()));
        }
    }

    fn is_published(&mut self, revision: u64, since: MonotonicTime) {
        if self.head < Some(revision) {
            self.head = Some(revision);
            let parts = self.parts.iter_mut();
            parts.for_each(|it| it.is_to_take(revision, since));
        }
    }

    /// Looks whether there is a new head, when a publish has ended and nobody knows how.
    fn looks_for_the_head(&mut self, now: MonotonicTime) {
        let Some(since) = self.unsure_since.filter(|_| is_time(self.gives_from, now)) else {
            return;
        };
        match self.store.read(revision::head_record) {
            Ok(head) => {
                self.unsure_since = None;
                if let Some(head) = head {
                    self.is_published(head.digests.revision(), since);
                }
            }
            Err(error) => {
                if self.gives_from.is_none() {
                    warn!(%error, "the newest site revision cannot be looked up");
                }
                self.gives_from = Some(now.saturating_add(TRY_AGAIN));
            }
        }
    }

    /// Gives a revision to each subsystem that is to take one and is not at work on another.
    fn gives(&mut self, these: &[Asked], told: &Arc<Told>, now: MonotonicTime) {
        if !is_time(self.gives_from, now) {
            return;
        }
        let is_first = self.gives_from.take().is_none();
        // Each of them only until everybody has it who is to take it.
        let mut read: Vec<Arc<Revision>> = Vec::new();
        for (at, asked) in these.iter().enumerate() {
            let Some(number) = self.parts[at].next().filter(|_| !asked.is_thinking()) else {
                continue;
            };
            let revision = match self.read(number) {
                Ok(revision) => revision,
                Err(Unreadable::Store(error)) => {
                    if is_first {
                        warn!(revision = number, %error, "a site revision cannot be read");
                    }
                    self.gives_from = Some(now.saturating_add(TRY_AGAIN));
                    return;
                }
                // That does not pass by itself.
                Err(error) => {
                    warn!(revision = number, %error, "a site revision cannot be read");
                    self.parts[at].cannot_be_given();
                    continue;
                }
            };
            read.push(Arc::clone(&revision));
            if give(at, asked, revision, told, self.start_one) {
                self.parts[at].is_given();
            } else if !asked.is_thinking() {
                self.gives_from = Some(now.saturating_add(TRY_AGAIN));
                return;
            }
        }
    }

    /// The revision with this number. What of it is still in memory is not read again.
    fn read(&mut self, number: u64) -> Result<Arc<Revision>, Unreadable> {
        self.given.retain(|it| it.strong_count() > 0);
        let there: Vec<_> = self.given.iter().filter_map(Weak::upgrade).collect();
        if let Some(it) = there.iter().find(|it| it.digests.revision() == number) {
            return Ok(Arc::clone(it));
        }
        let read = |moment: &rusqlite::Transaction<'_>| {
            revision::read_beside(moment, number, &there).map(Arc::new)
        };
        let revision = self.store.read(read)?;
        self.given.push(Arc::downgrade(&revision));
        Ok(revision)
    }

    /// Writes the rows that are not as they should be.
    fn stores(&mut self, now: MonotonicTime) {
        let is_open = self.parts.iter().any(|it| !it.is_stored);
        if !is_open || !is_time(self.stores_from, now) {
            return;
        }
        let parts = &self.parts;
        let stored = self.store.change(|change| {
            let mut open = parts.iter().filter(|it| !it.is_stored);
            open.try_for_each(|it| table::put(change, &it.applied, it.goes_back_to))
        });
        match stored {
            Ok(()) => {
                self.stores_from = None;
                self.parts.iter_mut().for_each(|it| it.is_stored = true);
            }
            // The same rows can be written twice, so it is no matter when nobody knows.
            Err(ChangeError::NotStored(error) | ChangeError::NotKnown(error)) => {
                if self.stores_from.is_none() {
                    warn!(%error, "what the subsystems run cannot be stored");
                }
                self.stores_from = Some(now.saturating_add(TRY_AGAIN));
            }
        }
    }

    /// When there is something to do again.
    fn next(&self, these: &[Asked], now: MonotonicTime) -> Option<Duration> {
        let is_open =
            self.unsure_since.is_some() || self.parts.iter().any(|it| it.next().is_some());
        let prepares = self.parts.iter().zip(these);
        let prepares =
            prepares.filter(|(part, asked)| part.next().is_some() && asked.is_thinking());
        let prepares = prepares.map(|_| now.saturating_add(PREPARES));
        let gives = self.gives_from.filter(|_| is_open);
        let stores = self.stores_from;
        let gaps = self.parts.iter().filter_map(Part::has_a_gap_at);
        let all = prepares.chain(gives).chain(stores).chain(gaps);
        let first = all.min()?;
        Some(first.checked_duration_since(now).unwrap_or_default())
    }
}

/// Whether what waits until `from` is to be done.
fn is_time(from: Option<MonotonicTime>, now: MonotonicTime) -> bool {
    from.is_none_or(|from| from <= now)
}

/// Gives `revision` to the subsystem on a thread of its own, which tells what it says. False when there is no thread.
fn give(
    at: usize,
    asked: &Asked,
    revision: Arc<Revision>,
    told: &Arc<Told>,
    start_one: Starts,
) -> bool {
    if asked.is_thinking.swap(true, Ordering::AcqRel) {
        return false;
    }
    let name = format!("apply-{}", asked.subsystem.name());
    let (subsystem, still) = (Arc::clone(&asked.subsystem), Arc::clone(&asked.is_thinking));
    let told = Arc::clone(told);
    let takes = move || {
        let number = revision.digests.revision();
        let answer = match catch_unwind(AssertUnwindSafe(|| subsystem.apply(&revision))) {
            Ok(answer) => answer.map_err(|reason| NotTaken::Refused(cleaned(&reason))),
            Err(_) => Err(NotTaken::Failed),
        };
        drop(revision);
        still.store(false, Ordering::Release);
        told.answered(Answered {
            at,
            revision: number,
            answer,
        });
    };
    let has_started = start_one(name, Box::new(takes));
    if !has_started {
        asked.is_thinking.store(false, Ordering::Release);
    }
    has_started
}

#[cfg(test)]
mod tests;
