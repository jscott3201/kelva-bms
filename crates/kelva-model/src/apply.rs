//! Giving a published site revision to the running node, and knowing which part of the node runs which.
//!
//! An [`Applier`] gives the newest revision to every [subsystem](crate::publish::Subsystem), and each
//! [takes](crate::publish::Subsystem::apply) it at a boundary of its own. A
//! [publish](crate::publish::Publisher::publish) does not wait for any of that: it is stored, and the applier hears of it.
//!
//! It is the next publish that can wait. A subsystem is not asked whether it can take a change while it takes the one
//! before, so a publish waits for it as long as [it does for any answer](crate::publish::LONGEST_PREPARE), and is refused
//! after that. **So one that hangs while it takes a revision keeps everything from being published until it goes on or the
//! node starts again.** Only a revision that was on its way already, or that the node publishes while nothing runs, still
//! comes.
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
//! What the node itself could not do is another matter, and is tried again every 10 s without anybody: to read a revision,
//! to start a thread that gives it, and to store what is run.
//!
//! A gap is one line at WARN in the log, and a taken revision one at INFO. That a subsystem cannot go back either is a line
//! at WARN each time that it has tried. The reason that it has given is in none of them, because it can repeat what a
//! device or a person wrote. [`Applier::applied`] has it.
//!
//! # At a start
//!
//! No subsystem runs anything then. Each is given the head first, and one that cannot take it the revision that it ran
//! before the start. That could give back what somebody has taken away, so one that decides who may do what
//! [never goes back](crate::publish::Subsystem::may_go_back): it stays without a revision and gives nobody anything. A
//! publish that was stored and not applied when the node stopped is finished by that, with nothing else to do.
//!
//! While the head is a revision that the settings file of the node has made, the start is refused instead. Whoever edits
//! that file is at the box.
//!
//! # What is stored
//!
//! The [table](SHAPE) has a row for each subsystem. It says that one runs a revision only after the subsystem has said so.
//! So a row can be behind what is so, after a crash or while the disk is full, and never ahead of it. A start first notes
//! that nothing runs, and which revision each one can go back to. That stays until it has taken one.

mod part;
mod table;
mod told;

use std::error::Error;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, SystemTime};

use kelva_base::clock::{Clock, Moment, MonotonicTime};
use kelva_base::store::{ChangeError, Shape, Store, StoreError, Writer};
use kelva_base::supervision::let_go;
use tracing::warn;

use self::part::Part;
pub use self::table::SHAPE;
pub(crate) use self::told::Told;
use self::told::{Answered, News};
use crate::publish::{self, Asked, LOOK_AGAIN, Publisher, Starts, cleaned, start};
use crate::revision::{self, Revision, Unreadable};

/// How long a subsystem may say nothing after a publish. Then it has a gap.
pub const LONGEST_SILENCE: Duration = Duration::from_secs(60);

/// When the node tries again what the store or the system has refused it.
const TRY_AGAIN: Duration = Duration::from_secs(10);

/// When it looks again whether a subsystem has answered a plan that keeps it from taking a revision.
const PREPARES: Duration = Duration::from_secs(1);

/// The tables that an applier uses.
const SHAPES: [Shape; 4] = [
    revision::SHAPES[0],
    revision::SHAPES[1],
    revision::SHAPES[2],
    SHAPE,
];

/// What a subsystem runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    /// Its [name](crate::publish::Subsystem::name).
    pub subsystem: &'static str,
    /// The number of the revision that it has said it runs. `None` when it runs none.
    pub runs: Option<u64>,
    /// Since when that is so, by the wall clock. It is there to be shown, and nothing is worked out from it.
    pub since: SystemTime,
    /// The newest revision that it did not take, once its time for that was over or it has said why. `None` when it runs
    /// that one or a later one by now.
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
    /// The store cannot be read, or refuses to note what is run. The same start can be tried again.
    Store(StoreError),
    /// The head is not as it was published. No older one is given in its place: that one may allow what the head no longer
    /// does.
    Unreadable(Unreadable),
    /// The settings file of the node has made the head, and not every subsystem runs it. This is what each of them does.
    ///
    /// The text of this error has the words of the subsystems, for the person who has edited the file. They can repeat what
    /// a device or a person wrote, so they do not go into the log: [`for_the_log`](NotStarted::for_the_log) is without them.
    NotTaken(Vec<Applied>),
}

impl NotStarted {
    /// What this says, with the code of each reason in the place of the words that a subsystem gave for it.
    #[must_use]
    pub fn for_the_log(&self) -> String {
        match self {
            Self::NotTaken(all) => {
                let gaps = all.iter().filter_map(|it| Some((it, it.gap.as_ref()?)));
                let gaps = gaps.map(|(it, gap)| format!(" {}={}", it.subsystem, gap.why.code()));
                format!(
                    "the node cannot run what its settings file says:{}",
                    gaps.collect::<String>()
                )
            }
            _ => self.to_string(),
        }
    }
}

impl From<StoreError> for NotStarted {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<Unreadable> for NotStarted {
    fn from(error: Unreadable) -> Self {
        match error {
            Unreadable::Store(error) => Self::Store(error),
            error => Self::Unreadable(error),
        }
    }
}

impl fmt::Display for NotStarted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NothingRuns => f.write_str("there is no subsystem to take a site revision"),
            Self::Store(error) => write!(f, "the node store cannot be used now: {error}"),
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
    /// Nobody looks for that head before this.
    looks_from: Option<MonotonicTime>,
    /// No row is written before that.
    stores_from: Option<MonotonicTime>,
    start_one: Starts,
}

/// What a step has found, all of it at one time.
struct Step {
    at: MonotonicTime,
    /// When the next one is due.
    next: Option<Duration>,
    /// Whether every subsystem has said everything that it owes, or has a gap for its silence.
    has_settled: bool,
}

impl Applier {
    /// Gives the head to the subsystems of `publisher` and waits until each has taken it, or one from before, or has a gap.
    /// After that the applier hears of each publish of this publisher.
    ///
    /// One that says nothing of the head has [`LONGEST_SILENCE`], and one that goes back has it once more. The whole start
    /// ends after two times that, and only the store can add to it, which a step can wait for. When a subsystem says no
    /// after its time, it is still given the revision to go back to. The start waits for that only while it waits for
    /// another one anyway, and never past its end.
    ///
    /// It blocks for all of that time, so it belongs on a thread and not on a worker of an async runtime.
    ///
    /// It has a writer of its own in `store`, which is that of the publisher. Nothing else runs an applier on it. When
    /// nothing was published yet there is nothing to give.
    ///
    /// # Errors
    ///
    /// [`NotStarted`]. What a subsystem has taken it still runs then, but the node is not to start. While the settings file
    /// has made the head, that is so unless every subsystem runs it.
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
        // They are asked before the change, or everybody who writes would wait for what they do.
        let asked = these.iter().map(|it| &it.subsystem);
        let these_are: Vec<_> = asked.map(|it| (it.name(), it.may_go_back())).collect();
        let parts = store.change(|change| nothing_runs(change, &these_are, head_by, now));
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
            looks_from: None,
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
        let number = head.as_ref().map(|head| head.digests.revision());
        let mut step = self.steps();
        // Only those who take it have it in memory from here on.
        drop(head);
        let ends = now.monotonic().saturating_add(LONGEST_SILENCE * 2);
        while !step.has_settled && step.at < ends {
            self.wait(LOOK_AGAIN);
            step = self.steps();
        }
        let applied = self.applied();
        let is_refused = head_by == HeadBy::TheSettingsFile;
        if is_refused && applied.iter().any(|it| it.runs < number) {
            return Err(NotStarted::NotTaken(applied));
        }
        Ok(self)
    }

    /// Does what is due: it takes what the subsystems have said, gives them what was published, notes the gaps and stores
    /// what has changed. It waits for no subsystem.
    ///
    /// It says when it is to be called again at the latest, with nothing for "not before something is
    /// [heard](Self::wait)". That time counts from the beginning of this step.
    ///
    /// It reads whole revisions, and can wait two times for a store in which somebody else writes, each time for 5 s and a
    /// little more: to look for a head of which nobody knows, and to store what is run. So it belongs on a thread and not on
    /// a worker of an async runtime.
    pub fn step(&self) -> Option<Duration> {
        self.steps().next
    }

    fn steps(&self) -> Step {
        let mut work = lock(&self.work);
        let now = self.clock.now();
        work.hears(self.told.take(), now);
        work.looks_for_the_head(now.monotonic());
        work.gives(&self.these, &self.told, now.monotonic());
        for (part, asked) in work.parts.iter_mut().zip(&*self.these) {
            part.is_due(now.monotonic(), asked.is_at_work());
        }
        *lock(&self.applied) = work.applied();
        work.stores(now.monotonic());
        let at = now.monotonic();
        Step {
            at,
            next: work.next(at),
            has_settled: work.parts.iter().all(|it| it.has_settled(at)),
        }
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
    these: &[(&'static str, bool)],
    head_by: HeadBy,
    now: Moment,
) -> Result<Vec<Part>, StoreError> {
    let mut parts = Vec::with_capacity(these.len());
    for &(name, may_go_back) in these {
        let ran = table::ran_last(change, name)?.filter(|_| may_go_back);
        parts.push(Part::new(name, ran, head_by == HeadBy::ADraft, now));
    }
    table::clear(change)?;
    let mut rows = parts.iter();
    rows.try_for_each(|part| table::put(change, &part.applied, part.goes_back_to))?;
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
            (self.looks_from, self.stores_from) = (None, None);
            if published.is_unsure {
                self.unsure_since.get_or_insert(published.since);
            }
            if let Some(revision) = published.revision {
                self.is_published(revision, published.since);
            }
        }
        if news.asked_again {
            self.looks_from = None;
            if let Some(head) = self.head {
                let parts = self.parts.iter_mut();
                parts.for_each(|it| it.is_to_take(head, now.monotonic()));
            }
        }
    }

    fn is_published(&mut self, revision: u64, since: MonotonicTime) {
        if self.head < Some(revision) {
            self.head = Some(revision);
            let parts = self.parts.iter_mut();
            parts.for_each(|it| it.is_to_take(revision, since));
        }
    }

    /// Looks whether there is a new head, when a publish has ended and nobody knows how. That is a change, although it
    /// changes nothing: a reading can still find what is in files that [nobody opens again](ChangeError::NotKnown).
    fn looks_for_the_head(&mut self, now: MonotonicTime) {
        let Some(since) = self.unsure_since.filter(|_| is_time(self.looks_from, now)) else {
            return;
        };
        let head = self.store.change(revision::head_record);
        match head.map_err(|error| match error {
            ChangeError::NotStored(error) => error,
            ChangeError::NotKnown(error) => error.into(),
        }) {
            Ok(head) => {
                (self.unsure_since, self.looks_from) = (None, None);
                if let Some(head) = head {
                    self.is_published(head.digests.revision(), since);
                }
            }
            Err(error) => {
                if self.looks_from.is_none() {
                    warn!(%error, "the newest site revision cannot be looked up");
                }
                self.looks_from = Some(now.saturating_add(TRY_AGAIN));
            }
        }
    }

    /// Gives a revision to each subsystem that is to take one and is not at work on another. What cannot be read or given
    /// keeps back only those who are to take it.
    fn gives(&mut self, these: &[Asked], told: &Arc<Told>, now: MonotonicTime) {
        // Each of them only until everybody has it who is to take it.
        let mut read: Vec<(u64, Result<Arc<Revision>, Unreadable>)> = Vec::new();
        for (at, asked) in these.iter().enumerate() {
            let paused_until = self.parts[at].paused_until;
            let next = self.parts[at].next().filter(|_| is_time(paused_until, now));
            let Some(number) = next.filter(|_| !asked.is_at_work()) else {
                continue;
            };
            if !read.iter().any(|(it, _)| *it == number) {
                let found = self.read(number);
                if let Some(error) = found.as_ref().err().filter(|_| paused_until.is_none()) {
                    warn!(revision = number, %error, "a site revision cannot be read");
                }
                read.push((number, found));
            }
            let found = read.iter().find(|(it, _)| *it == number);
            let part = &mut self.parts[at];
            match found.map(|(_, found)| found) {
                Some(Ok(revision)) if give(at, asked, revision, told, self.start_one) => {
                    part.is_given(now);
                }
                // Somebody has just asked it something.
                Some(Ok(_)) if asked.is_at_work() => {}
                Some(Ok(_) | Err(Unreadable::Store(_))) | None => {
                    part.paused_until = Some(now.saturating_add(TRY_AGAIN));
                }
                // That does not pass by itself.
                Some(Err(_)) => part.cannot_be_given(),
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

    /// When there is something to do again, at the end of a step. That is always later than `now`, or whoever does as it
    /// says would go round and round: what was due is done by then or put off again.
    fn next(&self, now: MonotonicTime) -> Option<Duration> {
        // One that this step has given nothing, and for no fault of the node, was at work. Whether it still is does not
        // matter: when it is free by now, nobody tells. Its pause can be over since then.
        let open = self.parts.iter().filter(|it| it.next().is_some());
        let paused = |it: &Part| it.paused_until.filter(|until| *until > now);
        let gives = open.map(|it| paused(it).unwrap_or(now.saturating_add(PREPARES)));
        let looks = self.looks_from.filter(|_| self.unsure_since.is_some());
        let gaps = self.parts.iter().filter_map(Part::has_a_gap_at);
        let all = gives.chain(looks).chain(self.stores_from).chain(gaps);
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
    revision: &Arc<Revision>,
    told: &Arc<Told>,
    start_one: Starts,
) -> bool {
    let Ok(still) = asked.begins(publish::Work::Takes) else {
        return false;
    };
    let name = format!("apply-{}", asked.subsystem.name());
    let (subsystem, revision) = (Arc::clone(&asked.subsystem), Arc::clone(revision));
    let told = Arc::clone(told);
    let takes = move || {
        let number = revision.digests.revision();
        let answer = match catch_unwind(AssertUnwindSafe(|| subsystem.apply(&revision))) {
            Ok(answer) => answer.map_err(|reason| NotTaken::Refused(cleaned(&reason))),
            Err(carried) => {
                let_go(carried);
                Err(NotTaken::Failed)
            }
        };
        drop(revision);
        drop(still);
        told.answered(Answered {
            at,
            revision: number,
            answer,
        });
    };
    start_one(name, Box::new(takes))
}

#[cfg(test)]
mod tests;
