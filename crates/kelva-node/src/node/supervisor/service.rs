//! A service that is started again in place, and what the supervisor has of it.
//!
//! The thread of the supervisor only decides. None of what it calls here waits: not for the store, not for a thread that
//! is being started, and not for a lock that the part or its start holds. What can take long is the work of a [`Start`],
//! which has a thread of its own, the helper. There is one for each part at most. It is a [`Thread`], and so is that of
//! the loader: what one of them died of is dropped there, and never here.
//!
//! # A start that hangs
//!
//! It says itself when it is [at the store](Place::at_the_store). That time counts for nothing, and the next start waits
//! for it, because a second one would hang there too. The log says once that it takes long. The time everywhere else
//! counts, up to the stall limit of the part. Then the start has failed, and its thread is one that hangs.
//!
//! # A run that hangs
//!
//! It is given up wherever it is. When it is [at the store](Running::is_at_the_store) then, the restart after it does not
//! count for the [limit](super::restart).
//!
//! A task that hangs keeps a worker of [the runtime](RunsOn::TheRuntime) and no thread of the part. So it is none of the
//! threads that hang, and the next run goes on beside it. The log says that a worker is lost, and when it is free again.
//!
//! # What comes too late
//!
//! A run that a start hands over after it was given up, or when a stop has begun, is dropped at once and never becomes the
//! part. So dropping a [run](Running) has to end it. No run does any work before it is told to [begin](Running::begin).

use std::future::ready;
use std::io;
use std::pin::Pin;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use kelva_base::supervision::{ChildSpec, Heartbeat, Place, RunsOn, Thread};
use tracing::{error, info, warn};

use super::restart::{Next, Restarts, has_room};
use crate::node::Part;

/// How a service is started again. It is there for as long as the node.
pub(in crate::node) trait Service: Send {
    /// The run of the part, or its start, has failed. What is left of it may still act one day, and from here on nothing
    /// that it does counts. This comes before the wait for the next start, and it waits for nothing.
    fn give_up(&mut self);

    /// Gives the next start, for the helper. This itself waits for nothing.
    fn start(&mut self, heartbeat: Heartbeat) -> Start;

    /// The API, for a test that looks into it.
    #[cfg(test)]
    fn as_the_api(&self) -> Option<&crate::node::api::ApiService> {
        None
    }
}

/// The work of one start. It may take long, and it says when it is at the store.
pub(in crate::node) type Start = Box<dyn FnOnce(&Place) -> Result<Box<dyn Running>, String> + Send>;

/// The end of a run that was told to stop. An error says why it had ended before.
pub(in crate::node) type End = Pin<Box<dyn Future<Output = Result<(), String>> + Send>>;

/// One run of a service. Dropping it ends it. Nothing here waits.
pub(in crate::node) trait Running: Send {
    /// Lets it begin its work.
    fn begin(&self) {}

    /// Whether its thread or its task has ended.
    fn has_ended(&self) -> bool;

    /// How many of its changes held the store for too long by [their own doing](kelva_base::store::Trips). One is enough for
    /// the supervisor to give it up. A run that ends itself after the first one stops doing harm sooner.
    fn own_trips(&self) -> u64 {
        0
    }

    /// Whether it is in a call to the store now. A silence there is the disk's.
    fn is_at_the_store(&self) -> bool {
        false
    }

    /// It was given up, and is to end by itself when it can.
    fn cancel(&mut self) {}

    /// It was given up, and has not ended within its stop limit. Each look from then on calls this until it has ended, so
    /// a second call does no more than the first. Nobody can end a thread.
    fn abort(&mut self) {}

    /// Stops it in order. Whoever waits for this gives it a limit.
    fn stop(self: Box<Self>) -> End;
}

/// A start that goes on in its helper.
struct Starting {
    helper: Thread,
    place: Place,
    /// What becomes of the start. Once this is gone, whatever still comes is dropped by the helper.
    given: Receiver<Result<Box<dyn Running>, String>>,
    /// How long it is at the store, and how long it was anywhere else.
    at_the_store: Duration,
    elsewhere: Duration,
}

/// What a look finds of a start.
enum Found {
    /// It goes on.
    GoesOn,
    /// The part is there.
    Run(Box<dyn Running>),
    /// It has ended without the part, for this reason.
    Failed(String),
    /// It hangs, and not at the store.
    Hangs,
}

impl Starting {
    fn begin(start: Start) -> io::Result<Self> {
        let place = Place::default();
        let (gives, given) = channel();
        let at = place.clone();
        let work = move || {
            let _ = gives.send(start(&at));
        };
        Ok(Self {
            helper: Thread::spawn("kelva-start", work)?,
            place,
            given,
            at_the_store: Duration::ZERO,
            elsewhere: Duration::ZERO,
        })
    }

    /// Looks what became of it, `passed` after the look before.
    fn look(&mut self, part: Part, passed: Duration, limit: Duration) -> Found {
        match self.given.try_recv() {
            Ok(Ok(run)) => return Found::Run(run),
            Ok(Err(why)) => return Found::Failed(why),
            Err(TryRecvError::Disconnected) => return Found::Failed("it panicked".to_owned()),
            Err(TryRecvError::Empty) => {}
        }
        if self.place.is_the_store() {
            let was_long = self.at_the_store >= limit;
            self.at_the_store = self.at_the_store.saturating_add(passed);
            if !was_long && self.at_the_store >= limit {
                warn!(%part, "the store holds up the start of a part, and no other start begins before it is free");
            }
            return Found::GoesOn;
        }
        self.elsewhere = self.elsewhere.saturating_add(passed);
        if self.elsewhere >= limit {
            return Found::Hangs;
        }
        Found::GoesOn
    }
}

/// How long after its abort a task that is still there counts as one that keeps a worker. It ends at its next await, and
/// has much less than this to go to one when it does its work in the pieces that every task of the node should have.
const KEEPS_A_WORKER: Duration = Duration::from_secs(5);

/// What was given up and may still run.
struct GivenUp {
    what: Left,
    /// How long ago that was.
    since: Duration,
    /// Whether the log says that it keeps a worker.
    is_told: bool,
}

enum Left {
    Run(Box<dyn Running>),
    Helper(Thread),
}

impl GivenUp {
    fn has_ended(&self) -> bool {
        match &self.what {
            Left::Run(run) => run.has_ended(),
            Left::Helper(helper) => helper.has_ended(),
        }
    }

    /// Aborts it when it had its stop limit to end by itself. A second abort does nothing. Gives whether it is still there.
    fn look(&mut self, part: Part, spec: &ChildSpec, passed: Duration) -> bool {
        self.since = self.since.saturating_add(passed);
        if let Left::Run(run) = &mut self.what
            && self.since >= spec.stop_limit
        {
            run.abort();
        }
        if self.has_ended() {
            if self.is_told {
                info!(%part, "a task that was given up has ended, and its worker of the runtime is free again");
            }
            return false;
        }
        let keeps_a_worker = matches!(self.what, Left::Run(_))
            && spec.runs_on == RunsOn::TheRuntime
            && self.since >= spec.stop_limit.saturating_add(KEEPS_A_WORKER);
        if keeps_a_worker && !self.is_told {
            self.is_told = true;
            error!(%part, "a task that was given up does not end, and keeps a worker of the runtime");
        }
        true
    }
}

/// What the supervisor has of a service that is started again.
pub(super) struct Served {
    service: Box<dyn Service>,
    run: Option<Box<dyn Running>>,
    starting: Option<Starting>,
    /// When the next start is due.
    due: Option<MonotonicTime>,
    restarts: Restarts,
    given_up: Vec<GivenUp>,
}

impl Served {
    /// Takes the first run, which may begin.
    pub(super) fn of(service: Box<dyn Service>, run: Box<dyn Running>) -> Self {
        run.begin();
        Self {
            service,
            run: Some(run),
            starting: None,
            due: None,
            restarts: Restarts::default(),
            given_up: Vec::new(),
        }
    }

    /// How many of its threads were given up and have not ended. A task is [none of them](ChildSpec::hanging_limit).
    pub(super) fn hanging(&self, spec: &ChildSpec) -> usize {
        let is_a_thread = |it: &&GivenUp| match it.what {
            Left::Run(_) => spec.runs_on == RunsOn::Threads,
            Left::Helper(_) => true,
        };
        self.given_up.iter().filter(is_a_thread).count()
    }

    /// Whether the restart after the last failure counts [toward no limit](Restarts::is_without_a_limit).
    pub(super) fn is_without_a_limit(&self, spec: &ChildSpec) -> bool {
        self.restarts.is_without_a_limit(spec)
    }

    /// Whether a person is to be told now that it [fails too often](Restarts::is_too_often).
    pub(super) fn is_too_often(&mut self, spec: &ChildSpec, now: MonotonicTime) -> bool {
        self.restarts.is_too_often(spec, now)
    }

    /// Whether the run has ended without being asked.
    pub(super) fn has_ended(&self) -> bool {
        self.run.as_ref().is_some_and(|run| run.has_ended())
    }

    /// How often the run held the store for too long by its own doing. What one that was given up still does is not in it.
    pub(super) fn own_trips(&self) -> u64 {
        self.run.as_ref().map_or(0, |run| run.own_trips())
    }

    /// Looks what is left of what was given up. One that has ended counts no more.
    pub(super) fn look_at_the_given_up(&mut self, part: Part, spec: &ChildSpec, passed: Duration) {
        self.given_up.retain_mut(|it| it.look(part, spec, passed));
    }

    /// The part has failed. Decides what follows, and gives up what there is of it. When the node has to stop, that leaves
    /// all as it is for the stop.
    pub(super) fn fail(&mut self, spec: &ChildSpec, now: MonotonicTime) -> Next {
        let own_trips = self.own_trips();
        self.restarts.has_held_the_store(own_trips, now);
        // One that held the store goes on, and is about to end.
        let run = self.run.as_ref();
        let hangs = run.filter(|run| own_trips == 0 && !run.has_ended());
        let is_a_thread = hangs.is_some() && spec.runs_on == RunsOn::Threads;
        let hanging = self.hanging(spec) + usize::from(is_a_thread || self.starting.is_some());
        let is_the_disks = hangs.is_some_and(|run| run.is_at_the_store());
        let next = self
            .restarts
            .after_a_failure(spec, hanging, is_the_disks, now);
        self.due = match next {
            Next::StartAt(due) => Some(due),
            Next::Park(_) => None,
            Next::StopTheNode => return next,
        };
        self.service.give_up();
        let run = self.run.take().map(|mut run| {
            run.cancel();
            Left::Run(run)
        });
        let helper = self.starting.take().map(|it| Left::Helper(it.helper));
        let left = run.or(helper).map(|what| GivenUp {
            what,
            since: Duration::ZERO,
            is_told: false,
        });
        self.given_up.extend(left.filter(|left| !left.has_ended()));
        next
    }

    /// Whether the wait for the next start is over, and few enough threads hang.
    pub(super) fn is_due(&self, spec: &ChildSpec, now: MonotonicTime) -> bool {
        self.due.is_some_and(|due| now >= due) && has_room(spec, self.hanging(spec))
    }

    /// Begins the next start.
    ///
    /// # Errors
    ///
    /// When the operating system gives no thread for the helper. That is a start that has failed.
    pub(super) fn start(
        &mut self,
        spec: &ChildSpec,
        heartbeat: Heartbeat,
        now: MonotonicTime,
    ) -> io::Result<()> {
        self.due = None;
        self.restarts.count(spec, now);
        self.starting = Some(Starting::begin(self.service.start(heartbeat))?);
        Ok(())
    }

    /// Looks at the start that goes on. Gives whether the part is there now, or why the start has failed. `None` while it
    /// goes on, and without one.
    pub(super) fn look_at_the_start(
        &mut self,
        part: Part,
        spec: &ChildSpec,
        passed: Duration,
    ) -> Option<Result<(), String>> {
        let starting = self.starting.as_mut()?;
        match starting.look(part, passed, spec.stall_limit) {
            Found::GoesOn => None,
            Found::Run(run) => {
                run.begin();
                self.run = Some(run);
                self.starting = None;
                Some(Ok(()))
            }
            Found::Failed(why) => {
                // The helper has only its last steps to go, and does not hang.
                self.starting = None;
                Some(Err(why))
            }
            Found::Hangs => Some(Err("it hangs".to_owned())),
        }
    }

    /// Gives up a start that goes on, because the node stops, and begins none that is due. The run goes on.
    pub(super) fn start_no_more(&mut self) {
        if self.starting.take().is_some() {
            self.service.give_up();
        }
        self.due = None;
    }

    /// Stops what runs, which is nothing when the part has failed and was not started again. Nothing starts it any more, and
    /// a start that goes on is given up. Whatever that still hands over is dropped.
    pub(super) fn stop(mut self) -> End {
        self.start_no_more();
        match self.run {
            Some(run) => run.stop(),
            None => Box::pin(ready(Ok(()))),
        }
    }
}

#[cfg(test)]
impl Served {
    pub(super) fn service(&self) -> &dyn Service {
        &*self.service
    }

    /// Whether nothing that was given up is left.
    pub(super) fn is_rid_of_all(&self) -> bool {
        self.given_up.is_empty()
    }

    /// Whether the helper of the start that goes on has ended, so that what it hands over waits for the next look.
    pub(super) fn has_handed_over(&self) -> bool {
        let starting = self.starting.as_ref();
        starting.is_some_and(|starting| starting.helper.has_ended())
    }

    /// Whether the run says that it is at the store, or the start that goes on does.
    pub(super) fn is_at_the_store(&self) -> bool {
        let starting = self.starting.as_ref();
        self.run.as_ref().is_some_and(|run| run.is_at_the_store())
            || starting.is_some_and(|starting| starting.place.is_the_store())
    }
}
