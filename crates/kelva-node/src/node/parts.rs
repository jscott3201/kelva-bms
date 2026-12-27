//! The parts that run, and how they are stopped.

use std::any::Any;
use std::fmt;
use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Duration;

use kelva_base::store::Store;
use kelva_base::supervision::Heartbeat;
use kelva_drivers::contract::{DriverTask, NetworkState, ReadHalf};
use kelva_faults::recorder::{self, Backlog, Recording};
use kelva_points::command::{NodeCommands, Writer};
use kelva_runtime::loader::{Loader, OrderBook};
use kelva_runtime::scan::ScanPool;
use kelva_runtime::state_writer::Captures;
use tokio::select;
use tokio::task::{JoinError, JoinHandle, spawn_blocking};
use tokio::time::timeout;
use tracing::{error, info};

use super::aside::{READ, aside};
use super::claims::{ClaimsLeft, Ledger, release_all};
use super::journal::{self, Cause};
use super::lock::StoreLock;
use super::runtimes::{CoreRuntime, OneOfTheTwo};
use super::supervisor::{End, Running, Service, Start, Supervisor};
use super::{Ended, Part, StepEnd, Stopped, snapshots, specs};

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

/// How long the command path may take to end when it is told to. It does so at once, unless it is at a call to the disk,
/// which goes on by itself. The releases have the rest of the time of command authority, but for the last look at the
/// ledger.
const PATH: Duration = seconds(2);

/// The parts that were started and not stopped yet.
pub(super) struct Parts {
    /// It has the state of each, and the journal once this start is counted.
    pub(super) supervisor: Supervisor,
    /// Those that keep other nodes off the store.
    pub(super) locks: Vec<StoreLock>,
    pub(super) store: Option<Store>,
    pub(super) driver: Option<RunningDriver>,
    pub(super) authority: Option<Authority>,
    pub(super) collection: Option<Task<CoreRuntime>>,
    /// The fault events that wait, with the end of the queue of the frames. They outlive the recorder, so that another one
    /// goes on with them. The supervisor has the recorder itself.
    pub(super) fault_events: Option<Backlog>,
    pub(super) scan: Option<ScanPool>,
    /// The orders for engines. They outlive the loader, so that another one goes on with those that are left. The
    /// supervisor has the loader itself.
    pub(super) engines: OrderBook,
    /// The last states of the fault rules, for the state writer. They outlive it too, and the supervisor has it.
    pub(super) captures: Option<Captures>,
    /// The part that ended without being asked, if one did.
    pub(super) ended: Option<Ended>,
}

/// The driver.
pub(super) struct RunningDriver {
    pub(super) read: Arc<dyn ReadHalf>,
    pub(super) task: DriverTask,
}

/// Command authority.
pub(super) struct Authority {
    pub(super) commands: NodeCommands,
    /// What the ledger says of its claims.
    pub(super) ledger: Ledger,
    /// Who releases the claims at the stop.
    pub(super) by: Writer,
    /// The one command path. It never ends by itself. `None` until it runs.
    pub(super) path: Option<Task<CoreRuntime>>,
}

/// A task of a part, `On` one of the [two runtimes](super::runtimes). It is cut off when this is dropped, so nothing of a node
/// goes on without it.
#[derive(Debug)]
pub(super) struct Task<On> {
    running: JoinHandle<Result<(), String>>,
    ended: Option<Result<(), String>>,
    on: PhantomData<On>,
}

impl<On: OneOfTheTwo> Task<On> {
    pub(super) fn spawn(
        on: &On,
        work: impl Future<Output = Result<(), String>> + Send + 'static,
    ) -> Self {
        Self {
            running: on.handle().spawn(work),
            ended: None,
            on: PhantomData,
        }
    }
}

impl<On> Task<On> {
    /// Waits for the end of the task, and says the same each time that it is asked. An error says why the task did
    /// not come to its own end, or what it ended with.
    pub(super) async fn end(&mut self) -> Result<(), String> {
        if self.ended.is_none() {
            let ended = (&mut self.running).await;
            self.ended = Some(ended.map_err(cause_of).flatten());
        }
        self.ended.clone().unwrap_or(Ok(()))
    }

    /// Whether it has ended, also when it was cut off. This waits for nothing.
    pub(super) fn has_ended(&self) -> bool {
        self.running.is_finished()
    }

    /// Ends the task wherever it is.
    pub(super) fn cut_off(&self) {
        self.running.abort();
    }
}

impl<On> Drop for Task<On> {
    fn drop(&mut self) {
        self.cut_off();
    }
}

impl fmt::Debug for Parts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Parts").finish_non_exhaustive()
    }
}

impl Parts {
    /// None yet.
    pub(super) fn under(supervisor: Supervisor) -> Self {
        Self {
            supervisor,
            locks: Vec::new(),
            store: None,
            driver: None,
            authority: None,
            collection: None,
            fault_events: None,
            scan: None,
            engines: OrderBook::default(),
            captures: None,
            ended: None,
        }
    }

    /// Stops what runs, in the order that the [module above](super) gives. The journal keeps `cause`.
    pub(super) async fn stop(self, cause: Cause) -> Stopped {
        if !self.supervisor.begins_to_stop() {
            // The process ends within a second, and keeps the claims as they are.
            match self.supervisor.ends_the_process().await {}
        }
        let mut stopping = Stopping {
            supervisor: self.supervisor,
            ended: self.ended,
            steps: Vec::new(),
        };
        let mut stopped = Stopped::default();
        if let Some(stop) = stopping.supervisor.take(Part::Api) {
            stopping.step(Part::Api, stop).await;
        }
        if let Some(scan) = self.scan {
            let captures = self.captures.clone();
            let look = stopping.supervisor.look_after_the_frames();
            let stop = move || {
                let stopped = match &captures {
                    Some(captures) => scan.stop_and_capture(captures, look),
                    None => scan.stop(),
                };
                stopped.map_err(|died| died.to_string())
            };
            stopping.thread(Part::Scan, stop).await;
        }
        if let Some(stop) = stopping.supervisor.take(Part::StateWriter) {
            stopping.step(Part::StateWriter, stop).await;
        }
        self.captures.iter().for_each(snapshots::tell_of_the_lost);
        if let Some(events) = self.fault_events {
            stopped.events = stopping.recorder(move || events.left()).await;
        }
        if let Some(authority) = self.authority {
            let read = self.driver.as_ref().map(|driver| Arc::clone(&driver.read));
            let ledger = Arc::clone(&authority.ledger);
            stopping.authority(authority, read).await;
            // What it has in memory is there after its end too.
            stopped.claims = ClaimsLeft::of(&ledger).await;
        }
        if let Some(RunningDriver { read, task }) = self.driver {
            let stop = async {
                // Its task does not tell that when it is stopped, so this asks the driver and takes no older copy of what
                // it said. A driver that hangs and does not say it runs.
                let had_ended =
                    aside(READ, move || read.health().state == NetworkState::Stopped).await;
                task.stop().await;
                if had_ended == Some(true) {
                    Err(ENDED.to_owned())
                } else {
                    Ok(())
                }
            };
            stopping.step(Part::Driver, stop).await;
        }
        if let Some(mut collection) = self.collection {
            let end = collection.end();
            stopping.step(Part::Collection, end).await;
        }
        if let Some(stop) = stopping.supervisor.take(Part::Loader) {
            stopping.step(Part::Loader, stop).await;
        }
        if let Some(entries) = stopping.supervisor.take_entries() {
            let last = journal::Stopped::of(cause, &stopping.steps, stopped.claims.as_ref().ok());
            stopping.journal(move || entries.stop(last)).await;
            stopping.supervisor.tell_of_the_untold();
        }
        if let Some(store) = self.store {
            let close = move || {
                drop(store);
                Ok(())
            };
            stopping.thread(Part::Store, close).await;
        }
        stopped.locks = self.locks;
        stopped.steps = stopping.steps;
        // It goes on counting until the process has ended.
        stopped.supervisor = Some(stopping.supervisor);
        stopped
    }
}

/// A stop that is going on.
struct Stopping {
    supervisor: Supervisor,
    /// The part that had ended before. Some parts do not say so themselves.
    ended: Option<Ended>,
    steps: Vec<(Part, StepEnd)>,
}

impl Stopping {
    /// Waits until `work` has ended the part, for [as long as it may take](specs::stop_limit). An error of `work` says
    /// why the part had ended before.
    async fn step<T>(
        &mut self,
        part: Part,
        work: impl Future<Output = Result<T, String>>,
    ) -> Option<T> {
        self.step_within(specs::stop_limit(part), part, work).await
    }

    /// Does the same, for `limit` at most.
    async fn step_within<T>(
        &mut self,
        limit: Duration,
        part: Part,
        work: impl Future<Output = Result<T, String>>,
    ) -> Option<T> {
        self.supervisor.stops(part);
        let (end, done) = match timeout(limit, work).await {
            Ok(Ok(done)) => (StepEnd::InOrder, Some(done)),
            Ok(Err(why)) => (StepEnd::Died(why), None),
            Err(_) => (StepEnd::TookTooLong, None),
        };
        let end = match &self.ended {
            Some(ended) if ended.part == part => StepEnd::Died(ended.cause.clone()),
            _ => end,
        };
        if matches!(end, StepEnd::Died(_)) {
            self.supervisor.ended(part);
        }
        self.over(part, end);
        done
    }

    /// Keeps how a step went, and says it.
    fn over(&mut self, part: Part, end: StepEnd) {
        match &end {
            StepEnd::InOrder => info!(%part, "stopped"),
            StepEnd::Died(cause) => error!(%part, cause, "it had ended before it was stopped"),
            StepEnd::NotStored(cause) => error!(
                %part, cause,
                "the journal may not have the entry of this stop; without it the next start cannot say that this one stopped"
            ),
            StepEnd::TookTooLong => error!(%part, "it did not stop in time, and is given up"),
        }
        self.steps.push((part, end));
    }

    /// Writes the last entry of this start by `write`, where it may block. Nothing else of the stop depends on it.
    async fn journal(&mut self, write: impl FnOnce() -> Result<(), String> + Send + 'static) {
        let write = spawn_blocking(write);
        let end = match timeout(specs::stop_limit(Part::Journal), write).await {
            Ok(Ok(Ok(()))) => StepEnd::InOrder,
            Ok(Ok(Err(why))) => StepEnd::NotStored(why),
            Ok(Err(error)) => StepEnd::NotStored(cause_of(error)),
            Err(_) => StepEnd::TookTooLong,
        };
        self.over(Part::Journal, end);
    }

    /// Runs `work`, which stops a thread and waits for it, where it may block.
    async fn thread<T: Send + 'static>(
        &mut self,
        part: Part,
        work: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> Option<T> {
        self.step(part, in_a_thread(work)).await
    }

    /// Stops the recorder, if one runs, and asks `left` how many events are lost then. They are counted whatever became of
    /// it: it can be parked or wait for its next start, and it can hang. The count has its time out of that of the part.
    /// `None` when nobody knows, which is no stop in order.
    async fn recorder(
        &mut self,
        left: impl FnOnce() -> recorder::Stopped + Send + 'static,
    ) -> Option<recorder::Stopped> {
        if let Some(stop) = self.supervisor.take(Part::Recorder) {
            let limit = specs::stop_limit(Part::Recorder) - READ;
            self.step_within(limit, Part::Recorder, stop).await;
        }
        let left = aside(READ, left).await;
        if let Some(recorder::Stopped {
            unstored,
            frames_lost,
        }) = left
        {
            if unstored > 0 || frames_lost > 0 {
                error!(
                    unstored,
                    frames_lost, "the store does not have every fault event"
                );
            }
            return left;
        }
        let cause = "nobody knows whether the store has every fault event";
        error!("{cause}");
        if let Some((Part::Recorder, end @ StepEnd::InOrder)) = self.steps.last_mut() {
            *end = StepEnd::NotStored(cause.to_owned());
        }
        None
    }

    /// Releases every claim and ends the command path.
    async fn authority(&mut self, authority: Authority, driver: Option<Arc<dyn ReadHalf>>) {
        let Authority {
            commands,
            ledger,
            by,
            path,
        } = authority;
        // Without the path nobody can release anything, and the ledger is as the start has found it.
        if let Some(mut path) = path {
            self.supervisor.stops(Part::Commands);
            let release = async {
                match driver {
                    Some(driver) => release_all(&commands, &ledger, &by, &driver).await,
                    None => None,
                }
            };
            let limit = specs::stop_limit(Part::Commands) - PATH - READ;
            let had_ended = select! {
                biased;
                ended = path.end() => Some(ended),
                // When this takes too long, the claims that are left say so.
                _ = timeout(limit, release) => None,
            };
            path.cut_off();
            let end = async {
                // It is gone for good only when this is back.
                let _ = path.end().await;
                had_ended.map_or(Ok(()), |ended| ended.and(Err(ENDED.to_owned())))
            };
            self.step_within(PATH, Part::Commands, end).await;
        }
    }
}

/// Runs `work` where it may block.
pub(super) async fn in_a_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    spawn_blocking(work).await.map_err(cause_of).flatten()
}

/// The loader is started again on the same orders.
impl Service for OrderBook {
    fn give_up(&mut self) {
        self.end_turn();
    }

    fn start(&mut self, heartbeat: Heartbeat) -> Start {
        let turn = self.next_turn();
        Box::new(move |_| match turn.start(heartbeat) {
            Ok(loader) => Ok(Box::new(loader)),
            Err(error) => Err(error.to_string()),
        })
    }
}

impl Running for Loader {
    fn begin(&self) {
        self.begin();
    }

    fn has_ended(&self) -> bool {
        self.has_ended()
    }

    fn stop(self: Box<Self>) -> End {
        let stop = move || (*self).stop().map_err(|died| died.to_string());
        Box::pin(in_a_thread(stop))
    }
}

/// What the recorder is started again with: the events that wait, and the store that is open.
///
/// A start that hangs at the store is waited for, however long that takes. It is not given up, its turn goes on, and no other
/// start begins, because [two at the same time](kelva_faults::recorder::Turn::open) could leave the node without a recorder.
/// Until the store is free the rule says that its recording has ended, and the frames wait in their queue.
///
/// While the file of the store is away, a recorder that runs waits for it, but a start fails. So one that has to be started
/// again meanwhile is parked after a few seconds, and it stays down when the file is back: the node has to be started again.
pub(super) struct FaultRecorder {
    pub(super) events: Backlog,
    pub(super) store: Store,
}

impl Service for FaultRecorder {
    fn give_up(&mut self) {
        self.events.end_turn();
    }

    fn start(&mut self, heartbeat: Heartbeat) -> Start {
        let (turn, store) = (self.events.next_turn(), self.store.clone());
        Box::new(move |place| {
            let recorder = place.at_the_store(|| turn.open(&store));
            let recorder = recorder.map_err(|error| error.to_string())?;
            match recorder.start(heartbeat) {
                Ok(recording) => Ok(Box::new(recording)),
                Err(error) => Err(error.to_string()),
            }
        })
    }
}

impl Running for Recording {
    fn begin(&self) {
        self.begin();
    }

    fn has_ended(&self) -> bool {
        self.has_ended()
    }

    fn own_trips(&self) -> u64 {
        self.own_trips()
    }

    fn is_at_the_store(&self) -> bool {
        self.is_at_the_store()
    }

    fn stop(self: Box<Self>) -> End {
        // What is lost is asked of the events, because nobody may be there to say it.
        let stop = move || (*self).stop().map(drop).map_err(|died| died.to_string());
        Box::pin(in_a_thread(stop))
    }
}

/// The cause of a part that ended without an error, although it never does.
pub(super) const ENDED: &str = "it ended by itself";

/// Why a task did not come to its own end.
pub(super) fn cause_of(error: JoinError) -> String {
    match error.try_into_panic() {
        Ok(panic) => words_of(&*panic),
        Err(_) => "it was cut off".to_owned(),
    }
}

/// Says that something died of a panic that carried this.
pub(super) fn words_of(panic: &(dyn Any + Send)) -> String {
    let text = panic
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned());
    match text {
        // In its debug form, because it may quote what came from a device.
        Some(text) => format!("it died of a panic: {text:?}"),
        None => "it died of a panic".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::future::{pending, ready};
    use std::pin::pin;
    use std::sync::mpsc;

    use kelva_base::clock::Clock;
    use tokio::sync::oneshot;
    use tokio::time::advance;

    use super::*;
    use crate::node::supervisor::tests::alone;
    use crate::node::tests::building::{Building, Log};

    fn stopping() -> Stopping {
        Stopping {
            supervisor: alone(Clock::system()),
            ended: None,
            steps: Vec::new(),
        }
    }

    /// How many seconds `step` takes. A thread that hangs keeps Tokio's clock from going on by itself.
    async fn seconds_of<T>(step: impl Future<Output = T>) -> u64 {
        let mut step = pin!(step);
        for passed in 0..1000 {
            select! {
                biased;
                _ = &mut step => return passed,
                () = ready(()) => {}
            }
            advance(seconds(1)).await;
        }
        panic!("it is not given up");
    }

    /// Every step gets its time here. Which part a step is for is in its result.
    #[tokio::test(start_paused = true)]
    async fn a_step_that_hangs_is_given_up_after_the_time_of_its_part() {
        let mut stopping = stopping();
        let (go_on, hang) = mpsc::channel::<()>();
        let hang = Arc::new(std::sync::Mutex::new(hang));
        let hangs = || {
            let hang = Arc::clone(&hang);
            move || {
                let _ = hang.lock().unwrap().recv();
                Ok(())
            }
        };
        let tasks = [(Part::Api, 12), (Part::Driver, 5), (Part::Collection, 2)];
        for (part, limit) in tasks {
            let took = seconds_of(stopping.step::<()>(part, pending())).await;
            assert_eq!(took, limit, "{part}");
        }
        for (part, limit) in [
            (Part::Scan, 3),
            (Part::StateWriter, 8),
            (Part::Loader, 1),
            (Part::Store, 5),
        ] {
            let took = seconds_of(stopping.thread(part, hangs())).await;
            assert_eq!(took, limit, "{part}");
        }
        assert_eq!(seconds_of(stopping.journal(hangs())).await, 12);
        drop(go_on);
        let given_up = |(_, end): &(Part, StepEnd)| *end == StepEnd::TookTooLong;
        assert_eq!(stopping.steps.len(), 8);
        assert!(stopping.steps.iter().all(given_up), "{:?}", stopping.steps);
    }

    /// What runs where it may block cannot be cut off once it has begun, such as a call to a disk that hangs.
    #[tokio::test(start_paused = true)]
    async fn a_path_that_goes_on_when_it_is_cut_off_is_given_up_after_two_seconds() {
        let (_building, mut node) = Building::with_node().await;
        let mut authority = node.node.parts.authority.take().unwrap();
        let (go_on, hang) = mpsc::channel::<()>();
        let (begins, begun) = oneshot::channel();
        let hangs = move || {
            let _ = begins.send(());
            let _ = hang.recv();
            Ok(())
        };
        authority.path = Some(Task {
            running: spawn_blocking(hangs),
            ended: None,
            on: PhantomData,
        });
        // One that no thread has taken yet is over as soon as it is cut off.
        begun.await.unwrap();
        let mut stopping = stopping();
        let took = seconds_of(stopping.authority(authority, None)).await;
        drop(go_on);
        assert_eq!(took, 2);
        let given_up = (Part::Commands, StepEnd::TookTooLong);
        assert_eq!(stopping.steps, [given_up]);
    }

    /// A recorder whose thread never ends.
    struct Hangs;

    impl Service for Hangs {
        fn give_up(&mut self) {}

        fn start(&mut self, _: Heartbeat) -> Start {
            panic!("nobody starts another one")
        }
    }

    impl Running for Hangs {
        fn begin(&self) {}

        fn has_ended(&self) -> bool {
            false
        }

        fn stop(self: Box<Self>) -> End {
            Box::pin(pending())
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_recorder_that_hangs_and_the_count_of_its_events_that_hangs_too_have_one_limit() {
        let mut stopping = stopping();
        let _heartbeat = stopping.supervisor.watch(Part::Recorder, specs::RECORDER);
        let supervisor = &stopping.supervisor;
        supervisor.serves(Part::Recorder, Hangs, Box::new(Hangs));
        let (go_on, hang) = mpsc::channel::<()>();
        let counts = move || {
            let _ = hang.recv();
            recorder::Stopped::default()
        };
        let took = seconds_of(stopping.recorder(counts)).await;
        drop(go_on);
        assert_eq!(took, specs::RECORDER.stop_limit.as_secs());
        let given_up = (Part::Recorder, StepEnd::TookTooLong);
        assert_eq!(stopping.steps, [given_up]);
    }

    /// The recorder itself has stopped in order here.
    #[tokio::test(start_paused = true)]
    async fn a_stop_that_cannot_count_the_events_that_wait_is_not_in_order_and_says_so() {
        let (_building, node) = Building::with_node().await;
        let mut stopping = Stopping {
            supervisor: node.node.parts.supervisor,
            ended: None,
            steps: Vec::new(),
        };
        assert_eq!(stopping.recorder(|| panic!("a bug")).await, None);
        let steps = &*stopping.steps;
        assert!(
            matches!(steps, [(Part::Recorder, StepEnd::NotStored(_))]),
            "{steps:?}"
        );
        // The recorder is gone now, and the step before is that of another part.
        stopping.steps = vec![(Part::Scan, StepEnd::InOrder)];
        assert_eq!(stopping.recorder(|| panic!("a bug")).await, None);
        assert_eq!(stopping.steps, [(Part::Scan, StepEnd::InOrder)]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_stop_says_that_events_or_frames_are_lost_and_nothing_when_none_are() {
        for (unstored, frames_lost) in [(0, 0), (1, 0), (0, 1), (2, 3)] {
            let log = Log::new();
            let mut stopping = stopping();
            let lost = recorder::Stopped {
                unstored,
                frames_lost,
            };
            assert_eq!(stopping.recorder(move || lost).await, Some(lost));
            let says = format!(
                "ERROR the store does not have every fault event unstored={unstored} frames_lost={frames_lost}"
            );
            let expected = Vec::from_iter((lost != recorder::Stopped::default()).then_some(says));
            assert_eq!(log.with(""), expected);
            // No recorder runs, so there was nothing to stop.
            assert_eq!(stopping.steps, []);
        }
    }

    #[tokio::test]
    async fn a_panic_while_the_last_entry_is_written_is_told_as_no_entry() {
        let mut stopping = stopping();
        stopping.journal(|| panic!("a bug")).await;
        let why = "it died of a panic: \"a bug\"".to_owned();
        assert_eq!(stopping.steps, [(Part::Journal, StepEnd::NotStored(why))]);
    }
}
