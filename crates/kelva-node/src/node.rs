//! The whole node: its parts are started in order, watched, and stopped in the reverse order.
//!
//! [`Node::start`] takes a checked [`Configuration`] and starts every part, or none. The binary is a thin shell
//! around it, and a test runs the same node in its own process, on a clock of its own.
//!
//! # The order of the start
//!
//! The site goes from the node file into the store, and every part is built from what the head of the store says then
//! ([`RunsBy`](crate::head::RunsBy)). The parts get from the file itself only what no site revision has: the port and the
//! interface, the level table, the allow list, and how many commands a minute the API takes. The last three they get only
//! once the [journal](kelva_base::journal) has them.
//!
//! 1. The [store](Part::Store) is locked against a second node and opened. When its path turns out to lead
//!    elsewhere then, it is locked there too. Every table that the node uses is compared with what it should be, and the start
//!    [works out](crate::head::work_out) what the head is to say. So whatever is wrong with the site is known before the store
//!    [counts this start](kelva_base::store::start) and has its [entry in the journal](kelva_base::journal), both or neither.
//!    When another version of the engine wrote what the last stop has stored of the fault rules, the journal says so. Then
//!    the start publishes the site of the file, unless the head says it already, and reads the head again. When the file says
//!    something else than before of who may command what, the journal gets that next. After that the recorder of the fault
//!    events opens its table.
//! 2. The [loader](Part::Loader), which makes the engine of the rule. No later step waits for it: a rule without its
//!    engine says that it is loading.
//! 3. The [driver](Part::Driver). It opens its link and asks nothing.
//! 4. [Command authority](Part::Commands): it opens the ledger of the claims with the one write half of the
//!    driver in its hand. So nothing can be written to a device before the ledger is open.
//! 5. The [collection](Part::Collection) of the points. From here on the driver reads.
//! 6. The [recorder](Part::Recorder) of the fault events. Then the store gets the program and the binding of the rule when
//!    it does not have them. After that come the [state writer](Part::StateWriter), which has nothing to store before the
//!    stop, and the [scan thread](Part::Scan) with the rule. So no frame runs before the store has the records, and command
//!    authority has the claims from before whatever comes of that.
//! 7. The [API](Part::Api). Its port is taken before the first part starts and listens only now, so nobody
//!    can even connect before everything behind it is there. The log has the address that it listens on before
//!    anybody gets an answer, because the operating system may have chosen the port.
//!
//! A start that fails, or that is told to stop, stops what it had started, in the order below. It looks whether
//! it is told to between two steps, and while it waits for the answer to a question.
//!
//! **Such a start releases a value that the last run has left only when it came as far as command authority.** One that ends
//! before that, for example because the head is not right, sends nothing. The value stays on the equipment and its claim in the
//! ledger, until a start gets through.
//!
//! **The first poll of a device comes within 300 seconds and the node runs within 380, or the start has failed.** That is 20
//! seconds for each step at the disk. Fourteen come before the first poll: to lock the store, to open it and to lock it where
//! its path leads, the tables, the head, what the head is to say, the count, the drafts of earlier starts, the new draft, its
//! publication, the head once more, what the file says of who may command what, the table of the recorder, and the ledger.
//! Two questions with 10 seconds each come on top, and without an answer the start goes on:
//! [who has set the time zone](crate::head::who_set_the_zone), and
//! [who has decided what feeds the rule](crate::head::SaidByTheHead::who_decided). Four steps come after the first poll: what
//! the start stores of the rule, the first connections of the state writer and of the API, and the last state of the rule.
//! Whoever starts the node has to give it that long. With a disk that is not busy all of it takes less than a second. The node
//! asks [the service manager](ServiceManager) for the time of each step and question before that begins, and says after the
//! last one that it is ready.
//!
//! # The order of the stop
//!
//! The limits are in the specification of each part.
//!
//! | Step | What it does | Limit |
//! | --- | --- | --- |
//! | API | takes nothing new, and lets the requests that run end | 12 s |
//! | Scan thread | finishes the frame that runs, looks at [the clock](Timekeeping) once more, and [captures](kelva_runtime::scan::ScanPool::stop_and_capture) the last state of each fault rule | 3 s |
//! | State writer | stores what was captured, for the next start only, and deletes what earlier starts have left of it | 8 s |
//! | Recorder | stores the events of the frames that wait, and then the node counts what is left | 17 s |
//! | Command authority | releases every claim that is open, [each slot that is still the node's](claims), and stores that | 184 s |
//! | Driver | marks every point down and lets go of its link | 5 s |
//! | Collection | takes the last marks into the table | 2 s |
//! | Loader | ends the engine that it makes, if it can soon | 1 s |
//! | Journal | stores the changes of parts that wait, and says in the [journal](kelva_base::journal) that this start has stopped, and why, if the start was counted | 12 s |
//! | Store | waits up to 3 s for a checkpoint that runs, closes, and empties its log into the file | 5 s |
//!
//! Each step has a limit of its own, so a slow one takes nothing from those after it, and the whole takes about four
//! minutes at most. The releases go on only as long as claims end: they are given up when none has ended for 20 seconds,
//! and at once when the driver says that the device is lost. So a stop takes about half a second for each claim with a
//! device that answers. The last lines about what the node uses come after the last step, and have two seconds.
//!
//! A step that takes too long is given up and the next one begins: what a claim left in a device matters more than a
//! request that hangs. [`Stopped`] says how each one went.
//!
//! What was given up may still run, and may come free during the releases. So the API commands through a [handle of its
//! own](kelva_points::command::NodeCommands::for_part), with a [fence](kelva_base::supervision::Fence) that the node
//! closes when the step of the API is over, however that went, and before the next one begins. From then on command
//! authority refuses what the API has asked for and what had not begun. The releases go through the node's own handle.
//!
//! The scan thread waits neither for the disk nor for the state writer. When its look at the clock finds that time was lost,
//! hangs or panics, it captures nothing, and its rules start fresh. What it has captured is stored also when it was given
//! up after that. What the [state writer](kelva_runtime::state_writer) cannot store in its time is lost, and the log says of
//! how many rules: they start fresh, and the releases begin.
//!
//! The store cannot be closed while a part can still write to it: each part that writes holds it open. One
//! that was given up may do so until the process ends, and that is the same as a loss of power at that moment.
//!
//! # Two runtimes
//!
//! The core parts run where [`Node::start`] is called, and the services that are tasks on a [runtime of their
//! own](ServiceRuntime), when whoever starts the node gives them another one. So no service that blocks its worker, and no
//! flood of requests, holds up a claim or a release.
//!
//! When every worker of the services is blocked, nobody serves the API any more. The node goes on, and its log says after
//! thirty seconds that a restart brings the API back. When the runtime of the core does nothing for ten seconds, the
//! process [ends](CoreFault::CoreRuntime) as for a core part that hangs.
//!
//! # A part that hangs
//!
//! A supervisor on a thread of its own has the state of every part, and looks at a [heartbeat](Heartbeat) that each of
//! them marks, except the store. One that was silent for ten seconds counts as stalled until it marks again. The
//! recorder, the loader, the state writer and the API have thirty seconds, because the node controls the equipment without
//! them. The log says so, and the [journal](kelva_base::journal) has it, but for a part that hangs and goes on again and
//! again: that one has one entry a minute, or one an hour when it is replaced each time and never parked for it. When the
//! store does not take an entry, there is another one a minute later.
//!
//! These four are services: one that hangs is given up then, and another one takes its place. Every other part is a core
//! part, and the node cannot go on without it: the process [ends at once](CoreFault).
//!
//! The same thread watches [the clock](Timekeeping): whether its time of day can be trusted, and whether somebody has set
//! it. The answer is one for the whole node, and the journal has each change of it.
//!
//! [The service manager](ServiceManager) hears from that thread that the node goes on, for as long as no core part has failed,
//! and in a stop until the last step is through. So it can end a node whose own end hangs.
//!
//! # A part that ends by itself
//!
//! When a core part ends without being asked, the process ends as for one that hangs. A service is started again in place,
//! after a wait that doubles from one second. When the recorder, the loader or the state writer fails a fourth time in ten
//! minutes, or two of its threads hang, it is parked: it stays down until the node is started again. The node and every rule
//! that has its engine go on.
//!
//! The next recorder [goes on](kelva_faults::recorder) with the events that wait. While none runs, the frames wait in their
//! queue, and those that find no room are counted. When the disk hangs while the next one starts, the node waits for that
//! start and begins no other, so it has no recorder until the disk goes on. One that holds the store for too long by its own
//! doing ends, and is parked for the second time in ten minutes. When the disk is what holds it up, it stays and tries again
//! by itself. A call to the disk that takes longer than the thirty seconds has it replaced as when it hangs elsewhere, and the
//! wait before the next one doubles, but this is none of the four failures.
//!
//! The API is never parked, because nobody could see a point or end a command without it. However often it fails, another
//! one is started after a minute at the latest, on the same socket. That one waits for a disk that hangs. From the moment
//! when an API ends or is given up, its connections end and it begins no further write. One that has begun goes on.
//!
//! # The end of the process at once
//!
//! The node releases nothing then, and [`Outside::exit`] ends the process with a code of its own. Every claim stays on the
//! equipment and in the ledger, and the next start goes on with it. A release would need the very parts that failed. The
//! same happens when the supervisor itself ends, because nobody would see a part that hangs. Whoever runs the node has to
//! end the process in the same way when the task that does so panics.
//!
//! A stop that was asked for goes before that, and a stop that has begun is not cut short for a part that fails. It is
//! only when it takes longer than all of its steps and ten seconds more.
//!
//! The design is the runtime host note, `docs/design/runtime-host.md` (AIO-7), the supervision note,
//! `docs/design/supervision-recovery.md` (AIO-537), and the command authority note,
//! `docs/design/command-authority.md` (AIO-15). What the journal has of a start and a stop is in the data schema note,
//! `docs/design/data-and-service-patterns.md` (AIO-446).

mod api;
mod aside;
pub mod claims;
mod codes;
mod entries;
mod file_authority;
mod flash;
pub mod health;
mod journal;
mod lock;
mod metering;
mod parts;
mod records;
mod runtimes;
mod service_manager;
mod snapshots;
mod specs;
mod start;
mod starts;
mod supervisor;
mod timekeeping;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the service that runs it comes with the next pull request"
    )
)]
mod told;
mod untold;
mod watching;
mod zone_data;

use std::error::Error;
use std::fmt;
use std::io;
use std::net::SocketAddr;

use kelva_base::clock::{BootId, Clock};
use kelva_base::meter::Meter;
use kelva_base::store::{ChangeError, StoreError};
use kelva_base::supervision::Heartbeat;
use kelva_drivers::bacnet::{InvalidSettings, IpPort, NetworkSettings};
use kelva_drivers::contract::{Driver, WatchRefused};
use kelva_faults::recorder;
use kelva_points::command::StartRefused;
use kelva_points::table::InvalidPoint;
use kelva_runtime::binding::BindingError;
use tokio::net::TcpSocket;
use tokio::select;
use tokio::sync::watch;

pub use self::claims::{ClaimLeft, ClaimsLeft, ClaimsNotKnown};
use self::codes::codes;
pub use self::file_authority::NotJournaled;
pub use self::health::Health;
use self::health::Told;
use self::journal::Cause;
pub use self::journal::NotCounted;
pub(crate) use self::journal::fresh_id;
pub use self::lock::NotLocked;
use self::metering::Metering;
use self::parts::Parts;
pub use self::records::NotRecorded;
use self::runtimes::CoreRuntime;
pub use self::runtimes::ServiceRuntime;
pub use self::service_manager::ServiceManager;
pub use self::specs::{LAST_LINES, LAST_WORK};
pub(crate) use self::start::{NO_LONGER, TABLES};
use self::supervisor::Supervisor;
pub use self::supervisor::{CoreFault, Exit};
pub use self::timekeeping::Timekeeping;
use crate::configuration::Configuration;
use crate::head::{NoHead, of_the_store};

/// What a node needs and its configuration does not say.
#[derive(Debug)]
pub struct Outside<Connect> {
    /// The clock of every part.
    pub clock: Clock,
    /// What tells whether `clock` has the right time of day.
    pub timekeeping: Timekeeping,
    /// The run of the boot clock that `clock` reads. Claims of another run are checked and released.
    pub boot: BootId,
    /// The [port of the API](bind), which nobody can connect to yet.
    pub port: TcpSocket,
    /// Starts the driver of the network on a UDP port of the node. It marks the heartbeat that it gets. It is called once.
    pub connect: Connect,
    /// Where the services of the node run that are tasks, such as the API. The core of the node needs nothing from it.
    pub services: ServiceRuntime,
    /// Ends the process when the node cannot go on.
    pub exit: Exit,
    /// Who is told that the node runs, and that it goes on.
    pub manager: ServiceManager,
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
    /// The thread that stores the last states of the fault rules when the node stops.
    StateWriter,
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
            Self::StateWriter => "state writer",
            Self::Api => "API",
            Self::Journal => "journal",
        }
    }
}

codes! {
    /// Its one spelling in the entries of the journal, which stay for good.
    Part {
        Store => "store",
        Driver => "driver",
        Commands => "command_authority",
        Collection => "collection",
        Recorder => kelva_faults::store::PART,
        Scan => "scan_thread",
        Loader => "loader",
        StateWriter => kelva_runtime::state_writer::PART,
        Api => "api",
        Journal => "journal",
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
    /// A part ended without being asked. When it is a [core part](CoreFault), somebody has asked for the stop as well, at
    /// the last moment.
    Ended(Ended),
}

/// A node that runs: every part of it was started.
///
/// [Stop](Self::stop) it before the process ends. To drop it is the same as a loss of power: claims stay in the
/// devices until a node finds them in its ledger at its next start.
#[derive(Debug)]
pub struct Node {
    parts: Parts,
    health: Told,
    metering: Metering,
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
    /// The runtime that this is called in is the one of the core parts, and [`Outside::services`] that of the services. They
    /// may be the same. The supervisor keeps the timers of both going.
    ///
    /// # Errors
    ///
    /// [`NotStarted`], when every part that had been started is stopped again.
    pub async fn start<Connect>(
        configuration: Configuration,
        outside: Outside<Connect>,
        mut asked: watch::Receiver<bool>,
    ) -> Result<Self, NotStarted>
    where
        Connect:
            FnOnce(IpPort, NetworkSettings, Clock, Heartbeat) -> Result<Driver, InvalidSettings>,
    {
        let clock = outside.clock.clone();
        let meter = Meter::new(clock.clone());
        let (core, services) = (CoreRuntime::of_this_task(), &outside.services);
        let (exit, manager) = (outside.exit.clone(), outside.manager.clone());
        let supervisor =
            Supervisor::start(clock.clone(), &core, services, asked.clone(), exit, manager);
        let supervisor = supervisor.map_err(|error| NotStarted {
            why: StartFailed::Supervisor(error),
            stopped: Box::default(),
        })?;
        let mut parts = Parts::under(supervisor);
        match start::start(configuration, outside, &core, &asked, &mut parts).await {
            Ok(sources) => {
                parts.supervisor.is_up();
                Ok(Self {
                    parts,
                    metering: Metering::of(meter, &sources.store, clock.clone())
                        .with_memory_of(&sources)
                        .with_starts_of(&sources, clock.clone())
                        .with_late_frames_of(&sources)
                        .with(sources.flash.clone()),
                    health: Told::new(sources, clock),
                    asked,
                    cause: Cause::Asked,
                })
            }
            Err(why) => Err(give_up(why, parts, &mut asked).await),
        }
    }

    /// Waits until the node is to stop: somebody asks for it, or a service ends that nothing starts again. None is like that
    /// today. [Stop](Self::stop) it then in either case. It does not come back when the node cannot go on, because the process
    /// [ends](CoreFault) then.
    ///
    /// The log says how the parts are doing while this runs.
    pub async fn until_it_is_to_stop(&mut self) -> Why {
        let is_unwatched = self.parts.supervisor.end();
        let ended = select! {
            // A stop that was asked for goes before anything that failed.
            biased;
            // Without its sender nobody could ask for it any more.
            _ = self.asked.wait_for(|asked| *asked) => return Why::Asked,
            ended = self.parts.until_one_ends() => ended,
            () = is_unwatched => match self.parts.supervisor.is_gone() {},
            never = self.health.follow() => match never {},
            never = self.metering.follow() => match never {},
        };
        self.cause = Cause::PartEnded(ended.part);
        self.parts.lost(ended.clone(), &mut self.asked).await;
        Why::Ended(ended)
    }

    /// What the node uses itself. Whatever else writes to the disk adds itself here, such as the log.
    #[must_use]
    pub const fn meter(&self) -> &Meter {
        &self.metering.meter
    }

    /// How the parts are doing now, for a test. This waits for the lock of nearly every part, that of the driver too, and one
    /// that hangs would hold up whoever asks. So nothing in the product may call it: the log of the node asks past the
    /// driver, and a service never has the node.
    #[must_use]
    pub fn health(&self) -> Health {
        self.health.sources.health()
    }

    /// Stops every part in [order](self), and says how that went. It takes about four minutes at most, and the supervisor
    /// ends the process when it does not come back then.
    ///
    /// The store stays locked against another node until what this gives is dropped. Do that when nothing of this
    /// node can run any more: at the end of the process, after its runtime was shut down.
    pub async fn stop(self) -> Stopped {
        let Self {
            parts,
            health,
            metering,
            cause,
            ..
        } = self;
        // Both hold the store, which closes only when nothing does any more.
        drop(health);
        metering.let_go_of_the_store();
        let stopped = parts.stop(cause).await;
        metering.tell_the_last().await;
        stopped
    }
}

/// Stops the parts that a start which failed has started, unless it failed because a core part has ended. The process
/// [ends](CoreFault) then, and this does not come back.
async fn give_up(
    why: StartFailed,
    mut parts: Parts,
    asked: &mut watch::Receiver<bool>,
) -> NotStarted {
    if let StartFailed::Ended(ended) = &why {
        parts.lost(ended.clone(), asked).await;
    }
    NotStarted {
        stopped: Box::new(parts.stop(Cause::from(&why)).await),
        why,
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
    /// The store has no site that this node could run by. When that is because of the site, the start is not counted.
    Head(Box<NoHead>),
    /// The store has not counted this start or does not have its entry in the journal, or nobody knows whether it has.
    /// Without a number of its own the node does not run. The next start goes on from what is on the disk then.
    NotCounted(ChangeError<NotCounted>),
    /// The journal does not have what the node file says of the allow list, the level table and the commands per minute, or
    /// nobody knows whether it has. Nothing goes by them without that. The next start goes on from what is on the disk then.
    FileAuthority(NotJournaled),
    /// The fault events in the store cannot be opened for this part.
    Events(Part, kelva_faults::store::StoreError),
    /// The driver does not take its settings.
    Driver(InvalidSettings),
    /// Command authority did not start, because of the ledger of the claims.
    Commands(StartRefused),
    /// The claims in the store cannot be opened for this part.
    Claims(Part, StoreError),
    /// The table does not take a point.
    Point(InvalidPoint),
    /// The driver does not collect a point.
    Watch(WatchRefused),
    /// The rule cannot be bound to its points.
    Rule(BindingError),
    /// The store does not have the program and the binding of the rule, or nobody knows whether it has. Without them nobody
    /// could say later what ran, so the rule does not run. The next start goes on from what is on the disk then.
    NotRecorded(NotRecorded),
    /// The operating system gave no thread for this part.
    Thread(Part, io::Error),
    /// The port of the API cannot be listened on.
    Listen(io::Error),
    /// This part was not up in time: the disk does not answer.
    NoAnswer(Part),
    /// The first look at the clock did not come to its end in time: the system does not answer.
    Clock,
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
            Self::Store(error) => write!(
                f,
                "the store cannot be opened: {error}. {}",
                of_the_store(error)
            ),
            Self::Head(why) => why.fmt(f),
            Self::NotCounted(error) => write!(f, "this start cannot be counted: {error}"),
            Self::FileAuthority(why) => write!(
                f,
                "the start cannot record what the node file says of the allow list, the level table and the commands per minute: \
                 {why}"
            ),
            Self::Events(_, error) => {
                write!(f, "the fault events in the store cannot be opened: {error}")
            }
            Self::Driver(error) => write!(f, "the driver does not start: {error}"),
            Self::Commands(error) => write!(f, "command authority does not start: {error}"),
            Self::Claims(part, error) => {
                write!(
                    f,
                    "the claims in the store cannot be opened for the {part}: {error}"
                )
            }
            Self::Point(error) => write!(f, "a point cannot be taken: {error}"),
            Self::Watch(error) => write!(f, "a point cannot be collected: {error}"),
            Self::Rule(error) => write!(f, "the fault rule cannot be bound: {error}"),
            Self::NotRecorded(error) => write!(
                f,
                "the store does not take what the fault rule runs with: {error}"
            ),
            Self::Thread(part, error) => write!(f, "there is no thread for the {part}: {error}"),
            Self::Listen(error) => {
                write!(f, "the port of the API cannot be listened on: {error}")
            }
            Self::NoAnswer(part) => {
                write!(f, "the disk did not answer in time for the {part}")
            }
            Self::Clock => f.write_str("the clock of the system did not answer in time"),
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
#[derive(Debug)]
#[must_use]
pub struct Stopped {
    /// Every part that was stopped, in the order in which that was done.
    pub steps: Vec<(Part, StepEnd)>,
    /// What is left of the claims, or why nobody knows how many there are.
    pub claims: Result<ClaimsLeft, ClaimsNotKnown>,
    /// What is lost of the fault events and that no event in the store tells of, also when no recorder ran any more. One that
    /// was given up may still store some of them. `None` when no recorder was started, or when nobody knows.
    pub events: Option<recorder::Stopped>,
    locks: Vec<lock::StoreLock>,
    /// It counts the time until the process ends. `None` when nothing was started.
    supervisor: Option<Supervisor>,
}

impl Default for Stopped {
    /// The stop of a node of which nothing was started.
    fn default() -> Self {
        Self {
            steps: Vec::new(),
            claims: Err(ClaimsNotKnown::NotOpened),
            events: None,
            locks: Vec::new(),
            supervisor: None,
        }
    }
}

/// Says that the supervisor does not end the process any more. So the last line of the log is for whoever has this.
/// [`Stopped::process_ends`] gives it.
#[derive(Debug)]
#[must_use]
pub struct LastLine(());

impl Stopped {
    /// Says that the process ends now, so that nobody ends it because the stop takes too long. Call it when nothing of the
    /// node can run any more, and then end the process.
    ///
    /// It does not come back when the process is ending already, because the stop [took too long](CoreFault::StopTooLong).
    /// So there is one end, with one last line and one exit code.
    pub fn process_ends(&self) -> LastLine {
        if let Some(supervisor) = &self.supervisor
            && !supervisor.has_stopped()
        {
            supervisor.ends_the_process_without_a_runtime();
        }
        LastLine(())
    }

    /// Whether every part ended as it was asked to, no claim of the node is left on the equipment, and the store
    /// knows that, what the rule said and that the node has stopped.
    ///
    /// It is false when nobody knows how many claims are left: one can be on the equipment then.
    #[must_use]
    pub fn is_in_order(&self) -> bool {
        self.parts_are_in_order() && self.claims.as_ref().is_ok_and(ClaimsLeft::are_none)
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
