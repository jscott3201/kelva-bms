//! A building with one device, a node that comes and goes, and the node's file.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::future::pending;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::clock::{BootId, Clock, MonotonicTime, SimulatedClock};
use kelva_base::id::{ClaimId, DeviceId, NetworkId, PointId};
use kelva_base::store::Store;
use kelva_base::supervision::{Calls, Heartbeat};
use kelva_bench_device::{DeviceOptions, InMemoryLink, Point as Simulated, SimulatedDevice};
use kelva_drivers::bacnet::{DeviceSettings, Limits, NetworkSettings, start_on};
use kelva_drivers::contract::{
    DeviceIdentity, Driver, DriverTask, Levels, NotSent, Pending, PointAddress, PointSource,
    ReadHalf, ReleaseOrder, Report, StationAddress, Value as DeviceValue, WriteAnswer,
    WriteBlocked, WriteHalf, WriteOrder, WritePlace,
};
use kelva_points::command::{
    Answer, AskedEnd, Boot, Claim, CommandPath, CommandSettings, Commands, Level, LevelTable,
    NodeCommands, PersonName, ReleaseRefused, ReleaseRequest, RequestKey, StartRefused,
    WriteRequest, Writer,
};
use kelva_points::point::{Accepts, Point, PointUnit, Scale, Unit};
use kelva_points::sample::Value;
use kelva_points::text::FieldText;
use rusqlite::Connection;
use tokio::task::JoinHandle;
use tokio::time::sleep;

use crate::turns::{May, Turns};
use crate::wire::{Cable, INSTANCE, Told, Wire, Writers};

pub const SECOND: Duration = Duration::from_secs(1);
pub const MINUTE: Duration = Duration::from_secs(60);

/// Both clocks move in steps of this length, so they are never further apart.
const STEP: Duration = Duration::from_millis(50);

pub const SETPOINT: Simulated = Simulated::SupplyAirTemperatureSetpoint;
pub const FAN: Simulated = Simulated::SupplyFanCommand;

/// What the node collects, with the ids 1, 2 and 3. The third is no output.
const COLLECTED: [Simulated; 3] = [SETPOINT, FAN, Simulated::SupplyAirTemperature];

pub fn id(number: u8) -> PointId {
    PointId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

pub const CELSIUS: PointUnit = PointUnit {
    unit: Unit::DegreesCelsius,
    scale: Scale::Absolute,
};

/// The setpoint with the id 1, from 10 to 30 degrees Celsius.
pub fn setpoint() -> Point {
    Point {
        id: id(1),
        name: FieldText::new("Supply air temperature setpoint"),
        accepts: Accepts::Number {
            unit: Some(CELSIUS),
            range: Some(10.0..=30.0),
        },
        stale_after: 15 * SECOND,
        enabled: true,
    }
}

/// The command of the fan with the id 2.
pub fn fan() -> Point {
    Point {
        id: id(2),
        name: FieldText::new("Supply fan command"),
        accepts: Accepts::Boolean,
        stale_after: 15 * SECOND,
        enabled: true,
    }
}

pub fn ada() -> Writer {
    Writer::PersonAsNamed(PersonName::new("Ada").unwrap())
}

/// The shipped table, confirmed by a person.
pub fn confirmed() -> LevelTable {
    LevelTable::shipped().confirmed(PersonName::new("Grace").unwrap(), UNIX_EPOCH)
}

pub fn boot(id: &str, clock_is_trusted: bool) -> Boot {
    Boot {
        id: BootId::new(id).unwrap(),
        clock: match clock_is_trusted {
            true => SimulatedTrust::trusted().trust(),
            false => SimulatedTrust::untrusted().trust(),
        },
    }
}

/// Has the time service put the clock of the site back by 20 minutes, right after so many readings of it more. It is trusted
/// from then on.
pub fn synchronise_after(site: &Site, readings: usize, trust: &SimulatedTrust) {
    let (clock, trust) = (site.clock.clone(), trust.clone());
    site.clock.after_reading(readings, move || {
        clock.set_civil(clock.clock().now().civil() - 20 * MINUTE);
        trust.set(SimulatedTrust::trusted().trust().now());
    });
}

/// The setpoint and the fan may be written, and the table is confirmed.
pub fn settings(boot: Boot) -> CommandSettings {
    CommandSettings {
        table: confirmed(),
        allowed: vec![setpoint(), fan()],
        boot,
    }
}

/// A request for this setpoint that lasts for four hours.
pub fn set(key: &str, degrees: f64) -> WriteRequest {
    WriteRequest {
        key: RequestKey::new(key).unwrap(),
        writer: ada(),
        point: id(1),
        level: Level::Operator,
        value: Value::Number(degrees),
        unit: Some(CELSIUS),
        reason: FieldText::new("the room is too cold"),
        end: AskedEnd::Default,
    }
}

/// A request for the fan that lasts for four hours.
pub fn turn(key: &str, on: bool) -> WriteRequest {
    WriteRequest {
        point: id(2),
        value: Value::Boolean(on),
        unit: None,
        ..set(key, 0.0)
    }
}

pub fn lasting(length: Duration, request: WriteRequest) -> WriteRequest {
    WriteRequest {
        end: AskedEnd::After(length),
        ..request
    }
}

pub fn end_of(claim: ClaimId) -> ReleaseRequest {
    ReleaseRequest {
        claim,
        by: ada(),
        reason: None,
    }
}

/// The folder of the node's file. It is deleted with the test.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new() -> Self {
        let mut random = [0; 8];
        getrandom::fill(&mut random).unwrap();
        let name = format!("kelva-command-{:016x}", u64::from_ne_bytes(random));
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(path.join("away")).unwrap();
        Self(path)
    }

    pub fn file(&self) -> PathBuf {
        self.0.join("node.db")
    }

    /// How many changes the log of the file holds. The last page of each says how large the file is then.
    fn changes(&self) -> usize {
        let log = fs::read(self.0.join("node.db-wal")).unwrap();
        let number = |at: usize| u32::from_be_bytes(log[at..at + 4].try_into().unwrap());
        let length = 24 + usize::try_from(number(8)).unwrap();
        let pages = (32..log.len()).step_by(length);
        // What is left of an older log has other numbers.
        let pages = pages.filter(|page| log[page + 8..page + 16] == log[16..24]);
        pages.filter(|page| number(page + 4) > 0).count()
    }

    /// Moves the file and what belongs to it away, or back.
    fn carry(&self, is_back: bool) {
        for name in ["node.db", "node.db-wal", "node.db-shm"] {
            let (here, there) = (self.0.join(name), self.0.join("away").join(name));
            let (from, to) = if is_back {
                (there, here)
            } else {
                (here, there)
            };
            fs::rename(from, to).unwrap();
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The building: what is there when the node has no power.
pub struct Site {
    pub clock: SimulatedClock,
    pub link: InMemoryLink,
    pub wire: Arc<Wire>,
    pub folder: Folder,
    /// The device at the address.
    pub device: Arc<SimulatedDevice>,
}

impl Drop for Site {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.wire.check();
        }
    }
}

impl Site {
    pub async fn new() -> Self {
        let start = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let clock = SimulatedClock::starting_at(start);
        let link = InMemoryLink::new();
        let device = Arc::new(start_device(&link, INSTANCE).await);
        Self {
            wire: Arc::new(Wire::new(clock.clock(), Arc::clone(&device))),
            clock,
            link,
            folder: Folder::new(),
            device,
        }
    }

    /// The building with a node that has read every point.
    pub async fn with_node() -> (Self, Node) {
        let site = Self::new().await;
        let node = site.start_node(boot("first", false)).await;
        (site, node)
    }

    /// Starts a node that may write the setpoint and the fan, and lets it read every point.
    pub async fn start_node(&self, boot: Boot) -> Node {
        self.start_node_with(settings(boot)).await.unwrap()
    }

    pub async fn start_node_with(&self, settings: CommandSettings) -> Result<Node, StartRefused> {
        self.start_node_on(settings, &COLLECTED).await
    }

    /// Starts a node that collects `points`, with the ids from 1 on.
    pub async fn start_node_on(
        &self,
        settings: CommandSettings,
        points: &[Simulated],
    ) -> Result<Node, StartRefused> {
        let objects: Vec<_> = points.iter().map(|point| point.object()).collect();
        self.start_node_for(settings, &objects).await
    }

    /// Starts a node that collects `objects`, with the ids from 1 on.
    pub async fn start_node_for(
        &self,
        settings: CommandSettings,
        objects: &[ObjectIdentifier],
    ) -> Result<Node, StartRefused> {
        let id_of_device = DeviceId::mint(UNIX_EPOCH, [1; 10]).unwrap();
        let network = NetworkSettings {
            network: NetworkId::mint(UNIX_EPOCH, [1; 10]).unwrap(),
            device: DeviceSettings {
                id: id_of_device,
                instance: INSTANCE,
                address: StationAddress::Ip(self.link.device_address()),
            },
            limits: Limits::default(),
        };
        let is_dead = Arc::new(AtomicBool::new(false));
        let (link, wire, dead) = (
            self.link.clone(),
            Arc::clone(&self.wire),
            Arc::clone(&is_dead),
        );
        let driver = start_on(
            network,
            self.clock.clock(),
            Heartbeat::default(),
            move || {
                Ok(Cable {
                    port: link.node_port(),
                    wire: Arc::clone(&wire),
                    is_dead: Arc::clone(&dead),
                })
            },
        );
        let Driver {
            read, write, task, ..
        } = driver.unwrap();
        let sources = (1..).zip(objects).map(|(number, object)| {
            let object_type = u16::try_from(object.object_type().to_raw()).unwrap();
            PointSource {
                point: id(number),
                device: id_of_device,
                address: PointAddress::present_value(object_type, object.instance_number()),
            }
        });
        let mut updates = read.watch(sources.collect()).unwrap();
        tokio::spawn(async move { while updates.next().await.is_some() {} });

        let halt = Arc::new(Mutex::new(None));
        let more_losses = Arc::new(AtomicU64::new(0));
        let read_backs = Arc::new(Mutex::new(ReadBacks::default()));
        let released = Arc::new(Mutex::new(BTreeSet::new()));
        let turns = Turns::default();
        let points = settings.allowed.iter().map(|point| point.id).collect();
        let device = Halting {
            device: write,
            halt: Arc::clone(&halt),
            more_losses: Arc::clone(&more_losses),
            clock: self.clock.clock(),
            read_backs: Arc::clone(&read_backs),
            wire: Arc::clone(&self.wire),
            released: Arc::clone(&released),
            turns: turns.clone(),
        };
        let file = self.folder.file();
        let store = Store::open(&file).unwrap();
        let (device, clock) = (Box::new(device), self.clock.clock());
        let (path, commands) =
            CommandPath::open(settings, device, &store, clock, Heartbeat::default())?;
        self.wire.read_ledger(&file);
        let told = Arc::clone(&read_backs.lock().unwrap().told);
        self.wire.node_is_told(told);
        turns.node_runs(Commands::clone(&commands), points);
        let path = tokio::spawn(async move {
            path.run().await;
        });
        let node = Node {
            releaser: Releaser {
                commands: Commands::clone(&commands),
                released,
                turns,
            },
            commands,
            read,
            more_losses,
            read_backs,
            halt,
            path,
            driver: task,
            is_dead,
        };
        // The driver hears of the device, and a second later the command path looks at it.
        self.pass(2 * SECOND).await;
        Ok(node)
    }

    pub fn now(&self) -> MonotonicTime {
        self.clock.clock().now().monotonic()
    }

    /// How long `claim` still lasts in the run `boot` of the clock.
    pub fn left(&self, claim: &Claim, boot: &str) -> Duration {
        let boot = BootId::new(boot).unwrap();
        claim.time_left(&boot, self.now()).unwrap()
    }

    pub fn date(&self) -> SystemTime {
        self.clock.clock().now().civil()
    }

    /// Lets `time` pass on both clocks, a step at a time.
    pub async fn pass(&self, time: Duration) {
        self.pass_in_steps_of(STEP, time).await;
    }

    /// The same for a long time in which little happens.
    pub async fn pass_quickly(&self, time: Duration) {
        self.pass_in_steps_of(SECOND, time).await;
    }

    async fn pass_in_steps_of(&self, longest: Duration, time: Duration) {
        let mut left = time;
        while !left.is_zero() {
            let step = left.min(longest);
            self.clock.advance(step);
            sleep(step).await;
            left -= step;
        }
    }

    /// Lets time pass, a `step` at a time, until `is_so`. Nothing here takes half an hour: a test fails then,
    /// where it would go on for ever.
    pub async fn pass_until(&self, step: Duration, is_so: impl Fn() -> bool) {
        let longest = self.now().saturating_add(30 * MINUTE);
        while !is_so() {
            assert!(self.now() < longest, "it never comes");
            self.pass(step).await;
        }
    }

    /// What `call` gives, while time passes.
    pub async fn finish<T: Send + 'static>(
        &self,
        call: impl Future<Output = T> + Send + 'static,
    ) -> T {
        let call = tokio::spawn(call);
        self.pass_until(STEP, || call.is_finished()).await;
        call.await.unwrap()
    }

    pub async fn write(&self, node: &Node, request: WriteRequest) -> Answer {
        self.finish(node.commands.write(request)).await
    }

    /// Writes, and gives the claim of it.
    pub async fn claim(&self, node: &Node, request: WriteRequest) -> Claim {
        self.write(node, request).await.claim.unwrap()
    }

    pub async fn release(&self, node: &Node, claim: ClaimId) -> Result<Claim, ReleaseRefused> {
        self.finish(node.release(claim)).await
    }

    /// How many changes of its file the node has made since it was opened for the first time.
    pub fn changes(&self) -> usize {
        self.folder.changes()
    }

    /// The claim as it is now.
    pub async fn look_up(&self, node: &Node, claim: ClaimId) -> Claim {
        let commands = node.commands.clone();
        let found = self.finish(async move { commands.claim(claim).await });
        found.await.unwrap().unwrap()
    }

    /// The slots of `point` that are in use, and what they hold.
    pub async fn slots(&self, point: Simulated) -> Vec<(u8, PropertyValue)> {
        let slots = self.device.priority_array(point).await.unwrap();
        (1..)
            .zip(slots)
            .filter(|(_, held)| *held != PropertyValue::Null)
            .collect()
    }

    /// The degrees in the node's slot of the setpoint.
    pub async fn held(&self) -> Option<f32> {
        let slots = self.device.priority_array(SETPOINT).await.unwrap();
        match &slots[7] {
            PropertyValue::Null => None,
            PropertyValue::Real(number) => Some(*number),
            other => panic!("{other:?}"),
        }
    }

    /// Somebody else writes to a slot of the device.
    pub async fn foreign_write(&self, point: Simulated, slot: u8, value: PropertyValue) {
        // The link hears of it first: a request of the node may leave while the device carries this out.
        if slot == 8 {
            self.wire.written_by_another(point.object());
        }
        self.device.write_slot(point, slot, value).await.unwrap();
    }

    /// Puts another device in the place of the one there, and gives the old one, with who wrote to it.
    pub async fn exchange(&mut self, instance: u32) -> (Arc<SimulatedDevice>, Writers) {
        let device = Arc::new(start_device(&self.link, instance).await);
        let last = self.wire.exchanged(instance, Arc::clone(&device));
        (std::mem::replace(&mut self.device, device), last)
    }

    /// Takes the file away, so that the node can store nothing.
    pub fn take_file_away(&self) {
        self.folder.carry(false);
        self.wire.storage_fails(true);
    }

    /// Puts the file back, and waits until `node` has stored what it kept, if there is one that runs. It may
    /// be in the middle of something else.
    pub async fn bring_file_back(&self, node: Option<&Node>) {
        self.folder.carry(true);
        self.pass(3 * SECOND).await;
        let open = || node.map(|node| node.commands.open_claims());
        let fails = || node.is_some_and(|node| node.commands.storage_error().is_some());
        let is_stored = || !fails() && open().iter().flatten().all(|claim| claim.is_recorded);
        self.pass_until(SECOND, is_stored).await;
        self.wire.storage_fails(false);
    }

    /// The ledger's own rows: the claim, its state, its outcome, why it is over.
    pub fn rows(&self) -> Vec<[String; 4]> {
        let rows = "SELECT claim, state, outcome, coalesce(over_cause, '') FROM points_claim
            ORDER BY sequence";
        self.wire.in_ledger(|ledger| {
            let mut rows = ledger.prepare(rows).unwrap();
            let rows = rows.query_map([], |row| {
                Ok([row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?])
            });
            rows.unwrap().map(Result::unwrap).collect()
        })
    }

    /// Changes the node's file as somebody does who edits it by hand. Gives how many rows have changed.
    pub fn edit_ledger(&self, statement: &str) -> usize {
        let file = Connection::open(self.folder.file()).unwrap();
        file.execute(statement, []).unwrap()
    }

    /// The number of the row of `claim`.
    pub fn number_of(&self, claim: ClaimId) -> i64 {
        let number = "SELECT sequence FROM points_claim WHERE claim = ?1";
        let claim = [claim.to_string()];
        self.wire
            .in_ledger(|ledger| ledger.query_row(number, claim, |row| row.get(0)).unwrap())
    }

    /// The requests that wrote a value, and those that released a slot.
    pub fn sent(&self) -> (usize, usize) {
        let written = self.wire.written();
        let is_release = |value: &PropertyValue| *value == PropertyValue::Null;
        let releases = written.iter().filter(|one| is_release(&one.value)).count();
        (written.len() - releases, releases)
    }
}

async fn start_device(link: &InMemoryLink, instance: u32) -> SimulatedDevice {
    let options = DeviceOptions {
        instance,
        clock: None,
    };
    SimulatedDevice::start_on(link, options).await.unwrap()
}

/// A running node.
pub struct Node {
    pub commands: NodeCommands,
    /// The driver's other half.
    pub read: Arc<dyn ReadHalf>,
    more_losses: Arc<AtomicU64>,
    read_backs: Arc<Mutex<ReadBacks>>,
    /// Who asks for releases, in a way that the test device knows of them.
    pub releaser: Releaser,
    halt: Arc<Mutex<Option<Halt>>>,
    path: JoinHandle<()>,
    driver: DriverTask,
    is_dead: Arc<AtomicBool>,
}

#[derive(Clone)]
pub struct Releaser {
    commands: Commands,
    released: Arc<Mutex<BTreeSet<ClaimId>>>,
    turns: Turns,
}

impl Releaser {
    /// The same through another handle of the node.
    pub fn through(&self, commands: Commands) -> Self {
        Self {
            commands,
            ..self.clone()
        }
    }

    /// Asks for the release of `claim`. From now on its end is in the ledger before the device is asked for
    /// anything new, and it has its turn.
    pub fn release(
        &self,
        claim: ClaimId,
    ) -> impl Future<Output = Result<Claim, ReleaseRefused>> + Send + use<> {
        self.released.lock().unwrap().insert(claim);
        let asked = self.turns.release_is_asked(claim);
        let answer = self.commands.release(end_of(claim));
        async move {
            let answer = answer.await;
            asked.answer_came();
            answer
        }
    }
}

impl Node {
    /// Asks for the release of `claim`.
    pub fn release(
        &self,
        claim: ClaimId,
    ) -> impl Future<Output = Result<Claim, ReleaseRefused>> + Send + use<> {
        self.releaser.release(claim)
    }

    /// Lets the command path go no further than `halt`. A crash comes next.
    pub fn halt(&self, halt: Halt) {
        *self.halt.lock().unwrap() = Some(halt);
    }

    /// The driver has lost the device and has it back, and nobody was there to see it.
    pub fn device_was_lost(&self) {
        self.more_losses.fetch_add(1, Ordering::Relaxed);
    }

    /// Whether the driver has told the node what the device made of the value of `claim`, and that was `made`.
    pub fn was_told(&self, claim: &str, made: f64) -> bool {
        let made = Some(DeviceValue::Number(made));
        let read_backs = self.read_backs.lock().unwrap();
        read_backs.told.lock().unwrap().get(claim) == Some(&made)
    }

    /// Takes the power from the node: nothing of it is sent or stored any more.
    pub async fn crash(self, site: &Site) {
        self.is_dead.store(true, Ordering::Relaxed);
        self.path.abort();
        assert!(self.path.await.unwrap_err().is_cancelled());
        // What the disk is at ends by itself.
        site.pass(STEP).await;
    }

    /// The node without anybody who could ask for something.
    pub fn without_callers(self) -> DriverTask {
        self.releaser.turns.nobody_asks();
        drop((self.commands, self.releaser));
        self.driver
    }
}

/// Where a node loses its power.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    /// The claim is in the ledger and the driver has the order, and nothing was sent.
    BeforeWrite,
    /// The device has the value, and its answer was read.
    AfterWrite,
    BeforeRelease,
    AfterRelease,
}

/// What the node was told of the slots right after the device had taken a write. The first read that succeeds says
/// what the device made of the value, if it was asked for in time and the device was not lost in between.
#[derive(Default)]
struct ReadBacks {
    told: Told,
    /// The writes of which nothing was read since: by place the claim, what was there before, and until when.
    waiting: BTreeMap<String, (String, Option<DeviceValue>, MonotonicTime)>,
    losses: u64,
}

impl ReadBacks {
    fn read(&mut self, place: &str, levels: &Levels) {
        if let Some((claim, before, until)) = self.waiting.remove(place) {
            let made = held_in(levels).filter(|made| Some(made) != before.as_ref());
            if levels.read.monotonic() < until {
                self.told.lock().unwrap().insert(claim, made);
            }
        }
    }
}

/// The value in the node's slot.
fn held_in(levels: &Levels) -> Option<DeviceValue> {
    levels.at(Some(8))?.as_ref().ok().cloned()
}

/// The driver's write half, which can be held up. It lets every order through as it is, or none.
struct Halting {
    device: Box<dyn WriteHalf>,
    halt: Arc<Mutex<Option<Halt>>>,
    /// Losses beside those that the driver counts.
    more_losses: Arc<AtomicU64>,
    clock: Clock,
    read_backs: Arc<Mutex<ReadBacks>>,
    wire: Arc<Wire>,
    /// The claims that somebody has asked to release.
    released: Arc<Mutex<BTreeSet<ClaimId>>>,
    turns: Turns,
}

impl Halting {
    fn asks_anew(&self, own: Option<ClaimId>) {
        self.wire.asks_anew(&self.released.lock().unwrap(), own);
    }

    /// A call for the slot at `place` begins that writes no value.
    fn begins(&self, place: &str, released: Option<ClaimId>) {
        // A claim whose device is not on loopback has no turn.
        let is_near = |place: &WritePlace| {
            let address = self.device.address_of(place.device);
            matches!(address, Some(StationAddress::Ip(at)) if at.ip().is_loopback())
        };
        let may = |place: &str| {
            let place = self.device.place_named(place).ok();
            let place =
                place.filter(|place| self.device.may_release(place).is_ok() && is_near(place));
            let may_write = |place: &WritePlace| self.device.may_write(place.device);
            let is_lost = |why| matches!(why, Err(WriteBlocked::DeviceLost(_)));
            May {
                release: place.is_some(),
                look: place.is_some_and(|place| !is_lost(may_write(&place))),
            }
        };
        let now = self.clock.now().monotonic();
        let wrong = self.turns.begins(place, released, now, may);
        self.wire.is_wrong(wrong);
    }

    /// What is read of a device that was away says nothing of the writes from before.
    fn is_away(&self, is_away: bool) {
        if is_away {
            self.read_backs.lock().unwrap().waiting.clear();
        }
    }

    fn around(
        &self,
        before: Halt,
        after: Halt,
        call: impl FnOnce() -> Pending<'static, Result<Report, NotSent>>,
    ) -> Pending<'static, Result<Report, NotSent>> {
        let halt = *self.halt.lock().unwrap();
        if halt == Some(before) {
            return Box::pin(pending());
        }
        let call = call();
        Box::pin(async move {
            let result = call.await;
            if halt == Some(after) {
                pending::<()>().await;
            }
            result
        })
    }
}

impl WriteHalf for Halting {
    fn may_write(&self, device: DeviceId) -> Result<(), WriteBlocked> {
        let may_write = self.device.may_write(device);
        self.is_away(may_write.is_err());
        self.turns.may_write(may_write.is_ok());
        may_write
    }

    fn may_release(&self, place: &WritePlace) -> Result<(), WriteBlocked> {
        let may_release = self.device.may_release(place);
        self.is_away(may_release.is_err());
        may_release
    }

    fn losses(&self) -> u64 {
        let losses = self.device.losses() + self.more_losses.load(Ordering::Relaxed);
        let before = std::mem::replace(&mut self.read_backs.lock().unwrap().losses, losses);
        self.is_away(losses != before);
        if losses != before {
            self.turns.device_was_lost();
        }
        losses
    }

    fn in_flight(&self) -> Duration {
        self.device.in_flight()
    }

    fn calls(&self) -> Calls {
        self.device.calls()
    }

    fn place_of(&self, point: PointId) -> Result<WritePlace, NotSent> {
        let place = self.device.place_of(point)?;
        assert_eq!(place.identity, DeviceIdentity::Bacnet(INSTANCE));
        Ok(place)
    }

    fn place_named(&self, name: &str) -> Result<WritePlace, NotSent> {
        self.device.place_named(name)
    }

    fn address_of(&self, device: DeviceId) -> Option<StationAddress> {
        self.device.address_of(device)
    }

    fn as_sent(&self, point: PointId, value: &DeviceValue) -> Result<DeviceValue, NotSent> {
        self.turns.write_begins(point);
        self.device.as_sent(point, value)
    }

    fn apply(&self, order: WriteOrder) -> Pending<'static, Result<Report, NotSent>> {
        self.asks_anew(Some(order.claim));
        self.turns.write_goes_out();
        let (claim, place) = (order.claim.to_string(), order.place.to_string());
        let call = self.around(Halt::BeforeWrite, Halt::AfterWrite, || {
            self.device.apply(order)
        });
        let (clock, until) = (self.clock.clone(), self.in_flight());
        let read_backs = Arc::clone(&self.read_backs);
        let turns = self.turns.clone();
        Box::pin(async move {
            let result = call.await;
            turns.ends(&place, clock.now().monotonic());
            if let Ok(report) = &result
                && report.answer == WriteAnswer::Accepted
            {
                let until = clock.now().monotonic().saturating_add(until);
                let write = (claim, held_in(&report.before), until);
                let mut read_backs = read_backs.lock().unwrap();
                read_backs.waiting.insert(place.clone(), write);
                if let Ok(levels) = &report.after {
                    read_backs.read(&place, levels);
                }
            }
            result
        })
    }

    fn release(&self, order: ReleaseOrder) -> Pending<'static, Result<Report, NotSent>> {
        self.asks_anew(None);
        let place = order.place.to_string();
        self.begins(&place, Some(order.claim));
        let call = self.around(Halt::BeforeRelease, Halt::AfterRelease, || {
            self.device.release(order)
        });
        let read_backs = Arc::clone(&self.read_backs);
        let (turns, clock) = (self.turns.clone(), self.clock.clone());
        Box::pin(async move {
            let result = call.await;
            turns.ends(&place, clock.now().monotonic());
            let levels = match &result {
                Ok(report) => Some(&report.before),
                Err(why) => why.levels(),
            };
            if let Some(levels) = levels {
                read_backs.lock().unwrap().read(&place, levels);
            }
            result
        })
    }

    fn inspect(&self, place: WritePlace) -> Pending<'static, Result<Levels, NotSent>> {
        self.asks_anew(None);
        let name = place.to_string();
        self.begins(&name, None);
        let call = self.device.inspect(place);
        let read_backs = Arc::clone(&self.read_backs);
        let (turns, clock) = (self.turns.clone(), self.clock.clone());
        Box::pin(async move {
            let levels = call.await;
            turns.ends(&name, clock.now().monotonic());
            let levels = levels?;
            read_backs.lock().unwrap().read(&name, &levels);
            Ok(levels)
        })
    }
}
