//! The task of one network, and who watches over it.
//!
//! The task opens the link and reads the watched points until the link fails. The supervisor starts
//! it again after a wait that doubles with each failure. What is watched, and by whom, is on the
//! [`Board`], so a failure costs time and no points.

use std::any::Any;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bacnet_ops::limits::RequestLimits;
use bacnet_transport::port::TransportPort;
use bacnet_types::error::Error;
use tokio::sync::oneshot;
use tokio::task::{JoinError, JoinSet};
use tokio::time::{Instant, sleep, sleep_until};

use super::board::{Board, Which};
use super::connection::{Connection, Why, own_text};
use crate::contract::{Cause, Failure, FailureKind, Operation};

/// The wait before the first start after a failure, and the longest one. A task that ran for as long
/// as the longest wait begins with the first again.
pub(super) const FIRST_WAIT: Duration = Duration::from_secs(1);
pub(super) const LONGEST_WAIT: Duration = Duration::from_secs(60);

pub(super) struct Network<T: TransportPort + 'static> {
    pub(super) board: Board,
    /// The pace of all requests. It is kept over a restart, so that one does not buy more of them.
    limits: Arc<RequestLimits>,
    connection: Mutex<Option<Arc<Connection<T>>>>,
}

impl<T: TransportPort + 'static> Network<T> {
    pub(super) fn new(board: Board) -> Self {
        let per_second = board.settings.limits.requests_per_second;
        Self {
            board,
            limits: Arc::new(RequestLimits::new(per_second)),
            connection: Mutex::new(None),
        }
    }

    /// The open link, if there is one.
    pub(super) fn connection(&self) -> Option<Arc<Connection<T>>> {
        self.slot().clone()
    }

    fn slot(&self) -> MutexGuard<'_, Option<Arc<Connection<T>>>> {
        // A pointer is whole after any panic.
        self.connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    async fn close(&self) {
        let connection = self.slot().take();
        if let Some(connection) = connection {
            connection.close().await;
        }
    }
}

/// Runs the network until `stop` is sent or dropped. `connect` makes a new transport for each start.
pub(super) async fn supervise<T, C>(
    network: Arc<Network<T>>,
    connect: C,
    mut stop: oneshot::Receiver<()>,
) where
    T: TransportPort + 'static,
    C: Fn() -> Result<T, Error> + Send + Sync + 'static,
{
    let connect = Arc::new(connect);
    // It also runs when this task is aborted.
    let _end = End(&network);
    let mut wait = FIRST_WAIT;
    loop {
        network.board.starting();
        let began = network.board.clock.now().monotonic();
        let mut task = JoinSet::new();
        task.spawn(run(Arc::clone(&network), Arc::clone(&connect)));
        let ended = tokio::select! {
            biased;
            _ = &mut stop => {
                task.shutdown().await;
                network.close().await;
                return;
            }
            ended = task.join_next() => ended,
        };
        let (kind, text) = match ended {
            Some(Err(error)) => (FailureKind::Panicked, panic_text(error)),
            Some(Ok(text)) => (FailureKind::Link, text),
            None => (FailureKind::Link, String::new()),
        };
        let at = network.board.clock.now();
        let ran = at.monotonic().checked_duration_since(began);
        if ran.is_some_and(|ran| ran >= LONGEST_WAIT) {
            wait = FIRST_WAIT;
        }
        // The points go down before anything else is waited for.
        network.board.failed(Failure { at, kind, text }, wait);
        network.close().await;
        tokio::select! {
            biased;
            _ = &mut stop => return,
            () = sleep(wait) => {}
        }
        wait = (wait * 2).min(LONGEST_WAIT);
    }
}

/// Leaves the board as a network that was stopped, however its task ended.
struct End<'a, T: TransportPort + 'static>(&'a Network<T>);

impl<T: TransportPort + 'static> Drop for End<'_, T> {
    fn drop(&mut self) {
        self.0.board.stopped();
        self.0.slot().take();
    }
}

/// What a panic said, bounded.
fn panic_text(error: JoinError) -> String {
    let Ok(panic) = error.try_into_panic() else {
        return String::new();
    };
    let panic: &dyn Any = &*panic;
    let text = panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str));
    own_text(&text.unwrap_or("the panic says nothing"))
}

/// Opens the link and reads over it until it fails. Gives the error's text.
async fn run<T, C>(network: Arc<Network<T>>, connect: Arc<C>) -> String
where
    T: TransportPort + 'static,
    C: Fn() -> Result<T, Error>,
{
    let board = &network.board;
    let transport = match connect() {
        Ok(transport) => transport,
        Err(error) => return own_text(&error),
    };
    let limits = Arc::clone(&network.limits);
    let connection = match Connection::open(transport, &board.settings, limits).await {
        Ok(connection) => Arc::new(connection),
        Err(error) => return own_text(&error),
    };
    *network.slot() = Some(Arc::clone(&connection));
    board.started();
    match collect(board, &connection).await {
        Err(LinkFailed(text)) => text,
    }
}

/// The text of the error that ended the collection.
struct LinkFailed(String);

/// Reads all watched points at every poll interval, and points that are new as soon as they come. A
/// device that is lost is asked for one part of its points at a growing distance, and read whole as
/// soon as it answers.
async fn collect<T: TransportPort + 'static>(
    board: &Board,
    connection: &Connection<T>,
) -> Result<std::convert::Infallible, LinkFailed> {
    let limits = board.settings.limits;
    let mut next = Instant::now();
    let mut probe_wait = limits.poll_interval;
    let mut is_lost = false;
    loop {
        let is_due = tokio::select! {
            biased;
            () = sleep_until(next) => true,
            () = board.news.notified() => false,
        };
        let which = if is_due || is_lost {
            Which::All
        } else {
            Which::Unread
        };
        let was_lost = is_lost;
        is_lost = !read_round(board, connection, which, was_lost).await?;
        let now = Instant::now();
        if is_lost {
            if !was_lost {
                probe_wait = limits.poll_interval;
            } else if is_due {
                probe_wait = (probe_wait * 2).min(limits.longest_probe_wait);
            }
            next = now + probe_wait;
        } else if was_lost {
            next = now + limits.poll_interval;
        } else if is_due {
            let planned = next + limits.poll_interval;
            board.round_done(planned < now);
            next = planned.max(now);
        }
    }
}

/// Reads the points once, call by call. Gives whether the device is there at the end.
async fn read_round<T: TransportPort + 'static>(
    board: &Board,
    connection: &Connection<T>,
    which: Which,
    mut is_lost: bool,
) -> Result<bool, LinkFailed> {
    let targets = board.targets(which);
    for part in connection.calls(&targets) {
        let operation = if is_lost {
            Operation::Probe
        } else {
            Operation::Poll
        };
        let read = connection.read(board, part, Cause::Collection, operation);
        match read.await {
            Ok(answer) => {
                is_lost = false;
                board.answered(answer.at, answer.exchange, part, answer.samples);
            }
            Err(failed) if failed.why == Why::Link => return Err(LinkFailed(failed.text)),
            Err(failed) => {
                let missed = board.missed(failed.at, failed.exchange, part, failed.text);
                let is_another = failed.why == Why::WrongDevice;
                if is_lost || is_another || missed >= board.settings.limits.misses_before_offline {
                    board.lost(failed.why.down(missed));
                    return Ok(false);
                }
            }
        }
    }
    Ok(!is_lost)
}
