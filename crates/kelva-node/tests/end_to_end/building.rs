//! A building with one device on a link in memory, and the node in this process on a simulated clock.
//!
//! Tokio's clock is paused, so the node's tasks run as fast as their work is done, and the simulated clock goes on
//! with Tokio's in steps of [`STEP`]. The scan thread and the recorder are threads, though, and wait in real time.
//! Left alone, the clock would leave the scan thread behind: its frames would be late or missed now and then, and the
//! rule would start fresh at random.
//!
//! So the clock is held at each instant at which a frame is due, which this works out from the offset of the rule's
//! instance as the node does, and nothing else in this process moves until the frame has been run: the frame reads the
//! values as they stood at its instant, on time, every time. A frame costs up to a second of real time, because the
//! scan thread looks at the clock once a second when it is not due.
//!
//! What only the story of the core does to the building is in [`acts`].

mod acts;

use std::fs;
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kelva_base::clock::{BootId, SimulatedClock};
use kelva_base::id::{DeviceId, EquipmentId, Id, Kind, NetworkId, PointId};
use kelva_bench_device::{DeviceOptions, InMemoryLink, SimulatedDevice};
use kelva_drivers::bacnet::start_on;
use kelva_faults::recorder::{Now, Unknown};
use kelva_kernel_clock::KernelClock;
use kelva_node::configuration::{Configuration, check};
use kelva_node::node::{
    Exit, Health, Node, Outside, Part, ServiceManager, ServiceRuntime, Stopped, Timekeeping, bind,
};
use kelva_runtime::frame::Answer;
use kelva_runtime::offset::Offset;
use kelva_runtime::rule::FaultRule;
use rusqlite::Connection;
use serde_json::Value as Json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::sleep;

use crate::made_up_zones::none;

/// The step of both clocks.
const STEP: Duration = Duration::from_millis(50);

/// How long a frame may take in real time. The scan thread looks at the clock once a second.
const FRAME_IN_REAL_TIME: Duration = Duration::from_secs(30);

/// How long the device takes to answer until a node has run its first frame. When that frame is due at the start,
/// Tokio's clock moves for less time before it, so the answer always lands after it.
const FIRST_ANSWER_AFTER: Duration = Duration::from_secs(1);

const DEVICE: u32 = 1001;

fn id<K: Kind>(number: u8) -> Id<K> {
    Id::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// The fan, which the rule watches.
fn equipment() -> EquipmentId {
    id(1)
}

/// The fan command, which may be commanded.
fn fan() -> PointId {
    id(1)
}

/// The fan status.
fn status() -> PointId {
    id(2)
}

/// A setpoint of the device, which the rule does not read.
fn setpoint() -> PointId {
    id(3)
}

/// An empty folder that is gone when the test ends.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("kelva-node-building-{}-{number}", std::process::id());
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

/// What the clock goes by.
struct Pace {
    /// The node that runs, if one does. Without one the clock stands.
    node: Option<Node>,
    /// The civil time at which the next frame of the node is due.
    next_frame: SystemTime,
    /// Whether the node has run a frame.
    has_run_a_frame: bool,
    /// The period of the rule.
    period: Duration,
    /// When the last frame was read, by the time of day that it was then.
    last: Option<SystemTime>,
    /// How many frames the node has run.
    frames: u64,
    /// Whether nobody records the frames, because the test has made the recorder fail.
    is_unrecorded: bool,
    /// How many frames may still run before the clock stands, if the test [holds them](Building::hold_the_frames).
    may_run: Option<u64>,
}

/// What the building is and has, where that is not the same in every test. A node that starts next has it in its file.
#[derive(Clone, Copy, Debug, Default)]
pub struct Site {
    /// Whether the file has a setpoint of the device as a third point.
    pub has_a_setpoint: bool,
    /// Whether the device is on a network of the site, and not on the loopback interface. No machine has these addresses
    /// (RFC 5737), and the link is in memory.
    pub is_off_loopback: bool,
}

/// The building, with the node that runs there if one does.
pub struct Building {
    pub clock: SimulatedClock,
    pub device: SimulatedDevice,
    pub site: Site,
    /// What the kernel says of its clock. Without a word of the test it says nothing.
    kernel: Arc<Mutex<Option<KernelClock>>>,
    link: InMemoryLink,
    folder: Folder,
    pace: Arc<Mutex<Pace>>,
    /// What keeps the time. It ends only by a panic, which says why.
    time: JoinHandle<()>,
    /// The address of the API of the node that runs, and what asks it to stop.
    running: Option<(SocketAddr, watch::Sender<bool>)>,
}

impl Drop for Building {
    fn drop(&mut self) {
        self.time.abort();
    }
}

impl Building {
    /// A building whose fan is off, and no node yet. It is 14:30:00, and the first frame of a node that starts now is
    /// due at once: the machine has run for as long as the offset of the rule's instance is.
    pub async fn new() -> Self {
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_797_690_600);
        let offset = offset().as_duration();
        let clock = SimulatedClock::starting_at(start - offset);
        clock.advance(offset);
        let link = InMemoryLink::new();
        let options = DeviceOptions {
            instance: DEVICE,
            clock: None,
        };
        let device = SimulatedDevice::start_on(&link, options).await.unwrap();
        let pace = Arc::new(Mutex::new(Pace {
            node: None,
            next_frame: start,
            has_run_a_frame: false,
            period: Duration::from_secs(rule().period().seconds()),
            last: None,
            frames: 0,
            is_unrecorded: false,
            may_run: None,
        }));
        let time = tokio::spawn(keep_time(clock.clone(), Arc::clone(&pace)));
        Self {
            clock,
            device,
            site: Site::default(),
            kernel: Arc::default(),
            link,
            folder: Folder::new(),
            pace,
            time,
            running: None,
        }
    }

    /// Starts a node in this run of the boot clock at an instant of its rule, and gives it its first frame.
    ///
    /// The clock stands until that frame has been run. The frame is due at the start, on the scan thread, while the
    /// driver reads the device for the first time on Tokio's: which of them comes first would be a matter of real
    /// time. So the device answers a second later until the frame has been run, and the frame has read nothing:
    /// Tokio's clock does not move while the node waits for its disk, nor while the frame holds this thread. A frame
    /// that has read something already is the other order, which is that of a node that starts
    /// [between two instants](Self::start_between_frames).
    pub async fn start(&mut self, boot: &str) {
        let wait = self.start_between_frames(boot).await;
        assert_eq!(wait, Duration::ZERO, "no frame is due at this start");
        self.until_the_first_frame().await;
    }

    /// Starts a node whose first frame may be due later, and does not wait for it. Gives how long that is from now.
    pub async fn start_between_frames(&mut self, boot: &str) -> Duration {
        assert!(self.running.is_none(), "a node runs already");
        let port = bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let api = port.local_addr().unwrap();
        let link = self.link.clone();
        let connect = move |_, settings, clock, heartbeat| {
            start_on(settings, clock, heartbeat, move || Ok(link.node_port()))
        };
        let kernel = Arc::clone(&self.kernel);
        let outside = Outside {
            clock: self.clock.clock(),
            // The machine that runs the test knows nothing of this clock.
            timekeeping: Timekeeping {
                kernel: Box::new(move || lock(&kernel).ok_or(io::ErrorKind::Unsupported.into())),
                chips: self.folder.0.join("rtc"),
                build_date: None,
            },
            boot: BootId::new(boot).unwrap(),
            port,
            connect,
            services: ServiceRuntime::of(Handle::current()),
            exit: Exit::new(|fault| panic!("the node cannot go on: {fault:?}")),
            manager: ServiceManager::default(),
        };
        let (ask, asked) = watch::channel(false);
        let configuration = self.configuration(api);
        self.device.answer_after(FIRST_ANSWER_AFTER);
        let node = Node::start(configuration, outside, asked).await;
        let node = node.unwrap_or_else(|refused| panic!("{refused}"));
        // The clock has stood since the node read it.
        let now = self.clock.clock().now();
        let first = offset().first_instant(now.monotonic());
        let wait = first.checked_duration_since(now.monotonic()).unwrap();
        {
            let mut pace = lock(&self.pace);
            pace.node = Some(node);
            pace.next_frame = now.civil() + wait;
            pace.has_run_a_frame = false;
            pace.frames = 0;
        }
        self.running = Some((api, ask));
        wait
    }

    /// Lets time pass until the node has run its first frame. Before that the rule says that it has run none yet, and
    /// not that anything is wrong.
    pub async fn until_the_first_frame(&self) {
        for _ in 0..2_400 {
            self.clock_is_kept();
            let (has_run_a_frame, due) = {
                let pace = lock(&self.pace);
                (pace.has_run_a_frame, pace.next_frame)
            };
            if has_run_a_frame {
                self.device.answer_after(Duration::ZERO);
                return;
            }
            if self.clock.clock().now().civil() < due {
                let now = self.health().rule.now;
                assert_eq!(now, Now::Unknown(Unknown::NoFrameYet));
            }
            sleep(STEP).await;
        }
        panic!("the node has run no frame within two minutes");
    }

    /// Stops the node that runs. The clock stands from now on until the next one has started, so no frame
    /// of this one comes late while it stops.
    pub async fn stop(&mut self) -> Stopped {
        self.clock_is_kept();
        let (_, ask) = self.running.take().expect("a node runs");
        ask.send_replace(true);
        let node = lock(&self.pace).node.take().unwrap();
        let stopped = node.stop().await;
        self.clock_is_kept();
        stopped
    }

    /// Fails the test when the task that keeps the clock has ended: it ends only with a panic, which says why.
    pub fn clock_is_kept(&self) {
        assert!(
            !self.time.is_finished(),
            "the clock is not kept: see the panic above"
        );
    }

    /// How the parts of the node that runs are doing.
    pub fn health(&self) -> Health {
        lock(&self.pace)
            .node
            .as_ref()
            .expect("a node runs")
            .health()
    }

    /// Lets time pass until the rule says what `is_so` takes, for two minutes at most. Gives the time of the frame that
    /// said so first.
    pub async fn until_it_says(&self, what: &str, is_so: impl Fn(&Answer) -> bool) -> SystemTime {
        let mut now = None;
        for _ in 0..2_400 {
            self.clock_is_kept();
            let rule = self.health().rule.now;
            if let Now::Says {
                answer, read_at, ..
            } = &rule
                && is_so(answer)
            {
                return *read_at;
            }
            now = Some(rule);
            sleep(STEP).await;
        }
        panic!("the rule did not say {what} within two minutes, and says {now:?}");
    }

    /// Lets time pass until the event of the frame at `read_at` is stored and is the last, and says `says`. Gives every
    /// event. The recorder is a thread, so an event is stored a while after the rule has said it, and an older event
    /// that says the same is not the one.
    pub async fn until_the_last_event_is(&self, read_at: SystemTime, says: &str) -> Json {
        let at = time_of_day(read_at);
        let mut page = Json::Null;
        for _ in 0..2_400 {
            self.clock_is_kept();
            let code;
            (code, page) = self.get("/api/v0/events?limit=100").await;
            assert_eq!(code, 200, "{page}");
            let events = page["events"].as_array().unwrap();
            let is_it = |last: &Json| {
                last["answer"]["says"] == says
                    && last["read_at"]
                        .as_str()
                        .is_some_and(|text| text.ends_with(&at))
            };
            if events.last().is_some_and(is_it) {
                return page;
            }
            sleep(STEP).await;
        }
        panic!("the last event is not the {says} of {at} after two minutes: {page:#}");
    }

    /// Whether every event in the store is of an instance that has the offset by which this holds the clock.
    pub fn has_stored_the_offset(&self) -> bool {
        let store = Connection::open(self.store()).unwrap();
        let mut offsets = store
            .prepare(
                "SELECT DISTINCT body ->> 'run_offset_ms' FROM base_journal
                WHERE kind = 'faults.rule.answered'",
            )
            .unwrap();
        let offsets = offsets.query_map([], |row| row.get(0)).unwrap();
        let offsets: Vec<i64> = offsets.collect::<Result<_, _>>().unwrap();
        offsets == [i64::try_from(offset().as_duration().as_millis()).unwrap()]
    }

    /// What a node that starts now is configured with, when its API listens at `api`.
    pub fn configuration(&self, api: SocketAddr) -> Configuration {
        configuration(&self.store(), api, self.site)
    }

    /// The file of the store.
    pub fn store(&self) -> PathBuf {
        self.folder.0.join("node.db")
    }

    /// Where the API of the node that runs listens.
    pub fn api(&self) -> SocketAddr {
        self.running.as_ref().expect("a node runs").0
    }

    /// Asks the API of the node that runs.
    pub async fn get(&self, path: &str) -> (u16, Json) {
        let head = format!("GET {path} HTTP/1.1");
        ask(self.api(), &head, "").await.unwrap()
    }
}

/// The time of day of `at` in UTC to the microsecond, as the API writes the end of a time: `T14:30:05.000000Z`.
fn time_of_day(at: SystemTime) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap();
    let seconds = since.as_secs() % 86_400;
    let (hours, minutes, seconds) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
    let micros = since.subsec_micros();
    format!("T{hours:02}:{minutes:02}:{seconds:02}.{micros:06}Z")
}

/// The rule of the library that watches the fan.
fn rule() -> FaultRule {
    let bundle = open_control_library::bundle("AHU-0039").unwrap();
    FaultRule::load(bundle).unwrap()
}

/// Where in its period the node runs the rule on the fan.
fn offset() -> Offset {
    let rule = rule();
    Offset::of(rule.id(), equipment(), rule.period())
}

/// The file of the node: the fan and its status feed the rule, and the fan may be commanded.
fn configuration(store: &Path, api: SocketAddr, site: Site) -> Configuration {
    let network: NetworkId = id(1);
    let device: DeviceId = id(1);
    let equipment = equipment();
    let (fan, status) = (fan(), status());
    let key = rule().identity().key;
    let [interface, broadcast, address] = match site.is_off_loopback {
        false => ["127.0.0.1", "127.0.0.1", "127.0.0.2"],
        true => ["192.0.2.1", "192.0.2.255", "192.0.2.2"],
    };
    let point = format!(
        r#"
[[points]]
id = "{}"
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
"#,
        setpoint()
    );
    let setpoint = if site.has_a_setpoint { &*point } else { "" };
    let file = format!(
        r#"
[network]
id = "{network}"
interface = "{interface}"
port = 47808
broadcast = "{broadcast}"

[device]
id = "{device}"
instance = {DEVICE}
address = "{address}:47808"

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
{setpoint}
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
points = ["{fan}"]

[store]
path = {store:?}

[api]
address = "{api}"
"#
    );
    check(file.as_bytes(), &none()).unwrap_or_else(|refused| panic!("{refused}"))
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Moves the clock on with Tokio's, and holds it at each instant at which a frame of the node is due until the frame
/// has been run. Nothing else in the process moves meanwhile: this blocks the one thread of the runtime.
async fn keep_time(clock: SimulatedClock, pace: Arc<Mutex<Pace>>) {
    loop {
        sleep(STEP).await;
        let mut pace = lock(&pace);
        let Pace {
            node: Some(node),
            next_frame,
            has_run_a_frame,
            period,
            last,
            frames,
            is_unrecorded,
            may_run,
        } = &mut *pace
        else {
            continue;
        };
        // It is nothing when the first frame is due at the start.
        let left = next_frame.duration_since(clock.clock().now().civil());
        let left = left.expect("the clock went past a frame");
        if *may_run == Some(0) && left <= acts::BEFORE_A_FRAME {
            continue;
        }
        clock.advance(left.min(STEP));
        if left <= STEP {
            if *is_unrecorded {
                acts::until_it_has_come_round(Part::Scan);
            } else {
                let read_at = until_frame(node, *next_frame, *last);
                assert_eq!(read_at, *next_frame, "the frame was not run at its instant");
            }
            *last = Some(*next_frame);
            *frames += 1;
            *may_run = may_run.map(|frames| frames - 1);
            *has_run_a_frame = true;
            *next_frame += *period;
        }
    }
}

/// Waits in real time until the node has run a frame at `at` or later. Gives the civil time of the last frame then. The one
/// at `before` is not the one: it has a later time when the clock was set back since.
fn until_frame(node: &Node, at: SystemTime, before: Option<SystemTime>) -> SystemTime {
    let end = Instant::now() + FRAME_IN_REAL_TIME;
    loop {
        let last = match node.health().rule.now {
            Now::Says { read_at, .. } => Some(read_at),
            Now::Unknown(Unknown::Silent { since }) => Some(since),
            Now::Unknown(Unknown::NoFrameYet) => None,
            Now::Unknown(Unknown::Ended) => panic!("the scan thread or the recorder is gone"),
        };
        if let Some(last) = last
            && (last == at || last > at && Some(last) != before)
        {
            return last;
        }
        assert!(
            Instant::now() < end,
            "no frame at {at:?} within {FRAME_IN_REAL_TIME:?}"
        );
        thread::sleep(Duration::from_millis(1));
    }
}

/// Sends one request on a connection of its own.
async fn ask(api: SocketAddr, head: &str, body: &str) -> io::Result<(u16, Json)> {
    let mut stream = TcpStream::connect(api).await?;
    let request = format!("{head}\r\nHost: {api}\r\nConnection: close\r\n\r\n{body}");
    stream.write_all(request.as_bytes()).await?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await?;
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    Ok((status, serde_json::from_str(body).unwrap()))
}
