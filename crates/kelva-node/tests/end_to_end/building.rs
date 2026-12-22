//! A building with one device on a link in memory, and the node in this process on a simulated clock.
//!
//! Tokio's clock is paused, so the node's tasks run as fast as their work is done, and the simulated clock goes on
//! with Tokio's in steps of [`STEP`]. The scan thread and the recorder are threads, though, and wait in real time.
//! Left alone, the clock would leave the scan thread behind: its frames would be late or missed now and then, and the
//! rule would start fresh at random.
//!
//! So the clock is held at each instant at which a frame is due, and nothing else in this process moves until the
//! frame has been run: the frame reads the values as they stood at its instant, on time, every time. A frame costs up
//! to a second of real time, because the scan thread looks at the clock once a second when it is not due.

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
use kelva_node::configuration::{Configuration, check};
use kelva_node::node::{Health, Node, Outside, Stopped, bind};
use kelva_runtime::frame::Answer;
use kelva_runtime::rule::FaultRule;
use serde_json::Value as Json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::sleep;

/// The step of both clocks.
const STEP: Duration = Duration::from_millis(50);

/// How long a frame may take in real time. The scan thread looks at the clock once a second.
const FRAME_IN_REAL_TIME: Duration = Duration::from_secs(30);

/// How long the device takes to answer until a node has run its first frame: longer than Tokio's clock moves before
/// that frame, so the answer always lands after it.
const FIRST_ANSWER_AFTER: Duration = Duration::from_secs(1);

const DEVICE: u32 = 1001;

fn id<K: Kind>(number: u8) -> Id<K> {
    Id::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// The fan command, which may be commanded.
fn fan() -> PointId {
    id(1)
}

/// The fan status.
fn status() -> PointId {
    id(2)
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
    /// The civil time at which the next frame of the node is due. `None` until its first frame, which was due at its
    /// start, has been run.
    next_frame: Option<SystemTime>,
    /// The period of the rule.
    period: Duration,
}

/// The building, with the node that runs there if one does.
pub struct Building {
    pub clock: SimulatedClock,
    pub device: SimulatedDevice,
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
    /// A building whose fan is off, and no node yet.
    pub async fn new() -> Self {
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_797_690_600);
        let clock = SimulatedClock::starting_at(start);
        let link = InMemoryLink::new();
        let options = DeviceOptions {
            instance: DEVICE,
            clock: None,
        };
        let device = SimulatedDevice::start_on(&link, options).await.unwrap();
        let pace = Arc::new(Mutex::new(Pace {
            node: None,
            next_frame: None,
            period: Duration::from_secs(rule().period().seconds()),
        }));
        let time = tokio::spawn(keep_time(clock.clone(), Arc::clone(&pace)));
        Self {
            clock,
            device,
            link,
            folder: Folder::new(),
            pace,
            time,
            running: None,
        }
    }

    /// Starts a node in this run of the boot clock, and gives it its first frame.
    ///
    /// The clock stands until that frame has been run. The frame is due at the start, on the scan thread, while the
    /// driver reads the device for the first time on Tokio's: which of them comes first would be a matter of real
    /// time. So the device answers a second later until the frame has been run, and the frame has read nothing:
    /// Tokio's clock does not move while the node waits for its disk, nor while the frame holds this thread. A frame
    /// that has read something already is the other order, which kelva-runtime's
    /// `a_new_instance_has_no_answer_until_the_rule_can_have_found_a_fault` covers.
    pub async fn start(&mut self, boot: &str) {
        assert!(self.running.is_none(), "a node runs already");
        let port = bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let api = port.local_addr().unwrap();
        let link = self.link.clone();
        let connect = move |settings, clock, heartbeat| {
            start_on(settings, clock, heartbeat, move || Ok(link.node_port()))
        };
        let outside = Outside {
            clock: self.clock.clock(),
            boot: BootId::new(boot).unwrap(),
            port,
            connect,
        };
        let (ask, asked) = watch::channel(false);
        let configuration = configuration(&self.folder.0.join("node.db"), api);
        self.device.answer_after(FIRST_ANSWER_AFTER);
        let node = Node::start(configuration, outside, asked).await;
        let node = node.unwrap_or_else(|refused| panic!("{refused}"));
        {
            let mut pace = lock(&self.pace);
            pace.node = Some(node);
            pace.next_frame = None;
        }
        self.running = Some((api, ask));
        for _ in 0..2_400 {
            self.clock_is_kept();
            if lock(&self.pace).next_frame.is_some() {
                self.device.answer_after(Duration::ZERO);
                return;
            }
            sleep(STEP).await;
        }
        panic!("the node has run no frame within two minutes");
    }

    /// Stops the node that runs. The clock stands from now on until the next one has run its first frame, so no frame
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
    fn clock_is_kept(&self) {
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

    /// Asks the API of the node that runs.
    pub async fn get(&self, path: &str) -> (u16, Json) {
        let (api, _) = self.running.as_ref().expect("a node runs");
        ask(*api, &format!("GET {path} HTTP/1.1")).await.unwrap()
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

/// The file of the node: the fan and its status feed the rule, and the fan may be commanded.
fn configuration(store: &Path, api: SocketAddr) -> Configuration {
    let network: NetworkId = id(1);
    let device: DeviceId = id(1);
    let equipment: EquipmentId = id(1);
    let (fan, status) = (fan(), status());
    let key = rule().identity().key;
    let file = format!(
        r#"
[network]
id = "{network}"
interface = "127.0.0.1"
port = 47808
broadcast = "127.0.0.1"

[device]
id = "{device}"
instance = {DEVICE}
address = "127.0.0.2:47808"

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
    check(file.as_bytes()).unwrap_or_else(|refused| panic!("{refused}"))
}

fn lock(pace: &Mutex<Pace>) -> MutexGuard<'_, Pace> {
    pace.lock().unwrap_or_else(PoisonError::into_inner)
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
            period,
        } = &mut *pace
        else {
            continue;
        };
        let Some(next) = next_frame else {
            // The first frame was due at the start, and the clock has stood since.
            let first = until_frame(node, None);
            *next_frame = Some(first + *period);
            continue;
        };
        clock.advance(STEP);
        let now = clock.clock().now().civil();
        if now >= *next {
            assert_eq!(now, *next, "the clock went past a frame");
            let read_at = until_frame(node, Some(*next));
            assert_eq!(read_at, *next, "the frame was not run at its instant");
            *next += *period;
        }
    }
}

/// Waits in real time until the node has run a frame at `at` or later, or any frame without it. Gives the civil time
/// of the last frame then.
fn until_frame(node: &Node, at: Option<SystemTime>) -> SystemTime {
    let end = Instant::now() + FRAME_IN_REAL_TIME;
    loop {
        let last = match node.health().rule.now {
            Now::Says { read_at, .. } => Some(read_at),
            Now::Unknown(Unknown::Silent { since }) => Some(since),
            Now::Unknown(Unknown::NoFrameYet) => None,
            Now::Unknown(Unknown::Ended) => panic!("the scan thread or the recorder is gone"),
        };
        if let Some(last) = last
            && at.is_none_or(|at| last >= at)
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
async fn ask(api: SocketAddr, head: &str) -> io::Result<(u16, Json)> {
    let mut stream = TcpStream::connect(api).await?;
    let request = format!("{head}\r\nHost: {api}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await?;
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    Ok((status, serde_json::from_str(body).unwrap()))
}
