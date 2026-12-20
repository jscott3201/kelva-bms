//! Serves the API on a listener.

pub(crate) mod connections;
pub(crate) mod patient;

use std::error::Error;
use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, timeout};

use self::connections::Connections;
use crate::app::{App, EventStore, State};
use crate::catalog::{OPERATIONS, Operation};
use crate::http::Front;
use crate::limits::Limits;
use crate::stream::news::{News, NewsDesk, Tick};

/// How long to wait after the listener failed, such as for want of a file handle.
const PAUSE: Duration = Duration::from_millis(100);

/// Serves the API on `listener` until `stop` is ready, and then ends in order: it takes nothing new, tells
/// the streams, and gives the requests that run five seconds. It returns when nothing of it runs any more.
///
/// The listener must be bound to a loopback address. There is no sign-in, so whoever reaches the port can ask
/// anything.
///
/// It needs a Tokio runtime with time and I/O, and starts tasks on it. Dropping the future ends all of them
/// at once. It reads no file and opens no connection to anywhere.
///
/// # Errors
///
/// [`ServeError`], at once for an address that is not loopback and later when serving cannot go on. The API is
/// gone then, and whoever started it decides what that means for the node.
pub async fn serve(
    listener: TcpListener,
    state: State,
    stop: impl Future<Output = ()>,
) -> Result<(), ServeError> {
    Server::new(listener, state, Limits::default(), OPERATIONS)?
        .run(stop)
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

/// A listener with everything behind it.
pub(crate) struct Server {
    listener: TcpListener,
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
            rules,
        } = state;
        let (stopping, is_stopping) = watch::channel(false);
        let (desk, news) = News::new(Tick::read(&clock, &points, &rules));
        let app = Arc::new(App {
            clock,
            points,
            events: EventStore::new(events, limits.store_time),
            rules,
            limits,
            streams: Arc::new(Semaphore::new(limits.streams)),
            news,
            stopping: is_stopping,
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

    pub(crate) async fn run(self, stop: impl Future<Output = ()>) -> Result<(), ServeError> {
        let Self { listener, parts } = self;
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
        // Since when the listener has failed without a break.
        let mut failing_since = None;

        loop {
            tokio::select! {
                biased;
                () = &mut stop => break,
                _ = readers.join_next() => return Err(ServeError::ReaderDied),
                () = connections.one_ended() => {}
                accepted = listener.accept() => match accepted {
                    Ok((stream, _)) => {
                        failing_since = None;
                        connections.take(stream);
                    }
                    Err(error) => {
                        let since = *failing_since.get_or_insert_with(Instant::now);
                        if since.elapsed() >= app.limits.accept_time {
                            return Err(ServeError::Listener(error));
                        }
                        // Every connection that ends gives its file handle back.
                        sleep(PAUSE).await;
                    }
                },
            }
        }

        drop(listener);
        stopping.send_replace(true);
        let _ = timeout(app.limits.stop_time, connections.all_ended()).await;
        connections.cut().await;
        // A stream ends with its connection, and a question to the store with its answer.
        let most = u32::try_from(app.limits.streams).unwrap_or(u32::MAX);
        let nothing_runs = async {
            let _ = app.streams.acquire_many(most).await;
            app.events.is_free().await;
        };
        let _ = timeout(app.limits.stop_time, nothing_runs).await;
        readers.shutdown().await;
        Ok(())
    }
}
