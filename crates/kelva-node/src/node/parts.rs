//! The parts that run, and how they are stopped.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use kelva_base::store::Store;
use kelva_drivers::contract::{DriverTask, ReadHalf};
use kelva_faults::recorder::{self, Monitor, Recording};
use kelva_points::command::{Commands, Writer};
use kelva_runtime::scan::ScanThread;
use tokio::sync::oneshot;
use tokio::task::{JoinError, JoinHandle, spawn_blocking};
use tokio::time::{Instant, timeout};
use tracing::{error, info, warn};

use super::claims::{ClaimLeft, PathEnded, release_all};
use super::lock::StoreLock;
use super::{Ended, Part, StepEnd, Stopped};

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

/// How long the whole stop takes at most. A service manager gives a minute and a half before it kills.
const WHOLE: Duration = seconds(60);

/// It ends by itself within ten seconds: five for the requests that run and five for a disk that hangs.
const API: Duration = seconds(12);

/// It finishes one frame, which takes microseconds.
const SCAN: Duration = seconds(3);

/// It stores what waits. Another connection can keep the store busy for five seconds, for the try that runs and for
/// the last one.
const RECORDER: Duration = seconds(12);

/// A device that answers lets go of a value within a fraction of a second. Each claim takes its turn.
const CLAIMS: Duration = seconds(30);

/// It ends when it is told to, unless it is at a call to the disk, which goes on by itself.
const PATH: Duration = seconds(2);

const DRIVER: Duration = seconds(5);

/// It ends with the driver.
const COLLECTION: Duration = seconds(2);

/// The last connection empties the log into the file.
const STORE: Duration = seconds(5);

/// The parts that were started and not stopped yet.
#[derive(Default)]
pub(super) struct Parts {
    pub(super) lock: Option<StoreLock>,
    pub(super) store: Option<Store>,
    pub(super) driver: Option<RunningDriver>,
    pub(super) authority: Option<Authority>,
    pub(super) collection: Option<Task>,
    pub(super) recording: Option<Recorded>,
    pub(super) scan: Option<ScanThread>,
    pub(super) api: Option<Api>,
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
    pub(super) commands: Commands,
    /// Who releases the claims at the stop.
    pub(super) by: Writer,
    /// The one command path. It never ends by itself. `None` until it runs.
    pub(super) path: Option<Task>,
}

/// The recorder, and what it says about the rule.
pub(super) struct Recorded {
    pub(super) recording: Recording,
    pub(super) monitor: Monitor,
}

/// The API.
pub(super) struct Api {
    pub(super) stop: oneshot::Sender<()>,
    pub(super) task: Task,
}

/// A task of a part. It is cut off when this is dropped, so nothing of a node goes on without it.
#[derive(Debug)]
pub(super) struct Task {
    running: JoinHandle<Result<(), String>>,
    ended: Option<Result<(), String>>,
}

impl Task {
    pub(super) fn spawn(work: impl Future<Output = Result<(), String>> + Send + 'static) -> Self {
        Self {
            running: tokio::spawn(work),
            ended: None,
        }
    }

    /// Waits for the end of the task, and says the same each time that it is asked. An error says why the task did
    /// not come to its own end, or what it ended with.
    pub(super) async fn end(&mut self) -> Result<(), String> {
        if self.ended.is_none() {
            let ended = (&mut self.running).await;
            self.ended = Some(ended.map_err(cause_of).flatten());
        }
        self.ended.clone().unwrap_or(Ok(()))
    }

    /// Ends the task wherever it is.
    pub(super) fn cut_off(&self) {
        self.running.abort();
    }
}

impl Drop for Task {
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
    /// Stops what runs, in the order that the [module above](super) gives.
    pub(super) async fn stop(self) -> Stopped {
        let mut stopping = Stopping {
            until: Instant::now() + WHOLE,
            ended: self.ended,
            steps: Vec::new(),
        };
        let mut stopped = Stopped::default();
        if let Some(Api { stop, mut task }) = self.api {
            let _ = stop.send(());
            stopping.step(Part::Api, API, task.end()).await;
        }
        if let Some(scan) = self.scan {
            let stop = move || scan.stop().map_err(|died| died.to_string());
            stopping.thread(Part::Scan, SCAN, stop).await;
        }
        if let Some(Recorded { recording, .. }) = self.recording {
            let stop = move || recording.stop().map_err(|died| died.to_string());
            stopped.events = stopping.thread(Part::Recorder, RECORDER, stop).await;
            tell_of_lost_events(stopped.events);
        }
        if let Some(authority) = self.authority {
            let read = self.driver.as_ref().map(|driver| Arc::clone(&driver.read));
            stopped.claims = stopping.authority(authority, read).await;
        }
        if let Some(RunningDriver { read, task }) = self.driver {
            drop(read);
            let stop = async {
                task.stop().await;
                Ok(())
            };
            stopping.step(Part::Driver, DRIVER, stop).await;
        }
        if let Some(mut collection) = self.collection {
            let end = collection.end();
            stopping.step(Part::Collection, COLLECTION, end).await;
        }
        if let Some(store) = self.store {
            let close = move || {
                drop(store);
                Ok(())
            };
            stopping.thread(Part::Store, STORE, close).await;
        }
        stopped.lock = self.lock;
        stopped.steps = stopping.steps;
        stopped
    }
}

/// Says what is missing in the store at the end. The next start cannot know of it.
fn tell_of_lost_events(events: Option<recorder::Stopped>) {
    let recorder::Stopped {
        unstored,
        frames_lost,
    } = events.unwrap_or_default();
    if unstored > 0 || frames_lost > 0 {
        error!(
            unstored,
            frames_lost, "the store does not have every fault event"
        );
    }
}

/// A stop that is going on.
struct Stopping {
    /// When it has to be over.
    until: Instant,
    /// The part that had ended before. Some parts do not say so themselves.
    ended: Option<Ended>,
    steps: Vec<(Part, StepEnd)>,
}

impl Stopping {
    /// Waits until `work` has ended the part, for `limit` at most. An error of `work` says why the part had ended
    /// before.
    async fn step<T>(
        &mut self,
        part: Part,
        limit: Duration,
        work: impl Future<Output = Result<T, String>>,
    ) -> Option<T> {
        let left = self.until.saturating_duration_since(Instant::now());
        let (end, done) = match timeout(limit.min(left), work).await {
            Ok(Ok(done)) => (StepEnd::InOrder, Some(done)),
            Ok(Err(why)) => (StepEnd::Died(why), None),
            Err(_) => (StepEnd::TookTooLong, None),
        };
        let end = match &self.ended {
            Some(ended) if ended.part == part => StepEnd::Died(ended.cause.clone()),
            _ => end,
        };
        match &end {
            StepEnd::InOrder => info!(%part, "stopped"),
            StepEnd::Died(cause) => error!(%part, cause, "it had ended before it was stopped"),
            StepEnd::TookTooLong => error!(%part, "it did not stop in time, and is given up"),
        }
        self.steps.push((part, end));
        done
    }

    /// Runs `work`, which stops a thread and waits for it, where it may block.
    async fn thread<T: Send + 'static>(
        &mut self,
        part: Part,
        limit: Duration,
        work: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> Option<T> {
        let work = async { spawn_blocking(work).await.map_err(cause_of).flatten() };
        self.step(part, limit, work).await
    }

    /// Releases every claim and ends the command path. Gives the claims that are not over.
    async fn authority(
        &mut self,
        authority: Authority,
        driver: Option<Arc<dyn ReadHalf>>,
    ) -> Vec<ClaimLeft> {
        let Authority { commands, by, path } = authority;
        let Some(mut path) = path else {
            // It never ran, so the ledger is as the start has found it.
            return Vec::new();
        };
        let left = self.until.saturating_duration_since(Instant::now());
        let claims = commands.open_claims().len();
        if claims > 0 {
            info!(claims, "releasing every claim that is open");
        }
        let release = async {
            match driver {
                Some(driver) => release_all(&commands, &by, &*driver).await,
                None => Ok(()),
            }
        };
        // When this takes too long, the claims that are left say so.
        let released = timeout(CLAIMS.min(left), release).await;
        path.cut_off();
        let end = async {
            let ended = path.end().await;
            match released {
                Ok(Err(PathEnded)) => ended.and(Err(ENDED.to_owned())),
                _ => Ok(()),
            }
        };
        self.step(Part::Commands, PATH, end).await;
        // What it has in memory is there after its end too.
        let open = commands.open_claims();
        for claim in &open {
            let (id, point, state) = (claim.id, claim.point, claim.state.code());
            if claim.is_recorded {
                warn!(claim = %id, %point, state, "a claim is not released; the next start goes on with it");
            } else {
                error!(
                    claim = %id, %point, state,
                    "a claim is not released, and the store does not know how it stands; look at the point"
                );
            }
        }
        open.into_iter().map(ClaimLeft::from).collect()
    }
}

/// The cause of a part that ended without an error, although it never does.
pub(super) const ENDED: &str = "it ended by itself";

/// Why a task did not come to its own end.
pub(super) fn cause_of(error: JoinError) -> String {
    let Ok(panic) = error.try_into_panic() else {
        return "it was cut off".to_owned();
    };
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
