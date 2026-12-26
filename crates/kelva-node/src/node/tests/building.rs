//! A building with one device, and a node that can run in it.

use std::fmt::Debug;
use std::fs;
use std::future::poll_fn;
use std::io;
use std::net::SocketAddr;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::Poll;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bacnet_types::primitives::PropertyValue;
use kelva_base::clock::trust::{ClockTrust, SimulatedTrust};
use kelva_base::clock::{BootId, Clock, SimulatedClock};
use kelva_base::id::{DeviceId, EquipmentId, Id, Kind, NetworkId, PointId};
use kelva_base::supervision::Heartbeat;
use kelva_base::time_zone::SystemZones;
use kelva_bench_device::{DeviceOptions, InMemoryLink, Point as Simulated, SimulatedDevice};
use kelva_drivers::bacnet::{InvalidSettings, IpPort, NetworkSettings, start_on};
use kelva_drivers::contract::Driver;
use kelva_kernel_clock::KernelClock;
use serde_json::{Value as Json, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::runtime::Handle;
use tokio::select;
use tokio::sync::watch;
use tokio::task::AbortHandle;
use tokio::time::sleep;
use tracing::subscriber::DefaultGuard;

use super::made_up_zones;
use crate::configuration::{Configuration, check};
use crate::node::{
    ClaimLeft, CoreFault, Exit, Node, NotStarted, Outside, ServiceRuntime, Stopped, Timekeeping,
    bind,
};

pub const SECOND: Duration = Duration::from_secs(1);

/// The device's instance.
pub const DEVICE: u32 = 1001;

/// The node's slot for an operator.
const OPERATOR: usize = 8;

/// The clock of the node moves in steps of this length, along with that of the tests.
const STEP: Duration = Duration::from_millis(50);

/// How long [`until`] waits at most.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

pub const ON: PropertyValue = PropertyValue::Enumerated(1);
pub const OFF: PropertyValue = PropertyValue::Enumerated(0);

/// The id number `number` of its kind.
pub fn id<K: Kind>(number: u8) -> Id<K> {
    Id::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

pub fn fan() -> PointId {
    id(1)
}

pub fn status() -> PointId {
    id(2)
}

pub fn setpoint() -> PointId {
    id(3)
}

/// The operating mode number `number`, of those that a building [may have](Building::with_modes).
pub fn mode(number: u32) -> PointId {
    let made = UNIX_EPOCH + Duration::from_millis(number.into());
    Id::mint(made, [77; 10]).unwrap()
}

/// The claims that a stop lists, of a node that had its ledger.
pub fn left(stopped: &Stopped) -> &[ClaimLeft] {
    &stopped.claims.as_ref().unwrap().claims
}

/// The run of the boot clock with this name.
pub fn boot(name: &str) -> BootId {
    BootId::new(name).unwrap()
}

/// The answer for a clock that nobody trusts.
pub fn untrusted() -> ClockTrust {
    SimulatedTrust::untrusted().trust()
}

/// What the system of a test says of its clock. It cannot say, until the test sets something else.
#[derive(Clone)]
pub struct System {
    kernel: Arc<Mutex<Option<KernelClock>>>,
    /// What happens right after the next answer of the kernel.
    then: Arc<Mutex<Option<Then>>>,
    /// The same for the next answer to a scan thread.
    then_on_a_scan_thread: Arc<Mutex<Option<Then>>>,
    chips: PathBuf,
}

type Then = Box<dyn FnOnce() + Send>;

impl System {
    /// One whose clock chips are in `folder`. It has none yet.
    pub fn in_folder(folder: &Folder) -> Self {
        Self {
            kernel: Arc::default(),
            then: Arc::default(),
            then_on_a_scan_thread: Arc::default(),
            chips: folder.0.join("rtc"),
        }
    }

    /// The kernel says from now on that the clock is synchronised, or that it is not.
    pub fn says(&self, is_synchronised: bool) {
        self.says_within(is_synchronised, SECOND / 10);
    }

    /// The same, and that the clock can be off by so much.
    pub fn says_within(&self, is_synchronised: bool, max_error: Duration) {
        *self.kernel.lock().unwrap() = Some(KernelClock {
            is_synchronised,
            max_error,
        });
    }

    /// The kernel cannot say it any more.
    pub fn cannot_say(&self) {
        *self.kernel.lock().unwrap() = None;
    }

    /// Does this right after the next answer of the kernel, before anybody can do anything with it.
    pub fn after_an_answer(&self, then: impl FnOnce() + Send + 'static) {
        *self.then.lock().unwrap() = Some(Box::new(then));
    }

    /// Does this right after the next answer of the kernel to a scan thread, on that thread. Such a thread asks once: after
    /// its last frame.
    pub fn after_an_answer_to_a_scan_thread(&self, then: impl FnOnce() + Send + 'static) {
        *self.then_on_a_scan_thread.lock().unwrap() = Some(Box::new(then));
    }

    /// The clock chip `name` has these two texts from now on.
    pub fn chip(&self, name: &str, hctosys: &str, since_epoch: &str) {
        let folder = self.chips.join(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("hctosys"), hctosys).unwrap();
        fs::write(folder.join("since_epoch"), since_epoch).unwrap();
    }

    /// The clock chip `name`, which the system took its time from, has no answer until somebody writes one into the pipe that
    /// this gives.
    #[cfg(unix)]
    pub fn chip_that_hangs(&self, name: &str) -> PathBuf {
        self.chip(name, "1\n", "");
        let pipe = self.chips.join(name).join("since_epoch");
        fs::remove_file(&pipe).unwrap();
        let made = std::process::Command::new("mkfifo").arg(&pipe).status();
        assert!(made.unwrap().success());
        pipe
    }

    /// What a node asks. Its build is of 1970.
    pub fn timekeeping(&self) -> Timekeeping {
        let (kernel, then) = (Arc::clone(&self.kernel), Arc::clone(&self.then));
        let on_a_scan_thread = Arc::clone(&self.then_on_a_scan_thread);
        Timekeeping {
            kernel: Box::new(move || {
                let says = *kernel.lock().unwrap();
                let name = thread::current().name().map(str::to_owned);
                let then = match name.is_some_and(|name| name.starts_with("kelva-scan")) {
                    true => &on_a_scan_thread,
                    false => &then,
                };
                let then = then.lock().unwrap().take();
                then.into_iter().for_each(|then| then());
                says.ok_or_else(|| std::io::ErrorKind::Unsupported.into())
            }),
            chips: self.chips.clone(),
            build_date: Some(SystemTime::UNIX_EPOCH),
        }
    }
}

/// Waits for something that a thread of the node does. Such a thread waits in real time, so this does too: for one minute
/// of real time at most, also on a runtime whose clock is paused. That is half of the time after which a test is killed
/// with no message.
pub async fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let began = std::time::Instant::now();
    while !is_so() {
        let waited = began.elapsed();
        assert!(waited < LONGEST_WAIT, "not within one minute: {what}");
        thread::sleep(Duration::from_millis(1));
        sleep(STEP).await;
    }
}

/// Runs the task of a node until it takes the exit of the process itself, which cuts it off there.
pub async fn until_it_ends_the_process<T: Debug>(node: impl Future<Output = T>) {
    let mut node = pin!(node);
    let runs = poll_fn(|context| {
        let runs = AssertUnwindSafe(|| node.as_mut().poll(context));
        match catch_unwind(runs) {
            Ok(came) => came.map(Some),
            Err(_) => Poll::Ready(None),
        }
    });
    select! {
        biased;
        came = runs => assert!(came.is_none(), "{came:?}, and the process goes on"),
        () = until("the node ends the process", || false) => {}
    }
}

/// What the nodes of a test have in the place of the end of their process. Nothing of a process goes on after that, and
/// here only the one that ended it does not.
#[derive(Clone, Default)]
pub struct Exits {
    taken: Arc<Mutex<Vec<CoreFault>>>,
    supervisor_fails: Arc<AtomicBool>,
}

impl Exits {
    pub fn door(&self) -> Exit {
        let exits = self.clone();
        Exit::new(move |fault| {
            exits.lock().push(fault);
            let is_supervisor = thread::current().name() == Some("kelva-watch");
            if is_supervisor && !exits.supervisor_fails.load(Ordering::SeqCst) {
                loop {
                    thread::park();
                }
            }
            resume_unwind(Box::new("the process has ended"))
        })
    }

    /// Lets the thread of a supervisor fail at the exit from now on. It has said why the process ends then, and does not
    /// end it.
    pub fn fail_in_the_supervisor(&self) {
        self.supervisor_fails.store(true, Ordering::SeqCst);
    }

    fn lock(&self) -> MutexGuard<'_, Vec<CoreFault>> {
        self.taken.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a node has ended its process.
    pub fn has_one(&self) -> bool {
        !self.lock().is_empty()
    }

    /// Every one since this was asked last.
    pub fn take(&self) -> Vec<CoreFault> {
        std::mem::take(&mut *self.lock())
    }
}

/// An empty folder that is gone when the test ends.
pub struct Folder(pub PathBuf);

impl Folder {
    /// The path for a store in it.
    pub fn store(&self) -> PathBuf {
        self.0.join("node.db")
    }

    pub fn new() -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("kelva-node-parts-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // One that a killed test of an earlier process with this number left behind.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// What is there when no node runs.
pub struct Building {
    pub clock: SimulatedClock,
    pub system: System,
    /// The zone data of its operating system. It has none until a test sets another.
    pub zones: SystemZones,
    pub link: InMemoryLink,
    pub device: SimulatedDevice,
    /// The ends of a process that the test expects. It takes them.
    pub exits: Exits,
    pub folder: Folder,
    /// It moves the clock of the node.
    pub time: AbortHandle,
    /// How many operating modes its file has.
    pub modes: u32,
    /// Where the services of its nodes run. Without one that is where the node runs.
    pub services: Option<Handle>,
    /// What somebody has edited in the file of the node: each text that is taken away, and the one in its place.
    pub edits: Vec<(String, String)>,
    /// Held while a claim is renewed. Whoever moves the clock on by more than the time of that claim takes it too, or the
    /// claim has no time left on its way to the device.
    pub commands: tokio::sync::Mutex<()>,
}

impl Drop for Building {
    fn drop(&mut self) {
        self.time.abort();
        let exits = self.exits.take();
        assert!(exits.is_empty() || thread::panicking(), "{exits:?}");
    }
}

impl Building {
    pub async fn new() -> Self {
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_797_690_600);
        let clock = SimulatedClock::starting_at(start);
        let passing = clock.clone();
        let time = tokio::spawn(async move {
            loop {
                passing.advance(STEP);
                sleep(STEP).await;
            }
        });
        let folder = Folder::new();
        let link = InMemoryLink::new();
        let options = DeviceOptions {
            instance: DEVICE,
            clock: None,
        };
        Self {
            device: SimulatedDevice::start_on(&link, options).await.unwrap(),
            clock,
            link,
            exits: Exits::default(),
            system: System::in_folder(&folder),
            zones: made_up_zones::none(),
            folder,
            time: time.abort_handle(),
            modes: 0,
            services: None,
            edits: Vec::new(),
            commands: tokio::sync::Mutex::default(),
        }
    }

    /// The building with this many operating modes besides, each of which may be commanded.
    pub async fn with_modes(count: u32) -> Self {
        let mut building = Self::new().await;
        for number in 1..=count {
            building.device.add_mode_selector(number).await.unwrap();
        }
        building.modes = count;
        building
    }

    /// The building with a node that has heard of its device.
    pub async fn with_node() -> (Self, Running) {
        let building = Self::new().await;
        let node = building.start("first").await;
        (building, node)
    }

    /// The path of the node's store.
    pub fn store(&self) -> PathBuf {
        self.folder.store()
    }

    /// The file of the node, which has to pass its check.
    pub fn configuration(&self) -> Configuration {
        check(self.file().as_bytes(), &self.zones).unwrap_or_else(|refused| panic!("{refused}"))
    }

    /// The fan and its status feed the rule. The fan and the setpoint may be commanded.
    pub fn file(&self) -> String {
        let network: NetworkId = id(1);
        let device: DeviceId = id(1);
        let equipment: EquipmentId = id(1);
        let (fan, status, setpoint) = (fan(), status(), setpoint());
        let bundle = open_control_library::bundle("AHU-0039").unwrap();
        let rule = kelva_runtime::rule::FaultRule::load(bundle).unwrap();
        let key = rule.identity().key;
        let store = self.store();
        let store = store.to_str().unwrap();
        let (mut modes, mut allowed) = (String::new(), String::new());
        for number in 1..=self.modes {
            let id = mode(number);
            modes += &format!(
                r#"
[[points]]
id = "{id}"
name = "Operating mode {number}"
device = "{device}"
object_type = "multi-state-value"
object_instance = {number}
property = "present-value"
kind = "multistate"
range = [1, 4]
stale_after_seconds = 60
"#
            );
            allowed += &format!(", \"{id}\"");
        }
        let address = self.link.device_address();
        let (interface, broadcast) = match address.ip().is_loopback() {
            true => ("127.0.0.1", "127.0.0.1"),
            false => ("192.0.2.1", "192.0.2.255"),
        };
        let mut file = format!(
            r#"
[network]
id = "{network}"
interface = "{interface}"
port = 47808
broadcast = "{broadcast}"

[device]
id = "{device}"
instance = {DEVICE}
address = "{address}"

[[points]]
id = "{fan}"
name = "Supply fan command"
device = "{device}"
object_type = "binary-output"
object_instance = 1
property = "present-value"
kind = "boolean"
stale_after_seconds = 14

[[points]]
id = "{status}"
name = "Supply fan status"
device = "{device}"
object_type = "binary-input"
object_instance = 1
property = "present-value"
kind = "boolean"
stale_after_seconds = 14

[[points]]
id = "{setpoint}"
name = "Supply air temperature setpoint"
device = "{device}"
object_type = "analog-value"
object_instance = 1
property = "present-value"
kind = "number"
unit = "DEG_C"
scale = "absolute"
range = [10, 30]
stale_after_seconds = 60
{modes}
[rule]
library_id = "AHU-0039"
program_key = "{key}"
equipment = "{equipment}"

[[rule.inputs]]
input = "Start_Stop_Command__Supply_Fan"
point = "{fan}"

[[rule.inputs]]
input = "Fan_On_Off_Status__Supply_Fan"
point = "{status}"

[level_table]
confirmed = true
confirmed_by = "Grace"
confirmed_at = 2026-12-19T14:30:00Z

[level_table.priorities]
emergency = 7
operator = 8
demand = 10
agent = 12
request = 13
sequence = 14
schedule = 15

[allow_list]
points = ["{fan}", "{setpoint}"{allowed}]

[store]
path = "{store}"

[api]
address = "127.0.0.1:8080"
"#
        );
        for (old, new) in &self.edits {
            assert_eq!(file.matches(old).count(), 1, "{old}");
            file = file.replace(old, new);
        }
        file
    }

    /// Starts a node in this run of the boot clock, and waits until it has read its points.
    pub async fn start(&self, boot: &str) -> Running {
        let node = self.try_start(boot).await.unwrap();
        node.until_it_has_read().await;
        node
    }

    /// Starts a node.
    pub async fn try_start(&self, boot: &str) -> Result<Running, NotStarted> {
        let (ask, asked) = watch::channel(false);
        let connect = self.connect();
        self.start_with(boot, connect, ask, asked).await
    }

    /// What starts the driver on the link of the building. That one has no UDP port.
    pub fn connect(
        &self,
    ) -> impl FnOnce(IpPort, NetworkSettings, Clock, Heartbeat) -> Result<Driver, InvalidSettings> + use<>
    {
        let link = self.link.clone();
        move |_, settings, clock, heartbeat| {
            start_on(settings, clock, heartbeat, move || Ok(link.node_port()))
        }
    }

    pub async fn start_with<Connect>(
        &self,
        name: &str,
        connect: Connect,
        ask: watch::Sender<bool>,
        asked: watch::Receiver<bool>,
    ) -> Result<Running, NotStarted>
    where
        Connect:
            FnOnce(IpPort, NetworkSettings, Clock, Heartbeat) -> Result<Driver, InvalidSettings>,
    {
        let configuration = self.configuration();
        self.start_from(configuration, name, connect, ask, asked)
            .await
    }

    /// The runtime for the services of a node that this task starts.
    pub fn services(&self) -> ServiceRuntime {
        ServiceRuntime::of(self.services.clone().unwrap_or_else(Handle::current))
    }

    /// Starts a node from a configuration that was checked before.
    pub async fn start_from<Connect>(
        &self,
        configuration: Configuration,
        name: &str,
        connect: Connect,
        ask: watch::Sender<bool>,
        asked: watch::Receiver<bool>,
    ) -> Result<Running, NotStarted>
    where
        Connect:
            FnOnce(IpPort, NetworkSettings, Clock, Heartbeat) -> Result<Driver, InvalidSettings>,
    {
        let port = bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let api = Api(port.local_addr().unwrap());
        let outside = Outside {
            clock: self.clock.clock(),
            timekeeping: self.system.timekeeping(),
            boot: boot(name),
            port,
            connect,
            services: self.services(),
            exit: self.exits.door(),
        };
        let node = Node::start(configuration, outside, asked).await?;
        Ok(Running { node, api, ask })
    }

    /// What the node's slot of a point holds.
    pub async fn slot(&self, point: Simulated) -> Option<PropertyValue> {
        let slots = self.device.priority_array(point).await.unwrap();
        Some(slots[OPERATOR - 1].clone()).filter(|held| *held != PropertyValue::Null)
    }

    /// Waits until the node's slot of a point holds this.
    pub async fn until_slot(&self, point: Simulated, expected: Option<PropertyValue>) {
        let mut held = None;
        for _ in 0..1200 {
            held = self.slot(point).await;
            if held == expected {
                return;
            }
            sleep(STEP).await;
        }
        panic!("the slot of {point:?} holds {held:?} after a minute, and not {expected:?}");
    }

    /// Each claim in the ledger, in the order in which they were made: its state, why it was to end and who said
    /// so, and how it ended. What is not there is a dash.
    pub fn ledger(&self) -> Vec<String> {
        let ledger = rusqlite::Connection::open(self.store()).unwrap();
        let rows = "SELECT concat_ws(' ', state, ifnull(ending_cause, '-'), ifnull(ending_by, '-'), \
                    ifnull(over_cause, '-')) FROM points_claim ORDER BY sequence";
        let mut rows = ledger.prepare(rows).unwrap();
        let rows = rows.query_map([], |row| row.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    }

    /// Moves the files of the store away, so that nothing can be stored.
    pub fn take_store_away(&self) {
        move_store(&self.store(), &self.store().with_file_name("away"));
    }

    /// Moves them back.
    pub fn bring_store_back(&self) {
        move_store(&self.store().with_file_name("away"), &self.store());
    }
}

/// The tables that a store has, by name. Those of SQLite itself are left out.
pub fn tables(store: &Path) -> Vec<String> {
    let store = rusqlite::Connection::open(store).unwrap();
    let names = "SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT GLOB 'sqlite_*' ORDER BY name";
    let mut names = store.prepare(names).unwrap();
    let names = names.query_map([], |row| row.get(0)).unwrap();
    names.map(Result::unwrap).collect()
}

/// Moves a store with the files that belong to it. A store that is closed has no others.
pub fn move_store(from: &Path, to: &Path) {
    for end in ["", "-wal", "-shm"] {
        let name = |path: &Path| PathBuf::from(format!("{}{end}", path.display()));
        if name(from).exists() {
            fs::rename(name(from), name(to)).unwrap();
        }
    }
}

/// A node that runs.
pub struct Running {
    pub node: Node,
    pub api: Api,
    pub ask: watch::Sender<bool>,
}

impl Running {
    /// Waits until the node has a value of the fan.
    pub async fn until_it_has_read(&self) {
        for _ in 0..1200 {
            let (status, answer) = self.api.get(&format!("/api/v0/points/{}", fan())).await;
            assert_eq!(status, 200, "{answer}");
            if answer["state"]["quality"] == "ok" {
                return;
            }
            sleep(STEP).await;
        }
        panic!("the node has read nothing for a minute");
    }

    /// Waits until the store has how every claim stands. A command is answered when its outcome is known, and when the disk
    /// is slow or busy just then, its row is `pending` for some time after that. A test that reads the ledger, or takes the
    /// store or the node away, would find that.
    pub async fn until_the_store_has_the_claims(&self) {
        let commands = &self.node.parts.authority.as_ref().unwrap().commands;
        let has_them = || commands.unrecorded_claims().is_empty();
        until("the store has how every claim stands", has_them).await;
    }

    /// Commands the fan, which succeeds, waits until the store has that and gives the id of the claim.
    pub async fn turn_on_the_fan(&self) -> String {
        let value = json!({"kind": "boolean", "boolean": true});
        let (status, claim) = self.api.command(fan(), value).await;
        assert_eq!(status, 200, "{claim}");
        self.until_the_store_has_the_claims().await;
        claim["id"].as_str().unwrap().to_owned()
    }

    /// Commands the setpoint, which succeeds, and waits until the store has that.
    pub async fn set(&self, degrees: f64) {
        let unit = json!({"code": "DEG_C", "scale": "absolute"});
        let value = json!({"kind": "number", "number": degrees, "unit": unit});
        let (status, claim) = self.api.command(setpoint(), value).await;
        assert_eq!(status, 200, "{claim}");
        self.until_the_store_has_the_claims().await;
    }
}

/// The address of an API.
#[derive(Clone, Copy, Debug)]
pub struct Api(pub SocketAddr);

impl Api {
    pub async fn get(self, path: &str) -> (u16, Json) {
        self.ask(&format!("GET {path} HTTP/1.1"), "").await.unwrap()
    }

    /// Commands a point at the level of an operator, for as long as such a command stands by itself.
    pub async fn command(self, point: PointId, value: Json) -> (u16, Json) {
        self.command_that_ends(point, value, Json::Null).await
    }

    /// The same, and says when the command ends. Neither of the two waits for the store. A test that reads the ledger next
    /// has to wait, with [`Running::until_the_store_has_the_claims`].
    pub async fn command_that_ends(self, point: PointId, value: Json, ends: Json) -> (u16, Json) {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let key = MADE.fetch_add(1, Ordering::Relaxed).to_string();
        let body = json!({
            "value": value, "level": "operator", "by": "Ada", "reason": "Filter change", "ends": ends,
        });
        self.command_with_key(&key, point, &body).await.unwrap()
    }

    /// Sends a command with a key and a body of the test.
    pub async fn command_with_key(
        self,
        key: &str,
        point: PointId,
        body: &Json,
    ) -> io::Result<(u16, Json)> {
        let body = body.to_string();
        let head = format!(
            "POST /api/v0/points/{point}/commands HTTP/1.1\r\nIdempotency-Key: {key}\r\n\
             Content-Type: application/json\r\nContent-Length: {}",
            body.len()
        );
        self.ask(&head, &body).await
    }

    /// Sends one request on a connection of its own.
    pub async fn ask(self, head: &str, body: &str) -> io::Result<(u16, Json)> {
        let mut stream = TcpStream::connect(self.0).await?;
        let host = self.0;
        let request = format!("{head}\r\nHost: {host}\r\nConnection: close\r\n\r\n{body}");
        stream.write_all(request.as_bytes()).await?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await?;
        // The API can end before it answers.
        let ended = io::ErrorKind::UnexpectedEof;
        let (head, body) = answer.split_once("\r\n\r\n").ok_or(ended)?;
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        Ok((status, serde_json::from_str(body).unwrap()))
    }

    /// Whether anybody listens.
    pub async fn is_open(self) -> bool {
        TcpStream::connect(self.0).await.is_ok()
    }
}

/// What the node logs on this thread, from when this is made until it is dropped.
pub struct Log {
    lines: Lines,
    _guard: DefaultGuard,
}

#[derive(Clone, Default)]
pub struct Lines(Arc<Mutex<Vec<u8>>>);

impl Lines {
    pub fn lock(&self) -> MutexGuard<'_, Vec<u8>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl io::Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.lock().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Log {
    pub fn new() -> Self {
        let lines = Lines::default();
        let writer = lines.clone();
        let log = tracing_subscriber::fmt()
            .with_ansi(false)
            .without_time()
            .with_target(false)
            .with_writer(move || writer.clone());
        Self {
            lines,
            _guard: tracing::subscriber::set_default(log.finish()),
        }
    }

    /// The lines so far that have `words` in them.
    pub fn with(&self, words: &str) -> Vec<String> {
        let all = String::from_utf8(self.lines.lock().clone()).unwrap();
        let lines = all.lines().filter(|line| line.contains(words));
        lines.map(|line| line.trim().to_owned()).collect()
    }
}

/// Calls `act` with each line that the node logs on this thread, at the moment when it does, until what this gives is
/// dropped.
pub fn on_each_line(act: impl Fn(&str) + Send + Sync + 'static) -> DefaultGuard {
    struct Line<F>(Arc<F>);

    impl<F: Fn(&str)> io::Write for Line<F> {
        fn write(&mut self, line: &[u8]) -> io::Result<usize> {
            (self.0)(&String::from_utf8_lossy(line));
            Ok(line.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let act = Arc::new(act);
    let log = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || Line(Arc::clone(&act)));
    tracing::subscriber::set_default(log.finish())
}
