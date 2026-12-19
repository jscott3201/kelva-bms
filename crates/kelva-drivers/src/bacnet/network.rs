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

use super::board::{Blame, Board, Round, Target, Which};
use super::connection::{Connection, Why, own_text};
use super::settings::Limits;
use crate::contract::{Cause, DownReason, Failure, FailureKind, Operation};

/// The wait before the first start after a failure, and the longest one. A task that ran for as long
/// as the longest wait begins with the first again.
pub(super) const FIRST_WAIT: Duration = Duration::from_secs(1);
pub(super) const LONGEST_WAIT: Duration = Duration::from_secs(60);

pub(super) struct Network<T: TransportPort + 'static> {
    pub(super) board: Board,
    /// The pace of all requests. It is kept over a restart, so that one does not buy more of them.
    limits: Arc<RequestLimits>,
    link: Mutex<Link<T>>,
}

/// The link of a network, for whoever makes a call.
enum Link<T: TransportPort + 'static> {
    Closed,
    Open(Arc<Connection<T>>),
    /// The driver was stopped. No link is opened any more.
    Ended,
}

impl<T: TransportPort + 'static> Network<T> {
    pub(super) fn new(board: Board) -> Self {
        let per_second = board.settings.limits.requests_per_second;
        Self {
            board,
            limits: Arc::new(RequestLimits::new(per_second)),
            link: Mutex::new(Link::Closed),
        }
    }

    /// The open link, if there is one.
    pub(super) fn connection(&self) -> Option<Arc<Connection<T>>> {
        match &*self.link() {
            Link::Open(connection) => Some(Arc::clone(connection)),
            Link::Closed | Link::Ended => None,
        }
    }

    fn link(&self) -> MutexGuard<'_, Link<T>> {
        // A pointer is whole after any panic.
        self.link.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes the new link into use, unless the driver was stopped while it opened.
    fn put(&self, connection: Arc<Connection<T>>) -> bool {
        let mut link = self.link();
        let is_wanted = !matches!(*link, Link::Ended);
        if is_wanted {
            *link = Link::Open(connection);
        }
        is_wanted
    }

    async fn close(&self) {
        let open = {
            let mut link = self.link();
            match &*link {
                Link::Open(connection) => {
                    let connection = Arc::clone(connection);
                    *link = Link::Closed;
                    Some(connection)
                }
                Link::Closed | Link::Ended => None,
            }
        };
        if let Some(connection) = open {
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

/// Leaves the board as a network that was stopped, however its task ended. The task that reads may
/// still run for a moment on another thread when the supervisor is dropped. Nothing that it does then
/// changes the board or opens a link.
struct End<'a, T: TransportPort + 'static>(&'a Network<T>);

impl<T: TransportPort + 'static> Drop for End<'_, T> {
    fn drop(&mut self) {
        self.0.board.stopped();
        *self.0.link() = Link::Ended;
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
///
/// While the device is silent it also closes the link now and then and opens it again. The points
/// and the distance between two probes stay as they are.
async fn run<T, C>(network: Arc<Network<T>>, connect: Arc<C>) -> String
where
    T: TransportPort + 'static,
    C: Fn() -> Result<T, Error>,
{
    let board = &network.board;
    let mut plan = Plan::new(&board.settings.limits);
    // Kept while the link is closed, so that no call meets a closed one.
    let mut turns = None;
    loop {
        let transport = match connect() {
            Ok(transport) => transport,
            Err(error) => return own_text(&error),
        };
        let limits = Arc::clone(&network.limits);
        let connection = match Connection::open(transport, &board.settings, limits).await {
            Ok(connection) => Arc::new(connection),
            Err(error) => return own_text(&error),
        };
        if !network.put(Arc::clone(&connection)) {
            return String::new();
        }
        if turns.take().is_some() {
            board.reopened();
        } else {
            board.started();
        }
        tokio::select! {
            biased;
            () = connection.went_deaf() => return String::from("the link no longer receives"),
            end = collect(board, &connection, &mut plan) => match end {
                Ok(Silent) => {}
                Err(LinkFailed(text)) => return text,
            },
        }
        turns = Some(board.turns.all().await);
        network.close().await;
    }
}

/// The text of the error that ended the collection.
struct LinkFailed(String);

/// The device has been silent for long, and it is time to see whether a new link hears it.
struct Silent;

/// When the next reads are due.
struct Plan {
    next: Instant,
    /// The distance between two probes of a lost device.
    probe_wait: Duration,
}

impl Plan {
    fn new(limits: &Limits) -> Self {
        Self {
            next: Instant::now(),
            probe_wait: limits.poll_interval,
        }
    }
}

/// Reads all watched points at every poll interval, and points that are new as soon as they come. A
/// device that is lost is asked for one point at a growing distance, and read whole as soon as it
/// answers.
async fn collect<T: TransportPort + 'static>(
    board: &Board,
    connection: &Connection<T>,
    plan: &mut Plan,
) -> Result<Silent, LinkFailed> {
    let limits = board.settings.limits;
    let opened = Instant::now();
    loop {
        let is_due = tokio::select! {
            biased;
            () = sleep_until(plan.next) => true,
            () = board.news.notified() => false,
        };
        let lost = board.lost();
        let was_lost = lost.is_some();
        let is_silent = matches!(
            lost,
            Some(DownReason::NoAnswer { .. } | DownReason::NoRoute)
        );
        if is_due && is_silent && opened.elapsed() >= limits.longest_probe_wait {
            return Ok(Silent);
        }
        let (which, began) = match (is_due, was_lost) {
            (true, false) => (Which::All, plan.next),
            (false, false) => (Which::Unread, Instant::now()),
            (_, true) => (Which::All, Instant::now()),
        };
        read_round(board, connection, which, began + limits.poll_interval).await?;
        let now = Instant::now();
        if board.lost().is_some() {
            if !was_lost {
                plan.probe_wait = limits.poll_interval;
            } else if is_due {
                plan.probe_wait = (plan.probe_wait * 2).min(limits.longest_probe_wait);
            }
            plan.next = now + plan.probe_wait;
        } else if was_lost {
            plan.next = now + limits.poll_interval;
        } else if is_due {
            let planned = plan.next + limits.poll_interval;
            board.round_done(planned < now);
            plan.next = planned.max(now);
        }
    }
}

/// Reads the points once, call by call.
///
/// The points whose last call was answered come first. The device may have stopped since it answered
/// one of those calls, so the next one without an answer speaks against the device, and any more
/// against their points.
///
/// The other points wait for a proof that the device is there: an answer in this round, or else one to
/// a call for a single point of theirs. What is not answered after that is not the device's silence
/// but speaks against the points of the call. At least one call of them is made, and more only while
/// one without an answer ends before `due`, when the next round begins.
async fn read_round<T: TransportPort + 'static>(
    board: &Board,
    connection: &Connection<T>,
    which: Which,
    due: Instant,
) -> Result<(), LinkFailed> {
    let Round { sound, doubtful } = board.round(which);
    let most_points = board.most_points();
    let (mut is_there, mut blame) = (false, Blame::Device);
    for part in connection.calls(&sound, most_points) {
        match ask(board, connection, &part, blame).await? {
            Reply::Answered => is_there = true,
            Reply::Missed if is_there => blame = Blame::Points,
            Reply::Missed => {}
            Reply::Lost => return Ok(()),
        }
    }
    let mut rest = &doubtful[..];
    if !is_there {
        let Some((first, others)) = doubtful.split_first() else {
            return Ok(());
        };
        rest = others;
        if ask(board, connection, &[*first], Blame::Device).await? != Reply::Answered {
            return Ok(());
        }
    }
    let limits = &board.settings.limits;
    let limit = limits.misses_before_offline;
    let (alone, together): (Vec<_>, Vec<_>) = rest.iter().partition(|one| one.missed >= limit);
    let mut calls = connection.calls(&together, most_points);
    calls.extend(alone.into_iter().map(|target| vec![target]));
    // Whichever waits longest comes first, so that none is put off by others for ever.
    calls.sort_by_key(|part| part.iter().map(|target| target.last).min());
    for (number, part) in calls.iter().enumerate() {
        if number > 0 && Instant::now() + limits.request_timeout > due {
            break;
        }
        if ask(board, connection, part, Blame::Points).await? == Reply::Lost {
            break;
        }
    }
    Ok(())
}

/// What came of one call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reply {
    Answered,
    Missed,
    /// Nothing usable came, and the device is lost.
    Lost,
}

/// Reads `part` in one call and tells the board what came of it.
async fn ask<T: TransportPort + 'static>(
    board: &Board,
    connection: &Connection<T>,
    part: &[Target],
    blame: Blame,
) -> Result<Reply, LinkFailed> {
    let operation = if board.lost().is_some() {
        Operation::Probe
    } else {
        Operation::Poll
    };
    let call = board.begin(Some(board.settings.device), Cause::Collection, operation);
    match connection.read(board, call, part).await {
        Ok(answer) => {
            board.answered(answer, part);
            Ok(Reply::Answered)
        }
        Err(failed) if failed.why == Why::Link => Err(LinkFailed(failed.text)),
        Err(failed) if board.missed(&failed, part, blame) => Ok(Reply::Lost),
        Err(_) => Ok(Reply::Missed),
    }
}
