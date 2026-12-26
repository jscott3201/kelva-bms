//! What the node tells the service manager that started it, which is systemd: that it runs, and that it goes on.
//!
//! A node that systemd has started gets the name of a socket in `NOTIFY_SOCKET`, and each message is one datagram of text to
//! it. Without that variable nobody is told, and nothing else is different. The binary reads it once, where it starts.
//!
//! systemd ends a process that has not sent a ping for the time that its unit names. That is the last line: it ends a node
//! whose core part hangs and whose [own end](super::Outside::exit) hangs as well. So a ping that goes on by itself is a
//! hazard, and so is one that stops while the node releases what it holds.
//!
//! # What decides
//!
//! The ping has no rule of its own. [`Told::next`] decides what goes out, from the [stage](Stage) of the node and from what
//! systemd was told before. The stage is the judgement of the [supervisor](super::supervisor) in the same look:
//!
//! | Stage | What goes out |
//! | --- | --- |
//! | A start | `EXTEND_TIMEOUT_USEC` before each step with a limit: that limit and [a little more](TO_SPARE). No ping, because the first one arms the watchdog in whatever state the unit is |
//! | The node serves | `READY=1` once, and from the next look on `WATCHDOG=1` |
//! | A stop | `STOPPING=1`, a ping and a request for [more time](MORE_FOR_A_STOP) in one message, and from then on the last two in each. `STOPPING=1` alone takes the watchdog off, and so does systemd when it asks for the stop. The usual limit of a unit is shorter than that of the node |
//! | It is settled how the process ends | Nothing |
//!
//! # What may be lost
//!
//! The socket never blocks, because the thread that sends is the one that ends the process. So a message can be lost while the
//! socket is full or gone. What is due follows from what systemd was told, and there is no queue. `READY=1`, the first message
//! of a stop and the request of the step that runs are due until they are sent. A stop takes the place of the other two, and
//! a step that of the one before. A ping may be lost, and so may what a stop asks for after its first message.
//!
//! # Who sends
//!
//! The task of the node asks for the time of a step before the work of that step begins. Everything else goes out on the
//! thread of the supervisor, at the end of a look, and on no runtime. The lock in here is held for one message at a time,
//! which waits for nobody.
//!
//! When a look at the clock hangs, that thread hangs with it, and nobody can ask for time any more either: a step
//! [asks the supervisor](super::supervisor::Supervisor::begins_a_step) for the stage first. So systemd ends the node, also in the
//! middle of a stop. That is accepted, and nothing works around it.
//!
//! The design is the supervision note, `docs/design/supervision-recovery.md` (AIO-537), "The watchdog chain".

use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{SocketAddr, UnixDatagram};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tracing::{info, warn};

use super::supervisor::LOOK;

/// How much more time than its limit a step of a start asks for. What comes between two of those steps has no limit: the
/// driver opens its link, and threads are started. All of that only checks and begins something, and this covers it.
const TO_SPARE: Duration = Duration::from_secs(5);

/// How much time each message of a stop asks for. A stop can be cut off when every message in that time is lost.
const MORE_FOR_A_STOP: Duration = Duration::from_secs(20);

/// The `WatchdogSec` that the unit of the Debian package is to have (AIO-1157).
const WATCHDOG_OF_THE_UNIT: Duration = Duration::from_secs(15);

/// systemd is to have a ping every two seconds.
const _: () = assert!(LOOK.as_secs() <= 2);

/// When the pings of a stop end, the watchdog has to come before the end of the time that the last one has asked for.
/// systemd passes over `STOPPING=1` while a unit starts, so the time for the start goes on when a start is refused or broken
/// off. When that is over first, systemd sends a stop signal, which takes the watchdog off, and then waits for the whole stop
/// limit of the unit. A node that hangs would keep its values on the equipment for minutes longer.
const _: () = assert!(MORE_FOR_A_STOP.as_secs() > WATCHDOG_OF_THE_UNIT.as_secs());

/// The service manager that is told how the node does, or nobody.
#[derive(Clone, Debug, Default)]
pub struct ServiceManager(Option<SocketAddr>);

impl ServiceManager {
    /// The one that `NOTIFY_SOCKET` names. The log has one line when that is nobody, or a name that the node does not know the
    /// form of. The node runs all the same.
    #[must_use]
    pub fn named_by(notify_socket: Option<&OsStr>) -> Self {
        let Some(name) = notify_socket.filter(|name| !name.is_empty()) else {
            info!(
                "no service manager is told how the node does, because it has not set NOTIFY_SOCKET"
            );
            return Self::default();
        };
        let address = address(name);
        if let Err(error) = &address {
            warn!(
                ?name, %error,
                "no service manager is told how the node does, because NOTIFY_SOCKET names no Unix socket that the node can use"
            );
        }
        Self(address.ok())
    }
}

/// The address with this name: a path, or on Linux a name without a file, which has an `@` before it.
fn address(name: &OsStr) -> io::Result<SocketAddr> {
    match name.as_bytes() {
        [b'/', ..] => SocketAddr::from_pathname(name),
        #[cfg(target_os = "linux")]
        [b'@', name @ ..] if !name.is_empty() => {
            use std::os::linux::net::SocketAddrExt;
            SocketAddr::from_abstract_name(name)
        }
        _ => Err(io::ErrorKind::Unsupported.into()),
    }
}

/// How far the node is, as the supervisor judges it in a look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    /// Not every part is up.
    Starts,
    /// It runs, and no core part has failed.
    Serves,
    /// It stops, and that has not taken too long.
    Stops,
    /// It is settled how the process ends: a core part has failed, the stop has taken too long, or it is through.
    Ends,
}

/// One message to systemd.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Message {
    /// A step of the start begins, which may take this long.
    Step(Duration),
    Ready,
    Ping,
    /// The first one of a stop.
    Stopping,
    PingOfAStop,
}

impl Message {
    fn text(self) -> String {
        let ask = |time: Duration| format!("EXTEND_TIMEOUT_USEC={}", time.as_micros());
        match self {
            Self::Step(limit) => ask(limit + TO_SPARE),
            Self::Ready => "READY=1".to_owned(),
            Self::Ping => "WATCHDOG=1".to_owned(),
            Self::Stopping => format!("STOPPING=1\n{}\nWATCHDOG=1", ask(MORE_FOR_A_STOP)),
            Self::PingOfAStop => format!("{}\nWATCHDOG=1", ask(MORE_FOR_A_STOP)),
        }
    }
}

/// What systemd was told so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Told {
    /// That the node starts, at most. The request of the step with this limit is due.
    Start(Option<Duration>),
    /// That it is ready.
    Ready,
    /// That it stops.
    Stopping,
    /// All that it is told.
    Everything,
}

impl Told {
    /// What is due in this stage. It has neither a socket nor a clock.
    fn next(self, stage: Stage) -> Option<Message> {
        match (stage, self) {
            (Stage::Ends, _) | (_, Self::Everything) => None,
            (Stage::Stops, Self::Stopping) => Some(Message::PingOfAStop),
            (Stage::Stops, Self::Start(_) | Self::Ready) => Some(Message::Stopping),
            (Stage::Serves, Self::Start(_)) => Some(Message::Ready),
            (Stage::Serves, Self::Ready) => Some(Message::Ping),
            (Stage::Starts, Self::Start(due)) => due.map(Message::Step),
            // No node goes back to either.
            (Stage::Starts, Self::Ready | Self::Stopping) | (Stage::Serves, Self::Stopping) => None,
        }
    }

    /// The same once this message was sent.
    const fn after(self, sent: Message) -> Self {
        match sent {
            Message::Step(_) => Self::Start(None),
            Message::Ready => Self::Ready,
            Message::Stopping => Self::Stopping,
            Message::Ping | Message::PingOfAStop => self,
        }
    }
}

/// Tells the service manager. Each clone is the same one.
#[derive(Clone)]
pub(super) struct Reporter(Arc<Mutex<Line>>);

/// The way to the service manager, and what went over it.
struct Line {
    told: Told,
    to: SocketAddr,
    /// It is made for the first message, and then kept: a node that has no descriptor left still sends its pings.
    socket: Option<UnixDatagram>,
    /// Whether the last message was lost.
    is_down: bool,
}

impl Reporter {
    /// `None` when there is nobody to tell.
    pub(super) fn to(manager: ServiceManager) -> Option<Self> {
        let line = |to| Line {
            told: Told::Start(None),
            to,
            socket: None,
            is_down: false,
        };
        manager.0.map(|to| Self(Arc::new(Mutex::new(line(to)))))
    }

    /// Sends what is due after a look that has found this stage. It is for the thread of the supervisor.
    pub(super) fn look(&self, stage: Stage) {
        self.lock().send_what_is_due(stage);
    }

    /// Asks for the time of a step of the start that is about to begin. It is for the task of the node.
    pub(super) fn begins_a_step(&self, limit: Duration) {
        let mut line = self.lock();
        // A stop that a look has seen meanwhile goes first.
        if let Told::Start(due) = &mut line.told {
            *due = Some(limit);
            line.send_what_is_due(Stage::Starts);
        }
    }

    /// Nothing goes out after this, also when a look has decided something before it.
    pub(super) fn is_over(&self) {
        self.lock().told = Told::Everything;
    }

    fn lock(&self) -> MutexGuard<'_, Line> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Line {
    fn send_what_is_due(&mut self, stage: Stage) {
        let Some(message) = self.told.next(stage) else {
            return;
        };
        let was_down = self.is_down;
        match self.send(&message.text()) {
            Ok(()) => {
                self.told = self.told.after(message);
                self.is_down = false;
                if was_down {
                    info!("the messages to the service manager get through again");
                }
            }
            Err(error) => {
                self.is_down = true;
                if !was_down {
                    warn!(%error, "a message to the service manager does not get through, so the node goes on trying");
                }
            }
        }
    }

    /// Sends it, or says at once why that is not possible.
    fn send(&mut self, text: &str) -> io::Result<()> {
        let socket = match &mut self.socket {
            Some(socket) => socket,
            none => {
                let socket = UnixDatagram::unbound()?;
                socket.set_nonblocking(true)?;
                none.insert(socket)
            }
        };
        // It names the address each time, so a socket that was made again gets the next one.
        socket.send_to_addr(text.as_bytes(), &self.to).map(drop)
    }
}

#[cfg(test)]
pub(super) mod tests;
