//! Asking the subsystems whether they can take what is to be published.

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::sync_channel;
use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_base::supervision::{Thread, let_go};
use kelva_base::text::can_be_seen;

use super::LOOK_AGAIN;
use crate::draft::LONGEST_REASON;
use crate::plan::ToPublish;
use crate::record::Record;
use crate::revision::Revision;
use crate::value::spelled_out;

/// A part of the node that runs by the site configuration.
pub trait Subsystem: Send + Sync {
    /// Its name, which the answers and the journal have: one word of at most
    /// [`LONGEST_WORD`](crate::value::LONGEST_WORD) bytes. No other one has it.
    fn name(&self) -> &'static str;

    /// Whether it can take what is to be published. One that has nothing to do with it says yes.
    ///
    /// It only looks, and changes nothing: what it is asked about may never be published, and nobody comes back to tell.
    /// It is asked on a thread of its own, once at a time, and while no change of the store waits for it. One that still
    /// [takes](Self::apply) a revision is asked when it has it, inside the same time. An answer that comes after
    /// [`LONGEST_PREPARE`](super::LONGEST_PREPARE) counts for nothing.
    ///
    /// The [base](ToPublish::base) is the head that the revision would follow, and a yes holds for that head alone. When it
    /// has moved before the revision is written, the subsystem is asked again, also about the same sections.
    ///
    /// # Errors
    ///
    /// Why it cannot, in one line of at most [`LONGEST_REASON`] bytes. A longer one is cut.
    fn prepare(&self, what: &ToPublish) -> Result<(), String>;

    /// Takes this revision and runs by it from now on.
    ///
    /// It returns once it runs by it and not before, because what it says is stored as what it runs. Until then it can take
    /// the time that it needs to come to a boundary of its own. It is called on a thread of its own, once at a time and
    /// never while it [prepares](Self::prepare). One that has not returned [for a while](crate::apply::LONGEST_SILENCE) is
    /// a gap, and what it says after that still counts.
    ///
    /// The revision need not be the next one after the one that it runs: whatever was published meanwhile is left out. At a
    /// start it is the head, and then an older one when it cannot take the head and [may go back](Self::may_go_back).
    ///
    /// Whoever keeps something of the revision keeps it in memory, and nothing asks for it back.
    ///
    /// # Errors
    ///
    /// Why it cannot, as in [`prepare`](Self::prepare). It goes on with the one that it ran before then, with all of it.
    fn apply(&self, revision: &Revision) -> Result<(), String>;

    /// Whether it may run by the revision from before when it cannot take the head at a start.
    ///
    /// No for one that decides who may do what, by grants, the allow list or the level table: an older revision could give
    /// back what somebody has taken away. It stays without a revision then, and gives nobody anything.
    fn may_go_back(&self) -> bool;

    /// The records that it takes of which a field carries how people reach the node, such as an address that it listens on.
    /// None for most, and that is an empty list.
    ///
    /// A change of such a field is to wait until somebody confirms it. Then this says which subsystems have to run the
    /// change before it can be confirmed, and which are given the rows from before when nobody does. Nothing reads it yet.
    fn carries_reachability(&self) -> &'static [Record];
}

/// Who is asked.
pub enum Subsystems {
    /// Every one that runs. An empty list is refused: that nobody is asked is not to look like a yes from everybody.
    Running(Vec<Arc<dyn Subsystem>>),
    /// Nobody, because nothing of the node runs yet that could be in the way. That is so only while the node starts,
    /// when it publishes what its own settings file says before it starts anything with it. The entry of the publication
    /// says that nobody was asked.
    NothingRuns,
}

/// What one subsystem has said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The name of the subsystem.
    pub subsystem: &'static str,
    /// Whether it can take what is to be published.
    pub answer: Result<(), NotReady>,
}

/// Why a subsystem does not take what is to be published. Its debug form does not show the reason.
#[derive(Clone, PartialEq, Eq)]
pub enum NotReady {
    /// It cannot, and this is why: one line, with every character that cannot be seen spelled out.
    Refused(String),
    /// It has not answered in time.
    Silent,
    /// It has still not answered what it was asked for an earlier plan or publish, or still takes the
    /// [revision](Subsystem::apply) that it was given. It is asked nothing else until then.
    StillSilent,
    /// It has panicked.
    Failed,
    /// The node could not start a thread to ask it.
    NotAsked,
}

/// Without the reason, which can repeat what a device or a person wrote, because this goes into the log.
impl fmt::Debug for NotReady {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Refused(_) => "Refused",
            Self::Silent => "Silent",
            Self::StillSilent => "StillSilent",
            Self::Failed => "Failed",
            Self::NotAsked => "NotAsked",
        })
    }
}

impl fmt::Display for NotReady {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Refused(reason) => reason,
            Self::Silent => "it has not answered in time",
            Self::StillSilent => "it is still at work on what it was asked or given before",
            Self::Failed => "it has failed while it looked at the change",
            Self::NotAsked => "the node could not ask it",
        })
    }
}

impl fmt::Display for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.answer {
            Ok(()) => write!(f, "{}: it can take the change", self.subsystem),
            Err(why) => write!(f, "{}: {why}", self.subsystem),
        }
    }
}

/// What a subsystem is at work on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Work {
    /// It thinks about what it was asked.
    Prepares = 1,
    /// It takes a revision that it was given.
    Takes = 2,
}

/// A subsystem, and what it is at work on.
///
/// A thread that hangs cannot be ended. So there is at most one for each subsystem, for as long as it hangs: with what it
/// was asked about in memory, which is the sections of one publication, or the revision that it was given.
pub(crate) struct Asked {
    pub(crate) subsystem: Arc<dyn Subsystem>,
    /// The number of its [`Work`], and 0 for none.
    work: Arc<AtomicU8>,
}

/// That a subsystem is at work, until this goes.
pub(crate) struct AtWork(Arc<AtomicU8>);

impl Drop for AtWork {
    fn drop(&mut self) {
        self.0.store(0, Ordering::Release);
    }
}

impl Asked {
    pub(crate) fn of(subsystem: Arc<dyn Subsystem>) -> Self {
        Self {
            subsystem,
            work: Arc::default(),
        }
    }

    pub(crate) fn is_at_work(&self) -> bool {
        self.work.load(Ordering::Acquire) != 0
    }

    /// Begins this work. When it is at work already, the error is on what.
    pub(crate) fn begins(&self, work: Work) -> Result<AtWork, Work> {
        let (free, done) = (0, Ordering::Acquire);
        let begun = self
            .work
            .compare_exchange(free, work as u8, Ordering::AcqRel, done);
        match begun {
            Ok(_) => Ok(AtWork(Arc::clone(&self.work))),
            Err(other) if other == Work::Takes as u8 => Err(Work::Takes),
            Err(_) => Err(Work::Prepares),
        }
    }
}

/// The reason of a subsystem as one line. It can repeat what a device or a person wrote.
pub(crate) fn cleaned(reason: &str) -> String {
    let start = &reason[..reason.floor_char_boundary(LONGEST_REASON)];
    if can_be_seen(start) {
        spelled_out(start, &[])
    } else {
        "it has not said why".to_owned()
    }
}

/// What starts a thread, and says whether there is one.
pub(crate) type Starts = fn(String, Box<dyn FnOnce() + Send>) -> bool;

/// Starts a thread with this name for this work, and says whether there is one.
pub(crate) fn start(name: String, work: Box<dyn FnOnce() + Send>) -> bool {
    Thread::spawn(&name, work).is_ok()
}

/// Asks all of them at the same time, each on what `start_one` starts, and takes what that has needed off the time that is
/// `left`. One that still takes a revision is asked as soon as it has it, inside the same time.
pub(super) fn ask(
    these: &[Asked],
    what: &Arc<ToPublish>,
    clock: &Clock,
    left: &mut Duration,
    start_one: Starts,
) -> Vec<Answer> {
    let start = clock.now().monotonic();
    // There is room for every answer, so nobody waits to give one.
    let (give, answers) = sync_channel(these.len());
    let mut all: Vec<_> = these.iter().map(|_| Err(NotReady::StillSilent)).collect();
    let mut to_ask: Vec<_> = (0..these.len()).collect();
    let mut open = 0;
    let rest = || {
        let spent = clock.now().monotonic().checked_duration_since(start);
        left.saturating_sub(spent.unwrap_or_default())
    };
    loop {
        to_ask.retain(|&at| {
            let still = match these[at].begins(Work::Prepares) {
                Ok(still) => still,
                Err(other) => return other == Work::Takes,
            };
            let subsystem = Arc::clone(&these[at].subsystem);
            let name = format!("prepare-{}", subsystem.name());
            let (what, give) = (Arc::clone(what), give.clone());
            let asks = move || {
                let answer = match catch_unwind(AssertUnwindSafe(|| subsystem.prepare(&what))) {
                    Ok(answer) => answer.map_err(|reason| NotReady::Refused(cleaned(&reason))),
                    Err(carried) => {
                        let_go(carried);
                        Err(NotReady::Failed)
                    }
                };
                drop(what);
                drop(still);
                // Nobody takes one that is late.
                let _ = give.send((at, answer));
            };
            let has_started = start_one(name, Box::new(asks));
            open += usize::from(has_started);
            all[at] = Err(if has_started {
                NotReady::Silent
            } else {
                NotReady::NotAsked
            });
            false
        });
        if open == 0 && to_ask.is_empty() || rest().is_zero() {
            break;
        }
        let answer = answers.recv_timeout(rest().min(LOOK_AGAIN));
        // The clock can have gone on while the answer came.
        if rest().is_zero() {
            break;
        }
        if let Ok((at, answer)) = answer {
            all[at] = answer;
            open -= 1;
        }
    }
    *left = rest();
    let names = these.iter().map(|it| it.subsystem.name());
    let all = names.zip(all);
    all.map(|(subsystem, answer)| Answer { subsystem, answer })
        .collect()
}
