//! The whole node: its parts are started in order, watched, and stopped in the reverse order.
//!
//! [`Node::start`] takes a checked [`Configuration`] and starts every part, or none. The binary is a thin shell
//! around it, and a test runs the same node in its own process, on a clock of its own.
//!
//! # The order of the start
//!
//! 1. The [store](Part::Store) is locked against a second node and opened. When its path turns out to lead
//!    elsewhere then, it is locked there too. Every table that the node uses is compared with what it should be,
//!    and the store [counts this start](kelva_base::store::start) and has its [entry in the journal](kelva_base::journal), both
//!    or neither. Then the table of the fault events is opened.
//! 2. The [loader](Part::Loader), which makes the engine of the rule. No later step waits for it: a rule without its
//!    engine says that it is loading.
//! 3. The [driver](Part::Driver). It opens its link and asks nothing.
//! 4. [Command authority](Part::Commands): it opens the ledger of the claims with the one write half of the
//!    driver in its hand. So nothing can be written to a device before the ledger is open.
//! 5. The [collection](Part::Collection) of the points. From here on the driver reads.
//! 6. The [recorder](Part::Recorder) of the fault events, and the [scan thread](Part::Scan) with the rule.
//! 7. The [API](Part::Api). Its port is taken before the first part starts and listens only now, so nobody
//!    can even connect before everything behind it is there. The log has the address that it listens on before
//!    anybody gets an answer, because the operating system may have chosen the port.
//!
//! A start that fails, or that is told to stop, stops what it had started, in the order below. It looks whether
//! it is told to between two steps.
//!
//! # The order of the stop
//!
//! The limits are in the specification of each part.
//!
//! | Step | What it does | Limit |
//! | --- | --- | --- |
//! | API | takes nothing new, and lets the requests that run end | 12 s |
//! | Scan thread | finishes the frame that runs | 3 s |
//! | Recorder | stores the events of the frames that wait | 15 s |
//! | Command authority | releases every claim that is open, [each slot that is still the node's](claims), and stores that | 182 s |
//! | Driver | marks every point down and lets go of its link | 5 s |
//! | Collection | takes the last marks into the table | 2 s |
//! | Loader | ends the engine that it makes, if it can soon | 1 s |
//! | Journal | stores the changes of parts that wait, and says in the [journal](kelva_base::journal) that this start has stopped, and why, if the start was counted | 12 s |
//! | Store | waits up to 3 s for a checkpoint that runs, closes, and empties its log into the file | 5 s |
//!
//! Each step has a limit of its own, so a slow one takes nothing from those after it, and the whole takes less than
//! four minutes. The releases go on only as long as claims end: they are given up when none has ended for 20 seconds,
//! and at once when the device is lost. So a stop takes about half a second for each claim with a device that answers.
//!
//! A step that takes too long is given up and the next one begins: what a claim left in a device matters more than a
//! request that hangs. [`Stopped`] says how each one went.
//!
//! The store cannot be closed while a part can still write to it: each part that writes holds it open. One
//! that was given up may do so until the process ends, and that is the same as a loss of power at that moment.
//!
//! # A part that hangs
//!
//! A supervisor on a thread of its own has the state of every part, and looks at a [heartbeat](Heartbeat) that each of
//! them marks, except the store. One that was silent for ten seconds, and the loader for thirty, counts as stalled until
//! it marks again. The log says so, and the [journal](kelva_base::journal) has it, but for a part that hangs and goes on
//! again and again: that one has one entry a minute. When the store does not take an entry, there is another one a minute
//! later. Nothing is stopped or started for that yet.
//!
//! When the supervisor itself ends, nobody would see that, so the node has to be stopped then as when a part ends.
//!
//! # A part that ends by itself
//!
//! Nothing is started again in place. [`Node::until_it_is_to_stop`] tells of the first part that ended without
//! being asked, and then the node has to be stopped like any other time. What is left of it would show old values,
//! find no fault, or let a command stand for longer than it may.
//!
//! The design is the runtime host note, `docs/design/runtime-host.md` (AIO-7), the supervision note,
//! `docs/design/supervision-recovery.md` (AIO-537), and the command authority note,
//! `docs/design/command-authority.md` (AIO-15). What the journal has of a start and a stop is in the data schema note,
//! `docs/design/data-and-service-patterns.md` (AIO-446).

pub mod claims;
mod entries;
pub mod health;
mod journal;
mod lock;
mod parts;
mod specs;
mod start;
mod supervisor;
mod untold;
mod watching;

use std::error::Error;
use std::fmt;
use std::io;
use std::net::SocketAddr;

use kelva_base::clock::{BootId, Clock};
use kelva_base::store::{ChangeError, StoreError};
use kelva_base::supervision::Heartbeat;
use kelva_drivers::bacnet::{InvalidSettings, NetworkSettings};
use kelva_drivers::contract::{Driver, WatchRefused};
use kelva_faults::recorder;
use kelva_points::command::StartRefused;
use kelva_points::table::InvalidPoint;
use kelva_runtime::binding::BindingError;
use tokio::net::TcpSocket;
use tokio::select;
use tokio::sync::watch;
use tracing::error;
use tracing::field::display;

pub use self::claims::{ClaimLeft, ClaimsLeft};
pub use self::health::Health;
use self::health::Told;
use self::journal::Cause;
pub use self::journal::NotCounted;
pub use self::lock::NotLocked;
use self::parts::Parts;
use self::supervisor::Supervisor;
use crate::configuration::Configuration;

/// What a node needs and its configuration does not say.
#[derive(Debug)]
pub struct Outside<Connect> {
    /// The clock of every part.
    pub clock: Clock,
    /// The run of the boot clock that `clock` reads. Claims of another run are checked and released.
    pub boot: BootId,
    /// The [port of the API](bind), which nobody can connect to yet.
    pub port: TcpSocket,
    /// Starts the driver of the network, which marks the heartbeat that it gets. It is called once.
    pub connect: Connect,
}

/// Takes the port of the API, so that a port which is in use is found before anything starts. Nobody can connect
/// before the node listens on it.
///
/// # Errors
///
/// What the operating system says, such as [`io::ErrorKind::AddrInUse`].
pub fn bind(address: SocketAddr) -> io::Result<TcpSocket> {
    let socket = match address {
        SocketAddr::V4(_) => TcpSocket::new_v4()?,
        SocketAddr::V6(_) => TcpSocket::new_v6()?,
    };
    // Without it a node could not start again for a minute after one that closed a connection.
    socket.set_reuseaddr(true)?;
    socket.bind(address)?;
    Ok(socket)
}

/// A part of the node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// The store with the ledger of the claims and the fault events.
    Store,
    /// The driver of the network.
    Driver,
    /// The command path, which alone writes to a device, and ends each claim in time.
    Commands,
    /// What takes the values of the driver into the table.
    Collection,
    /// What stores the fault events.
    Recorder,
    /// The thread that runs the fault rule.
    Scan,
    /// The thread that makes the engines of the rules.
    Loader,
    /// The API.
    Api,
    /// The entry of the [journal](kelva_base::journal) that says how the node has stopped. It is a step of the stop only.
    Journal,
}

impl Part {
    /// Its one name in the log.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Store => "store",
            Self::Driver => "driver",
            Self::Commands => "command authority",
            Self::Collection => "collection",
            Self::Recorder => "event recorder",
            Self::Scan => "scan thread",
            Self::Loader => "loader",
            Self::Api => "API",
            Self::Journal => "journal",
        }
    }

    /// Its one spelling in the entries of the journal, which stay for good.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Store => "store",
            Self::Driver => "driver",
            Self::Commands => "command_authority",
            Self::Collection => "collection",
            Self::Recorder => kelva_faults::store::PART,
            Self::Scan => "scan_thread",
            Self::Loader => "loader",
            Self::Api => "api",
            Self::Journal => "journal",
        }
    }
}

impl fmt::Display for Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A part that ended without being asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    /// The part.
    pub part: Part,
    /// Why, in words for a person.
    pub cause: String,
}

impl fmt::Display for Ended {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the {} ended: {}", self.part, self.cause)
    }
}

/// Why a node is to stop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// Somebody asked for it.
    Asked,
    /// A part ended without being asked.
    Ended(Ended),
    /// What watches the parts ended without being asked, so nobody would see one that hangs.
    Unwatched,
}

/// A node that runs: every part of it was started.
///
/// [Stop](Self::stop) it before the process ends. To drop it is the same as a loss of power: claims stay in the
/// devices until a node finds them in its ledger at its next start.
#[derive(Debug)]
pub struct Node {
    parts: Parts,
    health: Told,
    asked: watch::Receiver<bool>,
    /// Why it stops, as far as that is known.
    cause: Cause,
}

impl Node {
    /// Starts every part in [order](self), and gives the node when all of them are up.
    ///
    /// `asked` tells the node to stop: it becomes true, or its sender is dropped. Do not drop this call instead.
    /// That would be a loss of power for the parts that run.
    ///
    /// The device need not be there. The node waits for it, as it does when the device is lost later.
    ///
    /// # Errors
    ///
    /// [`NotStarted`], when every part that had been started is stopped again.
    pub async fn start<Connect>(
        configuration: Configuration,
        outside: Outside<Connect>,
        asked: watch::Receiver<bool>,
    ) -> Result<Self, NotStarted>
    where
        Connect: FnOnce(NetworkSettings, Clock, Heartbeat) -> Result<Driver, InvalidSettings>,
    {
        let clock = outside.clock.clone();
        let supervisor = Supervisor::start(clock.clone()).map_err(|error| NotStarted {
            why: StartFailed::Supervisor(error),
            stopped: Box::default(),
        })?;
        let mut parts = Parts::under(supervisor);
        match start::start(&configuration, outside, &asked, &mut parts).await {
            Ok(sources) => Ok(Self {
                parts,
                health: Told::new(sources, clock),
                asked,
                cause: Cause::Asked,
            }),
            Err(why) => Err(NotStarted {
                stopped: Box::new(parts.stop(Cause::from(&why)).await),
                why,
            }),
        }
    }

    /// Waits until the node is to stop: somebody asks for it, or a part ends without being asked.
    /// [Stop](Self::stop) it then in either case.
    ///
    /// The log says how the parts are doing while this runs.
    pub async fn until_it_is_to_stop(&mut self) -> Why {
        let why = select! {
            // Without its sender nobody could ask for it any more.
            _ = self.asked.wait_for(|asked| *asked) => return Why::Asked,
            why = self.parts.until_one_ends() => why,
            never = self.health.follow() => match never {},
        };
        if let Why::Ended(ended) = &why {
            let Ended { part, cause } = ended;
            let before = self.parts.supervisor.ended(*part).map(display);
            error!(%part, before, cause, "a part ended without being asked, and the node stops");
            self.parts.ended = Some(ended.clone());
            self.cause = Cause::PartEnded(*part);
        } else {
            error!("nobody watches the parts of the node any more, and the node stops");
            self.cause = Cause::SupervisorEnded;
        }
        why
    }

    /// How the parts are doing now.
    #[must_use]
    pub fn health(&self) -> Health {
        self.health.sources.health()
    }

    /// Stops every part in [order](self), and says how that went. It takes less than four minutes.
    ///
    /// The store stays locked against another node until what this gives is dropped. Do that when nothing of this
    /// node can run any more: at the end of the process, after its runtime was shut down.
    pub async fn stop(self) -> Stopped {
        let Self {
            parts,
            health,
            cause,
            ..
        } = self;
        // It holds the store, which closes only when nothing does any more.
        drop(health);
        parts.stop(cause).await
    }
}

/// Why a node did not start.
#[derive(Debug)]
pub enum StartFailed {
    /// It was told to stop before every part was up.
    Asked,
    /// The operating system gave no thread for what watches the parts.
    Supervisor(io::Error),
    /// The store cannot be locked, or another node has it.
    Lock(NotLocked),
    /// The store cannot be opened, or a table in it is not as this node makes it.
    Store(StoreError),
    /// The store has not counted this start or does not have its entry in the journal, or nobody knows whether it has.
    /// Without a number of its own the node does not run. The next start goes on from what is on the disk then.
    NotCounted(ChangeError<NotCounted>),
    /// The fault events in the store cannot be opened for this part.
    Events(Part, kelva_faults::store::StoreError),
    /// The driver does not take its settings.
    Driver(InvalidSettings),
    /// Command authority did not start, because of the ledger of the claims.
    Commands(StartRefused),
    /// The table does not take a point.
    Point(InvalidPoint),
    /// The driver does not collect a point.
    Watch(WatchRefused),
    /// The rule cannot be bound to its points.
    Rule(BindingError),
    /// The operating system gave no thread for this part.
    Thread(Part, io::Error),
    /// The port of the API cannot be listened on.
    Listen(io::Error),
    /// This part was not up in time: the disk does not answer.
    NoAnswer(Part),
    /// A part ended while it was started.
    Ended(Ended),
}

impl fmt::Display for StartFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asked => f.write_str("the node was told to stop before it was up"),
            Self::Supervisor(error) => {
                write!(f, "there is no thread to watch the parts: {error}")
            }
            Self::Lock(error) => error.fmt(f),
            Self::Store(error) => write!(f, "the store cannot be opened: {error}"),
            Self::NotCounted(error) => write!(f, "this start cannot be counted: {error}"),
            Self::Events(_, error) => {
                write!(f, "the fault events in the store cannot be opened: {error}")
            }
            Self::Driver(error) => write!(f, "the driver does not start: {error}"),
            Self::Commands(error) => write!(f, "command authority does not start: {error}"),
            Self::Point(error) => write!(f, "a point cannot be taken: {error}"),
            Self::Watch(error) => write!(f, "a point cannot be collected: {error}"),
            Self::Rule(error) => write!(f, "the fault rule cannot be bound: {error}"),
            Self::Thread(part, error) => write!(f, "there is no thread for the {part}: {error}"),
            Self::Listen(error) => {
                write!(f, "the port of the API cannot be listened on: {error}")
            }
            Self::NoAnswer(part) => {
                write!(f, "the disk did not answer in time for the {part}")
            }
            Self::Ended(ended) => ended.fmt(f),
        }
    }
}

/// A node that did not start, and how what it had started was stopped again.
#[derive(Debug)]
pub struct NotStarted {
    /// Why.
    pub why: StartFailed,
    /// How the parts that ran were stopped.
    pub stopped: Box<Stopped>,
}

impl fmt::Display for NotStarted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.why.fmt(f)
    }
}

impl Error for NotStarted {}

/// How one step of a stop went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepEnd {
    /// The part ended as it was asked to.
    InOrder,
    /// The part had ended before, for this reason.
    Died(String),
    /// The store did not take what this step writes, or nobody knows whether it did, for this reason.
    NotStored(String),
    /// The part did not end within its limit, and was given up.
    TookTooLong,
}

/// How a node was stopped.
///
/// It holds the locks of the store until it is dropped, so keep it until nothing of the node can run any more.
#[derive(Debug, Default)]
#[must_use]
pub struct Stopped {
    /// Every part that was stopped, in the order in which that was done.
    pub steps: Vec<(Part, StepEnd)>,
    /// What is left of the claims. `None` when the node did not get as far as its ledger. Then nobody knows how
    /// many there are from before.
    pub claims: Option<ClaimsLeft>,
    /// What was lost of the fault events and that no event in the store tells of. `None` when the recorder did not
    /// say.
    pub events: Option<recorder::Stopped>,
    locks: Vec<lock::StoreLock>,
}

impl Stopped {
    /// Whether every part ended as it was asked to, no claim of the node is left on the equipment, and the store
    /// knows that, what the rule said and that the node has stopped.
    ///
    /// It is false when the node did not get as far as its ledger: a claim from before can be on the equipment then.
    #[must_use]
    pub fn is_in_order(&self) -> bool {
        self.parts_are_in_order() && self.claims.as_ref().is_some_and(ClaimsLeft::are_none)
    }

    /// Whether every part ended as it was asked to, and the store has every fault event and the last entry of the
    /// journal. It says nothing of the claims.
    #[must_use]
    pub fn parts_are_in_order(&self) -> bool {
        let mut steps = self.steps.iter();
        steps.all(|(_, end)| *end == StepEnd::InOrder)
            && self.events.unwrap_or_default() == recorder::Stopped::default()
    }
}

#[cfg(test)]
mod tests;
