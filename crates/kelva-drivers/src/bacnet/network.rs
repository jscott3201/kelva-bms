//! The task of one network, and who watches over it.
//!
//! The task opens the link and reads the watched points until the link fails. The supervisor starts
//! it again after a wait that doubles with each failure. What is watched, and by whom, is on the
//! [`Board`], so a failure costs time and no points.

use std::any::Any;
use std::future::pending;
use std::mem;
use std::ops::ControlFlow;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bacnet_ops::limits::RequestLimits;
use bacnet_transport::port::TransportPort;
use bacnet_types::error::Error;
use kelva_base::id::PointId;
use tokio::sync::{oneshot, watch};
use tokio::task::{JoinError, JoinSet};
use tokio::time::{Instant, sleep, sleep_until, timeout};

use super::board::{AllTurns, Blame, Board, InLine, Round, Target, Verdict, Wants, Which};
use super::connection::{Answer, Connection, Failed, OPENING, Why, no_longer_receives, own_text};
use super::settings::Limits;
use crate::contract::{Cause, Failure, FailureKind, Operation};

/// The wait before the first start after a failure, and the longest one. A task that ran for as long
/// as the longest wait begins with the first again.
pub(super) const FIRST_WAIT: Duration = Duration::from_secs(1);
pub(super) const LONGEST_WAIT: Duration = Duration::from_secs(60);

pub(super) struct Network<T: TransportPort + 'static> {
    pub(super) board: Board,
    /// The pace of all requests. It is kept over a restart, so that one does not buy more of them.
    limits: Arc<RequestLimits>,
    link: Mutex<Link<T>>,
    /// True once the driver is stopped.
    end_of_calls: watch::Sender<bool>,
}

/// What tells a call that the driver is stopped.
pub(super) struct End(watch::Receiver<bool>);

impl End {
    /// Whether the driver is stopped.
    pub(super) fn is_here(&self) -> bool {
        *self.0.borrow()
    }

    /// Waits until the driver is stopped. From then on it returns at once, each time.
    pub(super) async fn came(&mut self) {
        // It fails when the network is gone, and then the driver is too.
        let _ = self.0.wait_for(|is_ended| *is_ended).await;
    }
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
            end_of_calls: watch::Sender::new(false),
        }
    }

    /// Ends the driver for good: the board stays as it is, no link is opened any more, and every call
    /// that was made for a caller ends. Gives the link that was open, for whoever can wait until it is
    /// closed. It closes by itself when the last call has let go of it.
    fn end(&self) -> Option<Arc<Connection<T>>> {
        self.board.stopped();
        let link = mem::replace(&mut *self.link(), Link::Ended);
        self.end_of_calls.send_replace(true);
        match link {
            Link::Open(connection) => Some(connection),
            Link::Closed | Link::Ended => None,
        }
    }

    /// What tells whoever makes a call that the driver is stopped, however often it asks.
    pub(super) fn end_of_calls(&self) -> End {
        End(self.end_of_calls.subscribe())
    }

    /// The open link, if there is one.
    pub(super) fn connection(&self) -> Option<Arc<Connection<T>>> {
        match &*self.link() {
            Link::Open(connection) => Some(Arc::clone(connection)),
            Link::Closed | Link::Ended => None,
        }
    }

    /// Whether the driver was stopped. Until then, whoever had a link and finds none in its next turn has lost it to
    /// a failure: while one is closed for a new one, nobody has a turn.
    pub(super) fn is_ended(&self) -> bool {
        matches!(&*self.link(), Link::Ended)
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

/// The task of the driver: it runs the network until `stop` is sent or dropped. `connect` makes a new
/// transport for each start.
///
/// However the task ends, the driver ends with it, also when the task is dropped before it ran at all.
pub(super) fn supervise<T, C>(
    network: Arc<Network<T>>,
    connect: C,
    stop: oneshot::Receiver<()>,
) -> impl Future<Output = ()> + Send + 'static
where
    T: TransportPort + 'static,
    C: Fn() -> Result<T, Error> + Send + Sync + 'static,
{
    // Made before the task is, because nothing in the task runs before its first poll.
    let end = Ending(network);
    async move {
        tokio::select! {
            biased;
            () = watch_over(&end.0, Arc::new(connect), stop) => {}
            never = end.0.board.leave_copies() => match never {},
        }
    }
}

async fn watch_over<T, C>(
    network: &Arc<Network<T>>,
    connect: Arc<C>,
    mut stop: oneshot::Receiver<()>,
) where
    T: TransportPort + 'static,
    C: Fn() -> Result<T, Error> + Send + Sync + 'static,
{
    let mut wait = FIRST_WAIT;
    loop {
        network.board.starting();
        let began = network.board.clock.now().monotonic();
        let mut task = JoinSet::new();
        task.spawn(run(Arc::clone(network), Arc::clone(&connect)));
        let ended = tokio::select! {
            biased;
            _ = &mut stop => {
                task.shutdown().await;
                if let Some(connection) = network.end() {
                    connection.close().await;
                }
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
            () = network.board.heartbeat.while_idle(sleep(wait)) => {}
        }
        wait = (wait * 2).min(LONGEST_WAIT);
    }
}

/// Ends the driver however its task ends. The task that reads may still run for a moment on another
/// thread when the supervisor is dropped. Nothing that it does then changes the board or opens a link.
struct Ending<T: TransportPort + 'static>(Arc<Network<T>>);

impl<T: TransportPort + 'static> Drop for Ending<T> {
    fn drop(&mut self) {
        self.0.end();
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
/// and the distance between two probes stay as they are. No other call is cut off by that.
async fn run<T, C>(network: Arc<Network<T>>, connect: Arc<C>) -> String
where
    T: TransportPort + 'static,
    C: Fn() -> Result<T, Error>,
{
    let board = &network.board;
    let mut plan = Plan::new(&board.settings.limits);
    // Kept while the link is closed, so that no call meets a closed one.
    let mut quiet = None;
    loop {
        let transport = match connect() {
            Ok(transport) => transport,
            Err(error) => return own_text(&error),
        };
        let limits = Arc::clone(&network.limits);
        let opens = timeout(
            OPENING,
            Connection::open(transport, &board.settings, limits),
        );
        let connection = match board.heartbeat.while_asking(OPENING, opens).await {
            Ok(Ok(connection)) => Arc::new(connection),
            Ok(Err(error)) => return own_text(&error),
            Err(_) => return String::from("the link did not open in time"),
        };
        if !network.put(Arc::clone(&connection)) {
            return String::new();
        }
        if quiet.take().is_some() {
            board.reopened();
        } else {
            board.started();
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "how long the link has been open, on Tokio's clock"
        )]
        let opened = Instant::now();
        let reads = collect(board, &connection, &mut plan, opened);
        quiet = match until_it_fails(&connection, reads).await {
            Ok(quiet) => Some(quiet),
            Err(LinkFailed(text)) => return text,
        };
        network.close().await;
    }
}

/// What `reads` over `connection` end with, or why the link failed.
///
/// A read under way sees the end of the link too, and its record says that the link failed.
async fn until_it_fails<T: TransportPort + 'static, V>(
    connection: &Connection<T>,
    reads: impl Future<Output = Result<V, LinkFailed>>,
) -> Result<V, LinkFailed> {
    match connection.while_it_hears(reads).await {
        Err(end) => Err(LinkFailed(no_longer_receives(end))),
        Ok(Ok(done)) => Ok(done),
        // When the link hears nothing any more, every request fails for that, and the reason says more.
        Ok(Err(LinkFailed(text))) => {
            let end = connection.client.receive_end();
            Err(LinkFailed(end.map_or(text, no_longer_receives)))
        }
    }
}

/// The text of the error that ended the collection.
struct LinkFailed(String);

/// Nobody makes a call while this is kept: the turns of all that read, and the place of one that is alone
/// in the line before the device.
struct Quiet<'a>(#[expect(dead_code, reason = "it is kept")] (AllTurns<'a>, InLine));

/// When the next reads are due.
struct Plan {
    next: Instant,
    /// The distance between two probes of a lost device.
    probe_wait: Duration,
}

impl Plan {
    #[expect(
        clippy::disallowed_methods,
        reason = "when the first round of reads is due, on Tokio's clock"
    )]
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
///
/// When a lost device leaves one more probe unanswered over a link that was `opened` long ago, it is
/// time to see whether a new link hears it. That waits until no other call is under way. The reads do
/// not wait for that, because a call may take long: they go on over the old link, and when the device
/// answers there, the link stays. Otherwise this ends between two reads, with every turn. It then also
/// waits for the writes that stand in the line. They are few, and end soon at a device that is lost.
async fn collect<'a, T: TransportPort + 'static>(
    board: &'a Board,
    connection: &Connection<T>,
    plan: &mut Plan,
    opened: Instant,
) -> Result<Quiet<'a>, LinkFailed> {
    let limits = board.settings.limits;
    let mut waiting = None;
    loop {
        let all = async {
            match &mut waiting {
                Some(all) => Pin::as_mut(all).await,
                None => pending().await,
            }
        };
        let next = async {
            tokio::select! {
                biased;
                () = sleep_until(plan.next) => ControlFlow::Continue(true),
                () = board.news.notified() => ControlFlow::Continue(false),
                all = all => ControlFlow::Break(all),
            }
        };
        let is_due = match board.heartbeat.while_idle(next).await {
            ControlFlow::Continue(is_due) => is_due,
            ControlFlow::Break(all) => {
                let alone = board.line.stand(Wants::ToBeAlone);
                turn(board, &alone).await;
                return Ok(Quiet((all, alone)));
            }
        };
        let was_lost = board.lost().is_some();
        #[expect(
            clippy::disallowed_methods,
            reason = "when a round of reads that was not planned begins, on Tokio's clock"
        )]
        let (which, began) = match (is_due, was_lost) {
            (true, false) => (Which::All, plan.next),
            (false, false) => (Which::Unread, Instant::now()),
            (_, true) => (Which::All, Instant::now()),
        };
        read_round(board, connection, which, began + limits.poll_interval).await?;
        #[expect(
            clippy::disallowed_methods,
            reason = "when the next round of reads is due, on Tokio's clock"
        )]
        let now = Instant::now();
        if board.lost().is_some() {
            if was_lost && is_due {
                plan.probe_wait = (plan.probe_wait * 2).min(limits.longest_probe_wait);
            }
            plan.next = now + plan.probe_wait;
        } else {
            // For the next loss, which may be found between two rounds by a call of another kind.
            plan.probe_wait = limits.poll_interval;
            if was_lost {
                plan.next = now + limits.poll_interval;
            } else if is_due {
                let planned = plan.next + limits.poll_interval;
                board.round_done(planned < now);
                plan.next = planned.max(now);
            }
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "how long the link has been open, on Tokio's clock"
        )]
        let is_old = opened.elapsed() >= limits.longest_probe_wait;
        if !(was_lost && is_old && board.is_silent()) {
            waiting = None;
        } else if waiting.is_none() {
            waiting = Some(Box::pin(board.turns.all()));
        }
    }
}

/// Reads the points once, call by call.
///
/// The points whose last call was answered come first. The other points wait for a proof that the
/// device is there: an answer in this round, or else one to a call for a single point. What is not
/// answered after that speaks against the points of the call. At least one call of them is made, and
/// more until `due`, when the next round begins. One without an answer may end after that. No second
/// one may, so a call that follows one has to fit with its whole timeout.
///
/// The device may stop in the middle of a round. Whatever the calls are for, as many misses in a row
/// as its limit are followed by a call that decides whether it is lost.
async fn read_round<T: TransportPort + 'static>(
    board: &Board,
    connection: &Connection<T>,
    which: Which,
    due: Instant,
) -> Result<(), LinkFailed> {
    let Round { sound, doubtful } = board.round(which);
    let most_points = board.most_points();
    let mut blame = Blame::Either;
    // The points that were read by themselves as a proof. They are not asked for again with others,
    // whose silence would speak against them too.
    let mut proofs = Vec::new();
    for mut part in connection.calls(&sound, most_points) {
        part.retain(|target| !proofs.contains(&target.point));
        match ask(board, connection, &part, blame).await? {
            Reply::Answered => blame = Blame::Points,
            Reply::Proven(proof) => {
                blame = Blame::Points;
                proofs.push(proof);
            }
            Reply::Missed => {}
            Reply::Lost => return Ok(()),
        }
    }
    let mut rest = doubtful;
    if blame == Blame::Either {
        let Some(scout) = board.scout(&rest) else {
            return Ok(());
        };
        if ask(board, connection, &[scout], Blame::Device).await? != Reply::Answered {
            return Ok(());
        }
        rest.retain(|target| target.point != scout.point);
    }
    let limits = &board.settings.limits;
    let limit = limits.misses_before_offline;
    let (alone, together): (Vec<_>, Vec<_>) = rest.iter().partition(|one| one.missed >= limit);
    let mut calls = connection.calls(&together, most_points);
    calls.extend(alone.into_iter().map(|target| vec![target]));
    // Whichever waits longest comes first, so that none is put off by others for ever.
    calls.sort_by_key(|part| part.iter().map(|target| target.last).min());
    let mut has_missed = false;
    for (number, mut part) in calls.into_iter().enumerate() {
        part.retain(|target| !proofs.contains(&target.point));
        #[expect(
            clippy::disallowed_methods,
            reason = "whether the round has time for one more call, on Tokio's clock"
        )]
        let now = Instant::now();
        let is_over = if has_missed {
            now + limits.request_timeout > due
        } else {
            now >= due
        };
        if number > 0 && is_over {
            break;
        }
        match ask(board, connection, &part, Blame::Points).await? {
            Reply::Answered => {}
            Reply::Missed => has_missed = true,
            Reply::Proven(proof) => {
                has_missed = true;
                proofs.push(proof);
            }
            Reply::Lost => break,
        }
    }
    Ok(())
}

/// What came of asking for some points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reply {
    Answered,
    Missed,
    /// Nothing usable came, and then an answer for this point: the device is there.
    Proven(PointId),
    /// The device is lost. Nothing usable came, or it came too late: another device was found while the
    /// call was under way.
    Lost,
}

/// Reads `part` in one call, unless it is empty. When that is the last of as many misses in a row as
/// the device may have, it asks for one more point, and the answer decides whether the device is
/// there.
///
/// Each of the two calls has a place of its own in the line before the device, and keeps it until the board
/// knows what came of it.
async fn ask<T: TransportPort + 'static>(
    board: &Board,
    connection: &Connection<T>,
    part: &[Target],
    blame: Blame,
) -> Result<Reply, LinkFailed> {
    if part.is_empty() {
        return Ok(Reply::Answered);
    }
    let or_lost = |counts, reply| if counts { reply } else { Reply::Lost };
    let place = board.line.stand(Wants::ToRead);
    turn(board, &place).await;
    let failed = match call(board, connection, part).await? {
        Ok(answer) => return Ok(or_lost(board.answered(answer, part), Reply::Answered)),
        Err(failed) => failed,
    };
    match board.missed(&failed, part, blame) {
        Verdict::Missed => return Ok(Reply::Missed),
        Verdict::Lost => return Ok(Reply::Lost),
        Verdict::Unproven => {}
    }
    drop(place);
    let Some(proof) = board.proof() else {
        return Ok(Reply::Missed);
    };
    let place = board.line.stand(Wants::ToRead);
    turn(board, &place).await;
    match call(board, connection, &[proof]).await? {
        Ok(answer) => {
            let counts = board.proven(answer, proof, &failed, part);
            Ok(or_lost(counts, Reply::Proven(proof.point)))
        }
        Err(silent) => {
            board.missed(&silent, &[proof], Blame::Device);
            Ok(Reply::Lost)
        }
    }
}

/// Waits until it is the turn of `place`. Nobody but an order is ever before it: a read goes beside the others that
/// read, and the network is alone only while nobody has a [turn](Board::turns) to read. So the calls of that order say
/// whether this wait goes on.
async fn turn(board: &Board, place: &InLine) {
    let turn = place.turn();
    board.heartbeat.while_calling(&board.calls, turn).await;
}

/// Makes one call for `part`.
async fn call<T: TransportPort + 'static>(
    board: &Board,
    connection: &Connection<T>,
    part: &[Target],
) -> Result<Result<Answer, Failed>, LinkFailed> {
    let operation = if board.lost().is_some() {
        Operation::Probe
    } else {
        Operation::Poll
    };
    let call = board.begin(Some(board.settings.device), Cause::Collection, operation);
    let limit = board.settings.limits.longest_call;
    let read = connection.read(board, call, part);
    match board.heartbeat.while_asking(limit, read).await {
        Err(failed) if failed.why == Why::Link => Err(LinkFailed(failed.text)),
        came => Ok(came),
    }
}

#[cfg(test)]
mod tests {
    use std::future::poll_fn;
    use std::task::Poll;
    use std::time::UNIX_EPOCH;

    use bacnet_client::client::ReceiveEnd;
    use kelva_base::clock::SimulatedClock;
    use kelva_base::supervision::{Pulse, ROUND};
    use kelva_bench_device::{InMemoryLink, NodePort};

    use super::super::board::tests::board;
    use super::super::halves::Reader;
    use super::*;
    use crate::contract::{CallError, PointAddress, PointSource};

    const SECOND: Duration = Duration::from_secs(1);

    /// The stack says so too of a link that failed and was stopped a moment later. A network that took it for
    /// its own doing would be silent for good.
    #[tokio::test(start_paused = true)]
    async fn a_client_that_is_stopped_while_the_driver_collects_is_a_failed_link() {
        for is_asking in [false, true] {
            let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
            let asked = PointSource {
                point: PointId::mint(UNIX_EPOCH, [1; 10]).unwrap(),
                device: board.settings.device,
                address: PointAddress::present_value(0, 1),
            };
            let asked = is_asking.then_some(asked);
            let _updates = board.watch(asked.into_iter().collect()).unwrap();
            let network = Arc::new(Network::new(board));
            let link = InMemoryLink::new();
            let port = link.clone();
            let connect = Arc::new(move || Ok(port.node_port()));
            let running = tokio::spawn(run(Arc::clone(&network), connect));
            sleep(SECOND).await;
            assert_eq!(link.sent_by_node().len(), usize::from(is_asking));

            network.connection().unwrap().close().await;
            let failure = timeout(SECOND, running).await.unwrap().unwrap();
            assert_eq!(failure, no_longer_receives(ReceiveEnd::Stopped));
        }
    }

    /// On another thread the link may end after the reads were looked at. A read under way then records why it ended
    /// only if it is looked at once more.
    #[tokio::test]
    async fn the_reads_are_looked_at_once_more_when_the_link_has_ended() {
        let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
        let link = InMemoryLink::new();
        let limits = Arc::new(RequestLimits::new(1));
        let connection = Connection::open(link.node_port(), &board.settings, limits);
        let connection = connection.await.unwrap();
        link.end_receiving();
        let end = connection.client.receive_ended().await;
        let mut looks = 0;
        let reads = poll_fn(|_| {
            looks += 1;
            Poll::<Result<(), LinkFailed>>::Pending
        });
        let LinkFailed(text) = until_it_fails(&connection, reads).await.unwrap_err();
        assert_eq!((looks, text), (2, no_longer_receives(end)));
    }

    #[tokio::test]
    async fn a_call_that_has_asked_finds_a_failed_link_until_the_driver_is_stopped() {
        let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
        let network = Arc::new(Network::<NodePort>::new(board));
        let reader = Reader::new(Arc::clone(&network));
        let told = async |has_asked| reader.turn(Cause::Collection, has_asked).await.err();
        assert_eq!(told(false).await, Some(CallError::NotRunning));
        assert_eq!(told(true).await, Some(CallError::LinkFailed));
        network.end();
        assert_eq!(told(true).await, Some(CallError::NotRunning));
    }

    /// An order hangs in its turn after some calls, so the network's own read behind it never gets one.
    #[tokio::test(start_paused = true)]
    async fn a_network_that_waits_behind_an_order_is_silent_once_a_call_of_that_is_overdue() {
        let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
        let _order = board.line.stand(Wants::ToBeAlone);
        let place = board.line.stand(Wants::ToRead);
        let mut pulse = board.heartbeat.pulse();
        let longest = board.settings.limits.longest_call;
        let order = async {
            for _ in 0..20 {
                let _call = board.calls.begin(longest);
                sleep(longest - SECOND).await;
            }
            let _hangs = board.calls.begin(longest);
            pending::<()>().await;
        };
        let limit = 20 * (longest - SECOND) + longest;
        let silence_after = async |time: Duration, pulse: &mut Pulse| {
            let mut longest = Duration::ZERO;
            for _ in 0..time.as_secs() {
                sleep(SECOND).await;
                longest = longest.max(pulse.look(SECOND));
            }
            longest
        };
        let looks = async {
            let before = silence_after(limit, &mut pulse).await;
            (before, silence_after(10 * SECOND, &mut pulse).await)
        };
        let (before, after) = tokio::select! {
            () = turn(&board, &place) => unreachable!("nobody gave the turn up"),
            () = order => unreachable!("the order hangs"),
            silences = looks => silences,
        };
        assert!(before <= 2 * ROUND, "{before:?}");
        assert!(after >= 10 * SECOND - ROUND, "{after:?}");
    }
}
