//! Serves the API on a listener.

pub(crate) mod connections;
pub(crate) mod patient;

use std::error::Error;
use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::ops::ControlFlow;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use kelva_base::supervision::Heartbeat;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, timeout};

use self::connections::Connections;
use crate::app::{App, EventStore, State};
use crate::catalog::{OPERATIONS, Operation};
use crate::changes::Changes;
use crate::http::Front;
use crate::limits::Limits;
use crate::stream::news::{News, NewsDesk, Tick};

/// How long to wait after the listener failed, such as for want of a file handle.
const PAUSE: Duration = Duration::from_millis(100);

/// Serves the API on `listener` until `stop` is ready, and then ends in order: it takes nothing new, tells
/// the streams, and gives the requests that run five seconds. Then no connection and no task of it is left.
///
/// One thing can be left all the same: a question to the store of the events or to the ledger on a disk that
/// hangs. Nothing can end it. It is waited for five seconds more, and then keeps one blocking thread of the
/// runtime and its file until the disk answers. So shut the runtime down with a time limit.
///
/// A command that the command path has taken is carried out to its end, whatever becomes of its caller and of
/// this. So let the path run until this has ended, and then end it with the process.
///
/// The listener must be bound to a loopback address. There is no sign-in, so whoever reaches the port can ask
/// anything. There is no share for each caller either: a program on this machine that opens eight streams, or
/// asks for many long pages and takes them slowly, keeps others out for as long as it goes on. One that sends as
/// many commands as the node takes in a minute keeps others from sending any, and nobody from releasing.
///
/// It marks `heartbeat` where it takes connections, until it is told to stop. That shows that it still takes them, and
/// not that anybody gets an answer: what reads the points and the stores runs beside it.
///
/// It needs a Tokio runtime with time and I/O, and starts tasks on it. Dropping the future ends all of them
/// at once, but for a request that blocks its worker. Nothing can end that one, and the log tells of it with its
/// operation when it is still there five seconds after its time. When the [pass](State::pass) of this start is over, every
/// other connection ends as well, whatever becomes of the future, but for one that this had just taken when it blocked its
/// worker: that one waits for the end of the block. It reads no file and opens no connection to anywhere.
///
/// # Errors
///
/// [`ServeError`], at once for an address that is not loopback and later when serving cannot go on. The API is
/// gone then, and whoever started it decides what that means for the node.
pub async fn serve(
    listener: TcpListener,
    state: State,
    heartbeat: Heartbeat,
    stop: impl Future<Output = ()>,
) -> Result<(), ServeError> {
    Server::new(listener, state, Limits::default(), OPERATIONS)?
        .run(heartbeat, stop)
        .await
}

/// Why the API is not served, or no longer.
#[derive(Debug)]
pub enum ServeError {
    /// The listener is bound to this address, which other machines can reach.
    NotLoopback(SocketAddr),
    /// The listener has no address, or has failed for half a minute without a break.
    Listener(io::Error),
    /// What reads the points for the streams died of a panic. It is a defect of the node.
    ReaderDied,
}

impl fmt::Display for ServeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotLoopback(address) => write!(
                f,
                "the API is served on a loopback address only, and {address} is none"
            ),
            Self::Listener(error) => write!(f, "the listener of the API failed: {error}"),
            Self::ReaderDied => {
                f.write_str("what reads the points for the streams died of a panic")
            }
        }
    }
}

impl Error for ServeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Listener(error) => Some(error),
            Self::NotLoopback(_) | Self::ReaderDied => None,
        }
    }
}

/// Where connections come from.
pub(crate) trait Listen: Send {
    /// Waits for the next one.
    fn accept(&mut self) -> impl Future<Output = io::Result<TcpStream>> + Send;
}

impl Listen for TcpListener {
    async fn accept(&mut self) -> io::Result<TcpStream> {
        Self::accept(self).await.map(|(stream, _)| stream)
    }
}

/// The time for which a listener has done nothing but fail.
#[derive(Debug, Default)]
struct Failing {
    /// The first error and the last one.
    since: Option<(Instant, Instant)>,
}

impl Failing {
    /// It failed now. Gives for how long it has.
    fn again(&mut self) -> Duration {
        #[expect(
            clippy::disallowed_methods,
            reason = "how long the listener has failed, on Tokio's clock like the pauses between"
        )]
        let now = Instant::now();
        // It is asked again after each pause and fails at once then, or it works and waits for a connection. So
        // after a longer time without an error something new is wrong.
        let goes_on = |(_, last): &(Instant, Instant)| now.duration_since(*last) <= PAUSE * 10;
        let first = self.since.filter(goes_on).map_or(now, |(first, _)| first);
        self.since = Some((first, now));
        now.duration_since(first)
    }

    fn is_over(&mut self) {
        self.since = None;
    }
}

/// A listener with everything behind it.
pub(crate) struct Server<Listener = TcpListener> {
    pub(crate) listener: Listener,
    pub(crate) parts: Parts,
}

/// What is behind the listener.
pub(crate) struct Parts {
    pub(crate) app: Arc<App>,
    pub(crate) front: Arc<Front>,
    pub(crate) desk: NewsDesk,
    pub(crate) stopping: watch::Sender<bool>,
}

impl Parts {
    pub(crate) fn new(
        address: SocketAddr,
        state: State,
        limits: Limits,
        operations: &[Operation],
    ) -> Self {
        let State {
            clock,
            points,
            events,
            began,
            rules,
            commands,
            pass,
            boot,
            command_count,
            footprint,
        } = state;
        let (stopping, is_stopping) = watch::channel(false);
        let (desk, news) = News::new(Tick::read(&clock, &points, &rules));
        let changes = Changes::new(
            commands,
            boot,
            command_count,
            clock.clone(),
            limits,
            is_stopping.clone(),
        );
        let taken = footprint.api(points.points().count(), rules.len());
        let app = Arc::new(App {
            clock,
            points,
            events: EventStore::new(events, limits.store_time),
            began,
            rules,
            changes,
            limits,
            streams: Arc::new(Semaphore::new(limits.streams)),
            news,
            pass,
            stopping: is_stopping,
            _taken: taken,
            footprint,
        });
        let front = Arc::new(Front::new(address, &limits, operations, Arc::clone(&app)));
        Self {
            app,
            front,
            desk,
            stopping,
        }
    }
}

impl Server {
    pub(crate) fn new(
        listener: TcpListener,
        state: State,
        limits: Limits,
        operations: &[Operation],
    ) -> Result<Self, ServeError> {
        let address = listener.local_addr().map_err(ServeError::Listener)?;
        if !address.ip().is_loopback() {
            return Err(ServeError::NotLoopback(address));
        }
        Ok(Self {
            listener,
            parts: Parts::new(address, state, limits, operations),
        })
    }
}

impl<Listener: Listen> Server<Listener> {
    pub(crate) async fn run(
        self,
        heartbeat: Heartbeat,
        stop: impl Future<Output = ()>,
    ) -> Result<(), ServeError> {
        let Self {
            mut listener,
            parts,
        } = self;
        let Parts {
            app,
            front,
            desk,
            stopping,
        } = parts;
        let mut readers = JoinSet::new();
        readers.spawn(desk.run(Arc::clone(&app)));
        let mut connections = Connections::new(front, &app);
        let mut stop = pin!(stop);
        let mut failing = Failing::default();

        loop {
            let next = async {
                tokio::select! {
                    biased;
                    () = &mut stop => ControlFlow::Break(Ok(())),
                    _ = readers.join_next() => ControlFlow::Break(Err(ServeError::ReaderDied)),
                    () = connections.one_ended() => ControlFlow::Continue(None),
                    accepted = listener.accept() => ControlFlow::Continue(Some(accepted)),
                }
            };
            match heartbeat.while_idle(next).await {
                ControlFlow::Break(ended) => {
                    ended?;
                    break;
                }
                ControlFlow::Continue(None) => {}
                ControlFlow::Continue(Some(Ok(stream))) => {
                    failing.is_over();
                    connections.take(stream);
                }
                ControlFlow::Continue(Some(Err(error))) => {
                    if failing.again() >= app.limits.accept_time {
                        return Err(ServeError::Listener(error));
                    }
                    // Every connection that ends gives its file handle back.
                    sleep(PAUSE).await;
                }
            }
        }

        drop(listener);
        stopping.send_replace(true);
        let _ = timeout(app.limits.stop_time, connections.all_ended()).await;
        connections.cut().await;
        // A stream ends with its connection, a question to a store with its answer, and what waits for a command
        // with the answer too or a little after the stop.
        let most = u32::try_from(app.limits.streams).unwrap_or(u32::MAX);
        let nothing_runs = async {
            let _ = app.streams.acquire_many(most).await;
            app.events.is_free().await;
            app.changes.is_free().await;
        };
        let _ = timeout(app.limits.stop_time, nothing_runs).await;
        readers.shutdown().await;
        Ok(())
    }
}
