//! A building with one device and a node that can command it: the API, the command path, the ledger, the BACnet
//! driver and the simulated device, each of them the real one.

use std::fs;
use std::future::poll_fn;
use std::num::{NonZeroU32, NonZeroUsize};
use std::path::Path;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Poll;
use std::time::{Duration, UNIX_EPOCH};

use axum::body::Bytes;
use bacnet_encoding::apdu::{Apdu, decode_apdu};
use bacnet_encoding::npdu::decode_npdu;
use bacnet_encoding::primitives::decode_application_value;
use bacnet_services::write_property::WritePropertyRequest;
use bacnet_types::enums::ConfirmedServiceChoice;
use bacnet_types::primitives::PropertyValue;
use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::clock::{BootId, SimulatedClock};
use kelva_base::id::{ClaimId, DeviceId, NetworkId, PointId};
use kelva_base::store::Store;
use kelva_base::store::faults::Closing;
use kelva_base::supervision::{Fence, Heartbeat};
use kelva_bench_device::{DeviceOptions, InMemoryLink, Point as Simulated, SimulatedDevice};
use kelva_drivers::bacnet::{DeviceSettings, Limits as DriverLimits, NetworkSettings, start_on};
use kelva_drivers::contract::{Driver, DriverTask, PointAddress, PointSource, StationAddress};
use kelva_faults::reader::EventReader;
use kelva_points::collection::Collector;
use kelva_points::command::{
    AskedEnd, Boot, CommandPath, CommandSettings, Commands, Level, LevelTable, NodeCommands,
    PersonName, ReleaseRequest, RequestKey, WriteRequest, Writer,
};
use kelva_points::point::{Accepts, Point, PointUnit, Scale, Unit};
use kelva_points::sample::Value;
use kelva_points::table::Intake;
use kelva_points::text::FieldText;
use kelva_runtime::sink::frame_queue;
use serde_json::{Value as Json, json};
use tokio::task::{AbortHandle, JoinHandle};
use tokio::time::sleep;

use super::{Answer, Api, Folder, backlog, equipment, nowhere, point, rule, start};
use crate::app::State;
use crate::limits::Limits;
use crate::{ApiFootprint, COMMANDS_PER_MINUTE, CommandCount};

pub const SECOND: Duration = Duration::from_secs(1);

/// The points of the building. A number is also what the id is made from.
pub const SETPOINT: u8 = 1;
pub const FAN: u8 = 2;
/// An input, which nobody can command.
pub const AIR: u8 = 3;

const DEVICE: u32 = 1001;

/// The clock of the node moves in steps of this length, along with the one of the tests.
const STEP: Duration = Duration::from_millis(50);

pub const CELSIUS: PointUnit = PointUnit {
    unit: Unit::DegreesCelsius,
    scale: Scale::Absolute,
};

/// The setpoint from 10 to 30 degrees Celsius, the fan, and the temperature.
pub fn outputs() -> Vec<Point> {
    let named = |number, name, accepts| Point {
        id: point(number),
        name: FieldText::new(name),
        accepts,
        stale_after: 15 * SECOND,
        enabled: true,
    };
    let degrees = |range| Accepts::Number {
        unit: Some(CELSIUS),
        unit_is_stated: false,
        range: Some(range),
    };
    vec![
        named(
            SETPOINT,
            "Supply air temperature setpoint",
            degrees(10.0..=30.0),
        ),
        named(FAN, "Supply fan command", Accepts::Boolean),
        named(AIR, "Supply air temperature", degrees(-40.0..=80.0)),
    ]
}

/// The setpoint and the fan may be written, and a person has confirmed the shipped level table.
pub fn settings() -> CommandSettings {
    let grace = PersonName::new("Grace").unwrap();
    CommandSettings {
        table: LevelTable::shipped().confirmed(grace, UNIX_EPOCH),
        allowed: outputs().into_iter().take(2).collect(),
        boot: Boot {
            id: nowhere::boot(),
            clock: SimulatedTrust::trusted().trust(),
        },
    }
}

/// Settings for another run of the boot clock.
pub fn after_a_reboot() -> CommandSettings {
    let mut settings = settings();
    settings.boot.id = BootId::new("second").unwrap();
    settings
}

/// What is there when the node has no power.
pub struct Building {
    pub clock: SimulatedClock,
    pub link: InMemoryLink,
    pub device: SimulatedDevice,
    pub folder: Folder,
    /// What the driver of each node that starts from now on may ask for and keep.
    pub driver: DriverLimits,
    time: AbortHandle,
}

impl Drop for Building {
    fn drop(&mut self) {
        self.time.abort();
    }
}

impl Building {
    pub async fn new() -> Self {
        let clock = SimulatedClock::starting_at(start());
        let link = InMemoryLink::new();
        let passing = clock.clone();
        let time = tokio::spawn(async move {
            loop {
                passing.advance(STEP);
                sleep(STEP).await;
            }
        });
        Self {
            device: start_device(&link, DEVICE).await,
            clock,
            link,
            folder: Folder::new(),
            driver: DriverLimits::default(),
            time: time.abort_handle(),
        }
    }

    /// The building with a node that has read every point.
    pub async fn with_node() -> (Self, Node) {
        let building = Self::new().await;
        let node = building.start(settings()).await;
        (building, node)
    }

    pub async fn start(&self, settings: CommandSettings) -> Node {
        let objects = [
            Simulated::SupplyAirTemperatureSetpoint,
            Simulated::SupplyFanCommand,
            Simulated::SupplyAirTemperature,
        ];
        self.start_on(settings, &objects).await
    }

    /// What the driver of a node is started with.
    pub fn network(&self) -> NetworkSettings {
        NetworkSettings {
            network: NetworkId::mint(UNIX_EPOCH, [1; 10]).unwrap(),
            device: DeviceSettings {
                id: DeviceId::mint(UNIX_EPOCH, [1; 10]).unwrap(),
                instance: DEVICE,
                address: StationAddress::Ip(self.link.device_address()),
            },
            limits: self.driver,
        }
    }

    /// Starts a node that has the points with the numbers from 1 on at these `objects`.
    pub async fn start_on(&self, settings: CommandSettings, objects: &[Simulated]) -> Node {
        let network = self.network();
        let device = network.device.id;
        let link = self.link.clone();
        let driver = start_on(
            network,
            self.clock.clock(),
            Heartbeat::default(),
            move || Ok(link.node_port()),
        );
        let Driver {
            read, write, task, ..
        } = driver.unwrap();
        let sources = (1..).zip(objects).map(|(number, simulated)| {
            let object = simulated.object();
            let object_type = u16::try_from(object.object_type().to_raw()).unwrap();
            PointSource {
                point: point(number),
                device,
                address: PointAddress::present_value(object_type, object.instance_number()),
            }
        });
        let mut updates = read.watch(sources.collect()).unwrap();
        // A point that may be written is declared in the table as it is for the command path.
        let declared = outputs().into_iter().map(|point| {
            let allowed = settings.allowed.iter().find(|it| it.id == point.id);
            allowed.cloned().unwrap_or(point)
        });
        let intake = Intake::new(declared, self.clock.clock(), 1).unwrap();
        let points = intake.latest_values();
        let collector = Collector::new(intake, Heartbeat::default());
        tokio::spawn(async move { collector.run(&mut updates).await });

        let file = self.folder.file();
        let store = Store::open(&file).unwrap();
        let frames = frame_queue(NonZeroUsize::MIN).1;
        let backlog = backlog(&rule(), equipment(1), frames, &self.clock.clock());
        drop(backlog.next_turn().open(&store).unwrap());
        let (boot, clock) = (settings.boot.id.clone(), self.clock.clock());
        let opened = CommandPath::open(
            settings,
            write,
            &store,
            self.clock.clock(),
            Heartbeat::default(),
        );
        let (path, commands) = opened.unwrap();
        let is_hanging = Arc::new(AtomicBool::new(false));
        let hangs = Arc::clone(&is_hanging);
        let path = tokio::spawn(async move {
            let mut run = pin!(path.run());
            poll_fn(|context| match hangs.load(Ordering::Relaxed) {
                true => Poll::Pending,
                false => run.as_mut().poll(context),
            })
            .await;
        });
        // The driver hears of the device, and a second later the command path looks at it.
        sleep(2 * SECOND).await;
        // Nobody closes this one, so a test sees what the API answers when the way of its commands is closed.
        let fence = Fence::default();
        let state = move |commands: Commands, command_count| State {
            clock: clock.clone(),
            points: points.clone(),
            events: EventReader::open(&file).unwrap(),
            began: 0,
            rules: Vec::new(),
            commands,
            pass: fence.pass(),
            boot: boot.clone(),
            command_count,
            footprint: ApiFootprint::default(),
        };
        let command_count = CommandCount::new(COMMANDS_PER_MINUTE);
        let first = state(Commands::clone(&commands), command_count.clone());
        Node {
            commands,
            api: Api::of(first, Limits::default()),
            command_count,
            state: Box::new(state),
            path: path.abort_handle(),
            is_hanging,
            driver: Some(task),
            store: store.closing(),
        }
    }

    /// What the node's slot of a point holds.
    pub async fn slot(&self, point: Simulated) -> Option<PropertyValue> {
        let slots = self.device.priority_array(point).await.unwrap();
        Some(slots[7].clone()).filter(|held| *held != PropertyValue::Null)
    }

    /// The degrees in the node's slot of the setpoint.
    pub async fn degrees(&self) -> Option<f32> {
        match self.slot(Simulated::SupplyAirTemperatureSetpoint).await? {
            PropertyValue::Real(degrees) => Some(degrees),
            other => panic!("{other:?}"),
        }
    }

    /// Somebody else writes to a slot of the setpoint.
    pub async fn written_by_another(&self, slot: u8, degrees: f32) {
        let (point, value) = (
            Simulated::SupplyAirTemperatureSetpoint,
            PropertyValue::Real(degrees),
        );
        self.device.write_slot(point, slot, value).await.unwrap();
    }

    /// Puts another device in the place of the one there.
    pub async fn exchange_device(&mut self) {
        self.device = start_device(&self.link, DEVICE + 1).await;
    }

    /// How many requests of the node wrote a value, and how many emptied a slot. Those that nobody answered
    /// count too.
    pub fn sent(&self) -> (usize, usize) {
        let frames = self.link.sent_by_node();
        let values: Vec<_> = frames.iter().filter_map(written_by).collect();
        let releases = values.iter().filter(|value| **value == PropertyValue::Null);
        let releases = releases.count();
        (values.len() - releases, releases)
    }

    /// Waits until the node has sent so many requests that write a value.
    pub async fn until_sent(&self, count: usize) {
        for _ in 0..1000 {
            if self.sent().0 >= count {
                return;
            }
            sleep(STEP / 5).await;
        }
        panic!("the node sent nothing");
    }

    /// The states of the claims in the ledger, in the order in which they were made.
    pub fn rows(&self) -> Vec<String> {
        let ledger = self.sqlite();
        let states = "SELECT state FROM points_claim ORDER BY sequence";
        let mut states = ledger.prepare(states).unwrap();
        let states = states.query_map([], |row| row.get(0)).unwrap();
        states.map(Result::unwrap).collect()
    }

    /// A connection to the node's file, for what the node never does to it.
    pub fn sqlite(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.folder.file()).unwrap()
    }

    /// Moves the node's file away, or back, so that nothing can be stored or read meanwhile.
    pub fn take_file_away(&self, is_away: bool) {
        let here = self.folder.file();
        let there = here.with_file_name("away");
        for end in ["", "-wal", "-shm"] {
            let name = |path: &Path| format!("{}{end}", path.display());
            let (from, to) = if is_away {
                (name(&here), name(&there))
            } else {
                (name(&there), name(&here))
            };
            fs::rename(from, to).unwrap();
        }
    }
}

async fn start_device(link: &InMemoryLink, instance: u32) -> SimulatedDevice {
    let options = DeviceOptions {
        instance,
        clock: None,
    };
    SimulatedDevice::start_on(link, options).await.unwrap()
}

/// The value that a frame of the node writes, if it writes one.
fn written_by(frame: &Bytes) -> Option<PropertyValue> {
    let npdu = decode_npdu(frame.clone()).unwrap();
    if npdu.is_network_message() {
        return None;
    }
    let Apdu::ConfirmedRequest(request) = decode_apdu(npdu.payload.clone()).unwrap() else {
        return None;
    };
    if request.service_choice != ConfirmedServiceChoice::WRITE_PROPERTY {
        return None;
    }
    let write = WritePropertyRequest::decode(&request.service_request).unwrap();
    let (value, _) = decode_application_value(&write.property_value, 0).unwrap();
    Some(value)
}

/// A node that runs.
pub struct Node {
    pub api: Api,
    pub commands: NodeCommands,
    /// What each API of this node counts with.
    command_count: CommandCount,
    state: Box<dyn Fn(Commands, CommandCount) -> State>,
    path: AbortHandle,
    is_hanging: Arc<AtomicBool>,
    pub driver: Option<DriverTask>,
    store: Closing,
}

impl Node {
    /// Serves anew with other bounds and a count that begins. What was served before goes on, without any news for its streams.
    pub fn serve_with(&mut self, limits: Limits, commands_per_minute: u32) {
        self.command_count = CommandCount::new(NonZeroU32::new(commands_per_minute).unwrap());
        let commands = Commands::clone(&self.commands);
        let state = (self.state)(commands, self.command_count.clone());
        self.api.kill_the_desk();
        self.api = Api::of(state, limits);
    }

    /// Serves anew, as the start of the API that has this fence.
    pub fn serve_for(&mut self, fence: &Fence) {
        let commands = self.commands.for_part(fence.pass()).unwrap();
        let state = (self.state)(commands, self.command_count.clone());
        self.api.kill_the_desk();
        self.api = Api::of(state, Limits::default());
    }

    /// Sends a command, and checks that the answer is one that the OpenAPI document allows.
    pub async fn command(&mut self, number: u8, key: &str, body: &Json) -> Answer {
        self.api
            .post(&commands_of(point(number)), Some(key), body)
            .await
    }

    /// Writes the setpoint, which succeeds, and gives the claim.
    pub async fn set(&mut self, key: &str, degrees: f64) -> Json {
        let answer = self.command(SETPOINT, key, &to(degrees)).await;
        assert_eq!(answer.status, 200, "{:?}", answer.json());
        answer.json()
    }

    pub async fn release(&mut self, claim: &Json) -> Answer {
        let path = format!("{}/release", path_of(claim));
        self.api.post(&path, None, &json!({"by": "Ada"})).await
    }

    /// The claim as it is now.
    pub async fn look_up(&mut self, claim: &Json) -> Json {
        let answer = self.api.get(&path_of(claim)).await;
        assert_eq!(answer.status, 200, "{:?}", answer.json());
        answer.json()
    }

    /// Somebody who does not come through the API commands the fan.
    pub fn command_by_another(&self, key: &str, on: bool) -> JoinHandle<()> {
        let answer = self.commands.write(fan_by_grace(key, on));
        tokio::spawn(async move { drop(answer.await) })
    }

    /// Somebody who does not come through the API releases a claim.
    pub fn release_by_another(&self, claim: ClaimId) -> JoinHandle<()> {
        let (by, reason) = (grace(), None);
        let answer = self.commands.release(ReleaseRequest { claim, by, reason });
        tokio::spawn(async move { drop(answer.await) })
    }

    /// Takes the power from the node, and waits until its driver has ended and nothing of it has the store open any more. A test
    /// that has a handle of its own on the node lets go of it before.
    ///
    /// The task that brings news to the streams is ended here by hand. [`Api`] does not end it when it is dropped, as the
    /// server of a real node does, and the task asks the store for events for as long as it runs.
    ///
    /// The second at the end is for a frame that waits in the link: it can still leave after the driver has ended (AIO-1307).
    pub async fn crash(mut self) {
        let store = self.store.clone();
        self.path.abort();
        // The API goes last, so that whoever waits for an answer still hears that the command path has ended.
        let ends = async move {
            self.driver.take().unwrap().stop().await;
            self.api.kill_the_desk();
            drop(self);
        };
        store.wait_after("the driver", ends).await;
        sleep(SECOND).await;
    }

    /// From now on the command path does nothing more, as when the disk never answers it.
    pub fn hang_the_path(&self) {
        self.is_hanging.store(true, Ordering::Relaxed);
    }

    /// Ends the command path alone, as a panic in it would.
    pub async fn end_the_path(&self) {
        self.path.abort();
        sleep(STEP).await;
    }
}

fn grace() -> Writer {
    Writer::PersonAsNamed(PersonName::new("Grace").unwrap())
}

/// A request of Grace's to turn the fan on or off.
pub fn fan_by_grace(key: &str, on: bool) -> WriteRequest {
    WriteRequest {
        key: RequestKey::new(key).unwrap(),
        writer: grace(),
        point: point(FAN),
        level: Level::Operator,
        value: Value::Boolean(on),
        unit: None,
        reason: FieldText::new("Filter change"),
        end: AskedEnd::Default,
    }
}

/// The path that commands of a point go to.
pub fn commands_of(point: PointId) -> String {
    format!("/api/v0/points/{point}/commands")
}

/// The id of a claim that no ledger has.
pub fn nobodys_claim() -> String {
    ClaimId::mint(UNIX_EPOCH, [9; 10]).unwrap().to_string()
}

/// The path of a claim that the API gave.
pub fn path_of(claim: &Json) -> String {
    format!("/api/v0/claims/{}", claim["id"].as_str().unwrap())
}

/// The body of a command for the setpoint.
pub fn to(degrees: f64) -> Json {
    json!({
        "value": {
            "kind": "number",
            "number": degrees,
            "unit": {"code": "DEG_C", "scale": "absolute"},
        },
        "level": "operator",
        "by": "Ada",
        "reason": "The rooms on the north side are too cold.",
    })
}

/// The body of a command for the fan.
pub fn turn(on: bool) -> Json {
    json!({
        "value": {"kind": "boolean", "boolean": on},
        "level": "operator",
        "by": "Ada",
        "reason": "Filter change",
    })
}

/// `body` with another value at `pointer`.
pub fn with(mut body: Json, pointer: &str, value: Json) -> Json {
    let (parent, name) = pointer.rsplit_once('/').unwrap();
    body.pointer_mut(parent).unwrap()[name] = value;
    body
}
