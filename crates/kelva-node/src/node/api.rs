//! The API as a service: the socket that the node keeps for it, and how another one takes its place.
//!
//! The supervisor starts it again after every failure and [never parks it](super::specs::API). Each API is a task on the
//! [runtime of the services](ServiceRuntime), and so is all that it begins. What it answers from, the count of the commands
//! in a minute and the socket are those of the node, and go on with the next one. Its connections, its streams and the
//! turns of its commands end with it.
//!
//! # What an API that is over can order
//!
//! Nothing. Each one commands through a handle of its own, behind a [fence](Fence) of its own. The task closes that
//! fence itself at its end, whatever the end is: the supervisor looks only once a second. When it hangs, it is given up,
//! and that closes the fence too. Both are before the wait for the next start. In a stop the fence stays open for as
//! long as the API has to end its requests, and closes after that also when the task hangs.
//!
//! Its connections and streams end with the fence. A task that blocks its worker could end none of them, and whoever
//! follows a stream would never come to the next API. Two end only with the block of a worker: a request that blocks
//! it, and a connection that the task had just taken when it did.
//!
//! # The socket
//!
//! Each API has a handle to the one socket. So no other program can take the port while none runs, and whoever connects
//! then waits at the socket and is answered by the next one. When an API ends because the socket failed, the node closes
//! it and binds the same address again before the next start. It does so only when no API that was given up has a handle
//! any more, because the port is not free before that. While one has, the next API gets the socket that is there.
//!
//! # A disk that hangs
//!
//! A question of an API at a disk that hangs keeps its thread, and nobody can end it. So each start [reads from the
//! store](ApiService::open) before the API serves anything: it waits there in its one helper, and no further API is
//! there to ask.

use std::future::poll_fn;
use std::io;
use std::net::{self, SocketAddr};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::Poll;

use kelva_api::{ServeError, State, serve};
use kelva_base::supervision::{Fence, Heartbeat, Pass, let_go};
use kelva_faults::reader::EventReader;
use kelva_points::command::{Commands, NodeCommands};
use tokio::net::{TcpListener, TcpSocket};
use tokio::sync::{Notify, oneshot};
use tracing::{error, info};

use super::parts::{Task, words_of};
use super::runtimes::ServiceRuntime;
use super::supervisor::{End, Running, Service, Start};
use super::{Part, StartFailed, bind};

/// How many connections wait at the port until the API takes them.
const BACKLOG: u32 = 128;

/// The socket of the API. The node listens on it for as long as it runs.
struct Port {
    /// The one that the socket had first: the file may leave the port to the operating system.
    address: SocketAddr,
    /// `None` until the first API listens, and while the port of one that failed could not be bound again.
    socket: Mutex<Option<net::TcpListener>>,
    /// Whether an API has ended because the socket failed, and that is not closed yet.
    has_failed: AtomicBool,
    /// The task of each API has a clone, for as long as it can have a handle to the socket.
    handles: Arc<()>,
}

/// A handle to the socket, for one API.
struct Taken {
    listener: TcpListener,
    /// Whether the port was bound for this one.
    is_new: bool,
    held: Arc<()>,
}

/// Listens on a socket that is bound. From here on somebody can connect.
fn listen(socket: TcpSocket) -> io::Result<net::TcpListener> {
    socket.listen(BACKLOG)?.into_std()
}

impl Port {
    /// Gives a handle for the next API. This needs the runtime of the services around it.
    fn take(&self) -> io::Result<Taken> {
        let mut socket = self.socket.lock().unwrap_or_else(PoisonError::into_inner);
        let is_free = Arc::strong_count(&self.handles) == 1;
        // One that failed is closed here, before its address is bound again. While it cannot be closed yet, it stays
        // one that failed, whatever the next API ends of. So one that works again by then is closed as well. That does no
        // harm: whoever waits in its queue is reset, and asks again.
        let is_closed = is_free && self.has_failed.swap(false, Ordering::AcqRel);
        let kept = socket.take().filter(|_| !is_closed);
        let is_new = kept.is_none();
        let kept = match kept {
            Some(kept) => kept,
            None => listen(bind(self.address)?)?,
        };
        let listener = kept.try_clone();
        *socket = Some(kept);
        Ok(Taken {
            listener: TcpListener::from_std(listener?)?,
            is_new,
            held: Arc::clone(&self.handles),
        })
    }
}

/// Puts together what an API answers from. The reader and the way to the command path are new with each one.
type MakesState = Arc<dyn Fn(EventReader, Commands, Pass) -> State + Send + Sync>;

/// What every API of the node is started with. A clone is what one start works with.
#[derive(Clone)]
pub(super) struct ApiService {
    runtime: ServiceRuntime,
    port: Arc<Port>,
    /// The file of the store.
    file: Arc<Path>,
    commands: NodeCommands,
    state: MakesState,
    /// The one of the last start. No API before that has it.
    fence: Arc<Fence>,
}

impl ApiService {
    /// Nobody can connect yet. `address` is that of the socket, which is bound.
    pub(super) fn new(
        runtime: ServiceRuntime,
        address: SocketAddr,
        file: Arc<Path>,
        commands: NodeCommands,
        state: impl Fn(EventReader, Commands, Pass) -> State + Send + Sync + 'static,
    ) -> Self {
        Self {
            runtime,
            port: Arc::new(Port {
                address,
                socket: Mutex::default(),
                has_failed: AtomicBool::default(),
                handles: Arc::default(),
            }),
            file,
            commands,
            state: Arc::new(state),
            fence: Arc::default(),
        }
    }

    /// Reads what an API needs from the store. This may block.
    pub(super) fn open(&self) -> Result<State, StartFailed> {
        let events = EventReader::open(&self.file);
        let events = events.map_err(|error| StartFailed::Events(Part::Api, error))?;
        let pass = self.fence.pass();
        let commands = self.commands.for_part(pass.clone());
        let commands = commands.map_err(|error| StartFailed::Claims(Part::Api, error))?;
        Ok((self.state)(events, commands, pass))
    }

    /// Listens on `socket` and makes the first API, which answers when it is told to begin. This may be called on any
    /// runtime: the handle of the API to the socket is made on that of the services.
    pub(super) fn first(
        &self,
        socket: TcpSocket,
        state: State,
        heartbeat: Heartbeat,
    ) -> io::Result<ApiRun> {
        let listener = listen(socket)?;
        let kept = self.port.socket.lock();
        *kept.unwrap_or_else(PoisonError::into_inner) = Some(listener);
        let run = self.run(state, heartbeat, |_| {})?;
        // A program that starts the node waits for this line, so it comes before the first answer. Nothing of the API can
        // fail any more.
        info!(api = %self.port.address, "the API listens");
        Ok(run)
    }

    /// Makes an API that waits until it is told to begin, and calls `tell` then. `tell` gets whether the port was bound
    /// for it.
    fn run(
        &self,
        state: State,
        heartbeat: Heartbeat,
        tell: impl FnOnce(bool) + Send + 'static,
    ) -> io::Result<ApiRun> {
        // The first one is made on the runtime of the core, and the helper of a start is a plain thread.
        let _entered = self.runtime.enter();
        let Taken {
            listener,
            is_new,
            held,
        } = self.port.take()?;
        let (stop, stopped) = oneshot::channel();
        let stopped = async move {
            // It is told to stop, or nobody can tell it any more.
            let _ = stopped.await;
        };
        let begins = Arc::new(Notify::new());
        let (begun, port) = (Arc::clone(&begins), Arc::clone(&self.port));
        let closes = Closes(Arc::clone(&self.fence));
        let serving = async move {
            let (_closes, _held) = (closes, held);
            begun.notified().await;
            tell(is_new);
            let ended = serve(listener, state, heartbeat, stopped).await;
            ended.map_err(|error| {
                if matches!(error, ServeError::Listener(_)) {
                    port.has_failed.store(true, Ordering::Release);
                }
                error!(%error, "the API cannot go on");
                error.to_string()
            })
        };
        Ok(ApiRun {
            begins,
            stop: Some(stop),
            task: Task::spawn(&self.runtime, contained(serving)),
            _closes: Closes(Arc::clone(&self.fence)),
        })
    }
}

/// Closes the fence when it is dropped.
struct Closes(Arc<Fence>);

impl Drop for Closes {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// Gives what `work` ends with, or the words of its panic. What the panic carried is dropped here and by nobody who looks
/// at the task.
async fn contained(work: impl Future<Output = Result<(), String>>) -> Result<(), String> {
    let mut work = pin!(work);
    poll_fn(|context| {
        // It is not polled again after a panic.
        let poll = AssertUnwindSafe(|| work.as_mut().poll(context));
        catch_unwind(poll).unwrap_or_else(|carried| {
            let words = words_of(&*carried);
            let_go(carried);
            Poll::Ready(Err(words))
        })
    })
    .await
}

impl Service for ApiService {
    #[cfg(test)]
    fn as_the_api(&self) -> Option<&ApiService> {
        Some(self)
    }

    fn give_up(&mut self) {
        self.fence.close();
    }

    fn start(&mut self, heartbeat: Heartbeat) -> Start {
        self.fence = Arc::default();
        let next = self.clone();
        Box::new(move |place| {
            // First of all. An API that serves could ask the disk, and leave one more thread there when it ends.
            let state = place.at_the_store(|| next.open());
            let state = state.map_err(|error| error.to_string())?;
            let address = next.port.address;
            let tell = move |bound_anew| {
                info!(%address, bound_anew, "the API takes connections again");
            };
            match next.run(state, heartbeat, tell) {
                Ok(run) => Ok(Box::new(run)),
                Err(error) => Err(StartFailed::Listen(error).to_string()),
            }
        })
    }
}

/// One API. It ends when this is dropped, and orders nothing any more.
pub(super) struct ApiRun {
    begins: Arc<Notify>,
    /// `None` once it was told to stop.
    stop: Option<oneshot::Sender<()>>,
    task: Task<ServiceRuntime>,
    /// The task closes the fence as well, but not one that hangs.
    _closes: Closes,
}

impl Running for ApiRun {
    fn begin(&self) {
        self.begins.notify_one();
    }

    fn has_ended(&self) -> bool {
        self.task.has_ended()
    }

    /// It takes no connection from its next await on, and has ten seconds to end in order.
    fn cancel(&mut self) {
        self.stop.take().map(|stop| stop.send(()));
    }

    fn abort(&mut self) {
        self.task.cut_off();
    }

    /// Its requests can still order something until it has ended. After that nothing which waits in the line of command
    /// authority begins. A write that has begun goes on to its end: the releases wait for that, and then decide the end
    /// of its claim as well.
    fn stop(mut self: Box<Self>) -> End {
        self.cancel();
        Box::pin(async move { self.task.end().await })
    }
}

#[cfg(test)]
mod tests;
