//! A site with one device, and the node that runs there.

use std::fs;
use std::io::{self, BufRead, BufReader, PipeReader, PipeWriter, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use bacnet_types::primitives::PropertyValue;
use kelva_base::id::{DeviceId, EquipmentId, Id, Kind, NetworkId, PointId};
use kelva_base::supervision::faults::FROM_OUTSIDE;
use kelva_bench_device::{DeviceOptions, Point, SimulatedDevice};
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value as Json, json};

use crate::node_user::{self, Identity};

/// How long anything may take that these tests wait for. The node reads its device each five seconds.
pub const LONG: Duration = Duration::from_secs(30);

/// How long to wait between two looks.
pub const PAUSE: Duration = Duration::from_millis(20);

/// How often the same command is sent at most while the node cannot say whether its disk has the claim.
const MOST_TRIES: usize = 5;

const DEVICE: u32 = 1001;
const FAN: Point = Point::SupplyFanCommand;
const ON: PropertyValue = PropertyValue::Enumerated(1);

/// The id number `number` of its kind. The fan is point 1, and its status point 2.
pub fn id<K: Kind>(number: u8) -> Id<K> {
    Id::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

fn free_udp_port() -> u16 {
    let free = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    free.local_addr().unwrap().port()
}

/// The address of the API in the file of the node. The operating system chooses the port, so that no other program can
/// have it, and [`Node::api`] knows which.
pub const API: &str = "127.0.0.1:0";

/// What is there without the node: its folder, the device, and the port of the network that is free for it.
pub struct Site {
    pub folder: PathBuf,
    /// Which folder this made at `folder`.
    pub made: Identity,
    pub device: SimulatedDevice,
    /// What its nodes have in the variable that makes [a part fail](FROM_OUTSIDE).
    pub fault: Option<String>,
    own_port: u16,
}

impl Drop for Site {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Site {
    pub async fn new() -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("kelva-node-process-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        // One that a killed test of an earlier process with this number left behind.
        let _ = fs::remove_dir_all(&folder);
        let made = node_user::make_folder(&folder);
        let options = DeviceOptions {
            instance: DEVICE,
            clock: None,
        };
        let device = SimulatedDevice::start_on_free_loopback_udp_port(options).await;
        Self {
            folder,
            made,
            device: device.unwrap(),
            fault: None,
            own_port: free_udp_port(),
        }
    }

    /// A site whose node was killed while it held the fan.
    pub async fn after_a_kill() -> Self {
        let site = Self::new().await;
        let mut node = site.start();
        node.turn_on_the_fan();
        node.signal(Signal::KILL);
        assert_eq!(node.end_within(LONG), None);
        assert!(site.fan_is_held().await);
        site
    }

    pub fn store(&self) -> PathBuf {
        self.folder.join("node.db")
    }

    /// The file of the node. The fan may be commanded.
    pub fn file(&self) -> String {
        let network: NetworkId = id(1);
        let device: DeviceId = id(1);
        let equipment: EquipmentId = id(1);
        let (fan, status): (PointId, PointId) = (id(1), id(2));
        let bundle = open_control_library::bundle("AHU-0039").unwrap();
        let rule = kelva_runtime::rule::FaultRule::load(bundle).unwrap();
        let key = rule.identity().key;
        let (own_port, store) = (self.own_port, self.store());
        let address = self.device.udp_address().unwrap();
        format!(
            r#"
[network]
id = "{network}"
interface = "127.0.0.1"
port = {own_port}
broadcast = "127.0.0.1"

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
address = "{API}"
"#
        )
    }

    /// Starts the node of this site. It may not be up yet.
    pub fn launch(&self) -> Node {
        self.launch_from(&self.file())
    }

    /// Starts a node from a file with this text.
    pub fn launch_from(&self, text: &str) -> Node {
        fs::write(self.path_of_the_file(), text).unwrap();
        self.spawn(&mut self.command())
    }

    /// Starts `command` as a node of this site, as the node's user: the folder and what the test put there are given
    /// to that user first ([`node_user`]).
    pub fn spawn(&self, command: &mut Command) -> Node {
        Node::spawn(self.for_the_node_user(command))
    }

    /// Lets `command` start a node of this site as the node's user.
    fn for_the_node_user<'a>(&self, command: &'a mut Command) -> &'a mut Command {
        if let Err(refused) = node_user::hand_over(&self.folder, self.made) {
            panic!("{:?} is not handed over: {refused}", self.folder);
        }
        node_user::as_the_node_user(command)
    }

    /// Starts the node of this site with a log that takes no line any more once the node runs.
    pub fn launch_with_a_log_that_gets_stuck(&self) -> (Node, StuckLog) {
        fs::write(self.path_of_the_file(), self.file()).unwrap();
        let (reader, writer) = io::pipe().unwrap();
        let mut command = self.command();
        let command = self.for_the_node_user(&mut command);
        command.stdin(Stdio::null()).stdout(Stdio::null());
        let process = command.stderr(writer.try_clone().unwrap()).spawn();
        let (sender, lines) = channel();
        let mut node = Node {
            process: process.unwrap(),
            lines,
            log: Vec::new(),
        };
        let reading = thread::spawn(move || {
            let mut reader = BufReader::new(reader);
            let mut line = String::new();
            while !line.contains("the node runs") {
                line.clear();
                reader.read_line(&mut line).unwrap();
                sender.send(line.trim_end().to_owned()).unwrap();
            }
            reader.into_inner()
        });
        node.until_line("the node runs");
        (node, fill(reading.join().unwrap(), writer))
    }

    /// Starts `command` as it is, as the user of this test, and so as root when the test is root. Only the test of the
    /// refusal of root wants that; every other test starts its node by [`Site::spawn`].
    pub fn spawn_as_the_test_user(&self, command: &mut Command) -> Node {
        Node::spawn(command)
    }

    fn path_of_the_file(&self) -> PathBuf {
        self.folder.join("node.toml")
    }

    /// What runs the node of this site.
    pub fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_kelva-node"));
        command.arg("--config").arg(self.path_of_the_file());
        // Whoever runs the tests may have one.
        command.env_remove("NOTIFY_SOCKET");
        command.envs(self.fault.iter().map(|fault| (FROM_OUTSIDE, fault)));
        command
    }

    /// What runs the node after `set_up`, by which a shell decides how the node meets the system.
    pub fn command_in_a_shell(&self, set_up: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        let run = format!("{set_up}; exec \"$0\" --config \"$1\"");
        let node = env!("CARGO_BIN_EXE_kelva-node");
        command
            .args(["-c", &run, node])
            .arg(self.path_of_the_file());
        command
    }

    /// What runs the node where no file may grow past so many `blocks` of the shell, which is what a full disk does.
    /// The shell lets the node see the error instead of ending it.
    ///
    /// In a coverage build each node leaves a profile, and one that was cut off here would break the whole report. So
    /// this node leaves none.
    pub fn command_on_a_full_disk(&self, blocks: u32) -> Command {
        let mut command = self.command_in_a_shell(&format!("trap '' XFSZ; ulimit -f {blocks}"));
        command.env("LLVM_PROFILE_FILE", "/dev/null");
        command
    }

    /// Starts the node and waits until it runs and has read the fan.
    pub fn start(&self) -> Node {
        self.start_by(self.command())
    }

    /// The same with this command.
    pub fn start_by(&self, mut command: Command) -> Node {
        fs::write(self.path_of_the_file(), self.file()).unwrap();
        let mut node = self.spawn(&mut command);
        node.until_line("the node runs");
        let end = Instant::now() + LONG;
        loop {
            let (status, point) = node.get(&format!(
                "/api/v0/points/{}",
                id::<kelva_base::id::kind::Point>(1)
            ));
            assert_eq!(status, 200, "{point}");
            if point["state"]["quality"] == "ok" {
                return node;
            }
            assert!(Instant::now() < end, "{point}");
            thread::sleep(PAUSE);
        }
    }

    /// Whether the node's slot for an operator holds the fan on.
    pub async fn fan_is_held(&self) -> bool {
        self.device.priority_array(FAN).await.unwrap()[7] == ON
    }

    /// Whether the node's slot for an operator on the fan is empty: no value at all, not even off.
    pub async fn fans_slot_is_empty(&self) -> bool {
        self.device.priority_array(FAN).await.unwrap()[7] == PropertyValue::Null
    }
}

/// A log that is full. It takes lines again when this is dropped.
pub struct StuckLog {
    _reader: PipeReader,
    /// How many bytes the thread has written that fills it.
    written: Arc<AtomicU64>,
    /// How many of them it took to fill it.
    full: u64,
}

impl StuckLog {
    /// Whether there was no room in it ever since: that thread would have taken it.
    pub fn has_stayed_full(&self) -> bool {
        self.written.load(Ordering::Relaxed) == self.full
    }
}

/// Fills the pipe from `writer` to `reader`, byte by byte, so that not even a short line finds room in it. The thread
/// that does so waits at the full pipe until `reader` is dropped.
fn fill(reader: PipeReader, mut writer: PipeWriter) -> StuckLog {
    let written = Arc::new(AtomicU64::new(0));
    let count = Arc::clone(&written);
    thread::spawn(move || {
        while writer.write_all(b"\n").is_ok() {
            count.fetch_add(1, Ordering::Relaxed);
        }
    });
    let end = Instant::now() + LONG;
    let mut before = 0;
    loop {
        thread::sleep(10 * PAUSE);
        let now = written.load(Ordering::Relaxed);
        if now > 0 && now == before {
            return StuckLog {
                _reader: reader,
                written,
                full: now,
            };
        }
        assert!(Instant::now() < end, "the pipe takes more and more: {now}");
        before = now;
    }
}

/// A node that was started as a process. It is killed when this is dropped.
pub struct Node {
    process: Child,
    lines: Receiver<String>,
    /// What came from `lines` so far.
    pub log: Vec<String>,
}

impl Drop for Node {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Node {
    /// Starts `command` as it is. Tests go through [`Site::spawn`] or, for the refusal of root only,
    /// [`Site::spawn_as_the_test_user`].
    fn spawn(command: &mut Command) -> Self {
        let command = command.stdin(Stdio::null()).stdout(Stdio::null());
        let mut process = command.stderr(Stdio::piped()).spawn().unwrap();
        let stderr = BufReader::new(process.stderr.take().unwrap());
        let (sender, lines) = channel();
        thread::spawn(move || {
            for line in stderr.lines() {
                // The test may have ended, and then nobody wants to know.
                let _ = sender.send(line.unwrap());
            }
        });
        Self {
            process,
            lines,
            log: Vec::new(),
        }
    }

    /// Waits for a line with these words, and gives it.
    pub fn until_line(&mut self, words: &str) -> String {
        let line = self.until_line_or_end(words);
        line.unwrap_or_else(|| panic!("it ended without {words:?}: {:#?}", self.log))
    }

    /// Waits for a line with these words, and gives it. `None` when the node has ended without one.
    pub fn until_line_or_end(&mut self, words: &str) -> Option<String> {
        let end = Instant::now() + LONG;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(line) => self.log.push(line),
                Err(RecvTimeoutError::Disconnected) => return None,
                Err(RecvTimeoutError::Timeout) => {
                    panic!("there is no {words:?} in {:#?}", self.log)
                }
            }
            let line = self.log.last().filter(|line| line.contains(words));
            if line.is_some() {
                return line.cloned();
            }
        }
    }

    pub fn signal(&self, signal: Signal) {
        kill_process(Pid::from_child(&self.process), signal).unwrap();
    }

    pub fn has_ended(&mut self) -> bool {
        self.process.try_wait().unwrap().is_some()
    }

    /// Waits until the process has ended by itself, for `limit` at most. Gives its exit code, and the rest of its log
    /// is in `log` then. The code is `None` when a signal ended it.
    pub fn end_within(&mut self, limit: Duration) -> Option<i32> {
        let end = Instant::now() + limit;
        let status = loop {
            if let Some(status) = self.process.try_wait().unwrap() {
                break status;
            }
            let running = Instant::now() < end;
            self.log.extend(self.lines.try_iter());
            assert!(running, "it still runs: {:#?}", self.log);
            thread::sleep(PAUSE);
        };
        self.log.extend(self.lines.iter());
        assert!(status.code().is_some() || status.signal().is_some());
        status.code()
    }

    /// The lines with these words.
    pub fn lines_with(&self, words: &str) -> Vec<&str> {
        let lines = self.log.iter().map(|line| &**line);
        lines.filter(|line| line.contains(words)).collect()
    }

    /// The lines of what is not as it should be, but for those of the clock. Whether that is trusted hangs on the machine
    /// that runs the test.
    pub fn complaints(&self) -> Vec<&String> {
        let is_bad = |line: &&String| line.contains(" WARN ") || line.contains(" ERROR ");
        let lines = self.log.iter().filter(is_bad);
        lines.filter(|line| !line.contains("clock is")).collect()
    }

    /// Where the API listens, by the one line that says so. Wait for that line first.
    pub fn api(&self) -> SocketAddr {
        let lines = self.lines_with(" api=");
        let [line] = &*lines else {
            panic!("{lines:?} in {:#?}", self.log);
        };
        let (_, address) = line.split_once("INFO the API listens api=").unwrap();
        address.parse().unwrap()
    }

    pub fn get(&self, path: &str) -> (u16, Json) {
        self.ask(&format!("GET {path} HTTP/1.1"), "")
    }

    /// Turns the fan on at the level of an operator, which succeeds. Gives the id of the claim.
    ///
    /// When the disk takes longer than the node waits for it, the node sends nothing to the device and answers that the
    /// same key is to be used again after a while. This does so. Any other answer than a success fails the test.
    pub fn turn_on_the_fan(&self) -> String {
        self.turn_on_the_fan_once("one")
    }

    /// The same as a request with this key. A second one with the same key gets the claim of the first.
    pub fn turn_on_the_fan_once(&self, key: &str) -> String {
        self.command_the_fan(key, &Json::Null)
    }

    /// The same, and the claim ends by itself after this time.
    pub fn turn_on_the_fan_for(&self, time: Duration) -> String {
        let after_ms = u64::try_from(time.as_millis()).unwrap();
        self.command_the_fan("timed", &json!({"after_ms": after_ms}))
    }

    fn command_the_fan(&self, key: &str, ends: &Json) -> String {
        let value = json!({"kind": "boolean", "boolean": true});
        let body = json!({
            "value": value, "level": "operator", "by": "Ada", "reason": "Filter change", "ends": ends,
        });
        let body = body.to_string();
        let fan: PointId = id(1);
        let head = format!(
            "POST /api/v0/points/{fan}/commands HTTP/1.1\r\nIdempotency-Key: {key}\r\n\
             Content-Type: application/json\r\nContent-Length: {}",
            body.len()
        );
        let mut tries = 1;
        loop {
            let (status, answer) = self.ask(&head, &body);
            let is_to_ask_again = status == 503
                && answer["code"] == "storage_not_known"
                && answer["ask_again_with"] == "same_key";
            if !is_to_ask_again || tries == MOST_TRIES {
                assert_eq!(status, 200, "after {tries} tries: {answer}");
                return answer["id"].as_str().unwrap().to_owned();
            }
            tries += 1;
            let wait = answer["retry_after_s"].as_u64().unwrap();
            thread::sleep(Duration::from_secs(wait));
        }
    }

    /// Lets go of a claim for a person.
    pub fn release(&self, claim: &str) -> (u16, Json) {
        let body = json!({"by": "Ada"}).to_string();
        let head = format!(
            "POST /api/v0/claims/{claim}/release HTTP/1.1\r\nContent-Type: application/json\r\n\
             Content-Length: {}",
            body.len()
        );
        self.ask(&head, &body)
    }

    fn ask(&self, head: &str, body: &str) -> (u16, Json) {
        let host = self.api();
        let mut stream = TcpStream::connect(host).unwrap();
        stream.set_read_timeout(Some(LONG)).unwrap();
        let request = format!("{head}\r\nHost: {host}\r\nConnection: close\r\n\r\n{body}");
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        let (head, body) = answer.split_once("\r\n\r\n").unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, serde_json::from_str(body).unwrap())
    }
}
