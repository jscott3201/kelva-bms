//! Asking the subsystems whether they can take what is to be published.

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::thread;
use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_base::text::can_be_seen;

use super::LOOK_AGAIN;
use crate::draft::LONGEST_REASON;
use crate::plan::ToPublish;
use crate::value::spelled_out;

/// A part of the node that runs by the site configuration.
pub trait Subsystem: Send + Sync {
    /// Its name, which the answers and the journal have: one word of at most
    /// [`LONGEST_WORD`](crate::value::LONGEST_WORD) bytes. No other one has it.
    fn name(&self) -> &'static str;

    /// Whether it can take what is to be published. One that has nothing to do with it says yes.
    ///
    /// It only looks, and changes nothing: what it is asked about may never be published, and nobody comes back to tell.
    /// It is asked on a thread of its own, once at a time, and while no change of the store waits for it. An answer that
    /// comes after [`LONGEST_PREPARE`](super::LONGEST_PREPARE) counts for nothing.
    ///
    /// The [base](ToPublish::base) is the head that the revision would follow, and a yes holds for that head alone. When it
    /// has moved before the revision is written, the subsystem is asked again, also about the same sections.
    ///
    /// # Errors
    ///
    /// Why it cannot, in one line of at most [`LONGEST_REASON`] bytes. A longer one is cut.
    fn prepare(&self, what: &ToPublish) -> Result<(), String>;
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
    /// It has still not answered what it was asked for an earlier plan or publish, and is asked nothing else until then.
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
            Self::StillSilent => "it has still not answered what it was asked before",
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

/// A subsystem, and whether it still thinks about what it was asked.
///
/// A thread that hangs cannot be ended. So there is at most one for each subsystem, for as long as it hangs: with what it
/// was asked about in memory, which is the sections of one publication.
pub(super) struct Asked {
    pub(super) subsystem: Arc<dyn Subsystem>,
    is_thinking: Arc<AtomicBool>,
}

impl Asked {
    pub(super) fn of(subsystem: Arc<dyn Subsystem>) -> Self {
        Self {
            subsystem,
            is_thinking: Arc::default(),
        }
    }

    #[cfg(test)]
    pub(super) fn is_thinking(&self) -> bool {
        self.is_thinking.load(Ordering::Acquire)
    }
}

/// The reason of a subsystem as one line. It can repeat what a device or a person wrote.
pub(super) fn cleaned(reason: &str) -> String {
    let start = &reason[..reason.floor_char_boundary(LONGEST_REASON)];
    if can_be_seen(start) {
        spelled_out(start, &[])
    } else {
        "it has not said why".to_owned()
    }
}

/// Starts a thread with this name for this work, and says whether there is one.
pub(super) fn start(name: String, work: Box<dyn FnOnce() + Send>) -> bool {
    thread::Builder::new().name(name).spawn(work).is_ok()
}

/// Asks all of them at the same time, each on what `start_one` starts, and takes what that has needed off the time that is
/// `left`.
pub(super) fn ask(
    these: &[Asked],
    what: &Arc<ToPublish>,
    clock: &Clock,
    left: &mut Duration,
    start_one: fn(String, Box<dyn FnOnce() + Send>) -> bool,
) -> Vec<Answer> {
    let start = clock.now().monotonic();
    // There is room for every answer, so nobody waits to give one.
    let (give, answers) = sync_channel(these.len());
    let mut all: Vec<_> = these.iter().map(|_| Err(NotReady::Silent)).collect();
    let mut open = 0;
    for (
        at,
        Asked {
            subsystem,
            is_thinking,
        },
    ) in these.iter().enumerate()
    {
        if is_thinking.swap(true, Ordering::AcqRel) {
            all[at] = Err(NotReady::StillSilent);
            continue;
        }
        let name = format!("prepare-{}", subsystem.name());
        let (subsystem, still) = (Arc::clone(subsystem), Arc::clone(is_thinking));
        let (what, give) = (Arc::clone(what), give.clone());
        let asks = move || {
            let answer = match catch_unwind(AssertUnwindSafe(|| subsystem.prepare(&what))) {
                Ok(answer) => answer.map_err(|reason| NotReady::Refused(cleaned(&reason))),
                Err(_) => Err(NotReady::Failed),
            };
            drop(what);
            still.store(false, Ordering::Release);
            // Nobody takes one that is late.
            let _ = give.send((at, answer));
        };
        if start_one(name, Box::new(asks)) {
            open += 1;
        } else {
            is_thinking.store(false, Ordering::Release);
            all[at] = Err(NotReady::NotAsked);
        }
    }
    let rest = || {
        let spent = clock.now().monotonic().checked_duration_since(start);
        left.saturating_sub(spent.unwrap_or_default())
    };
    while open > 0 && !rest().is_zero() {
        match answers.recv_timeout(rest().min(LOOK_AGAIN)) {
            // The clock can have gone on while the answer came.
            Ok(_) if rest().is_zero() => break,
            Ok((at, answer)) => {
                all[at] = answer;
                open -= 1;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    *left = rest();
    let names = these.iter().map(|it| it.subsystem.name());
    let all = names.zip(all);
    all.map(|(subsystem, answer)| Answer { subsystem, answer })
        .collect()
}
