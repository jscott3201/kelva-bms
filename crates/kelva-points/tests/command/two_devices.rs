//! A made-up driver with two devices, which counts the losses of each, and a node on it.
//!
//! At the beginning the points 1 and 2 are on the first device and 3 and 4 on the second, each at the object with its
//! number. Every order takes the driver a second, so a claim that is in doubt is seen before its slot is read.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::SimulatedClock;
use kelva_base::id::{DeviceId, PointId};
use kelva_base::store::Store;
use kelva_base::supervision::{Calls, Heartbeat};
use kelva_drivers::contract::{
    CallError, DeviceIdentity, DownReason, Levels, NotSent, Pending, PointAddress, ReleaseOrder,
    Report, StationAddress, Value, WriteBlocked, WriteHalf, WriteOrder, WritePlace,
};
use kelva_points::command::{
    AskedEnd, Claim, ClaimState, CommandPath, CommandSettings, NodeCommands, Outcome, WriteRequest,
};
use kelva_points::point::Point;
use tokio::task::JoinHandle;
use tokio::time::sleep;

use crate::slow_disk::{Slots, request};
use crate::support::{Folder, SECOND, boot, id, setpoint, settings};

pub const APPLIED: ClaimState = ClaimState::Applied;
pub const IN_DOUBT: ClaimState = ClaimState::Unconfirmed;

/// Longer than the path needs to hear of a loss and to read every slot, and shorter than it leaves a claim alone.
pub const A_WHILE: Duration = Duration::from_secs(8);

pub fn device(number: u8) -> DeviceId {
    DeviceId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// The place of the object `number` on the device `on`, by the name that this one has at the beginning.
pub fn place(number: u8, on: u8) -> WritePlace {
    WritePlace {
        device: device(on),
        identity: DeviceIdentity::Bacnet(1000 + u32::from(on)),
        address: PointAddress::present_value(2, number.into()),
    }
}

/// The calls of the path at which something can happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    /// Whether the device may be written to, which the path also asks at each look for losses.
    MayWrite(u8),
    /// What value the device is given. An order has its place by then, and the look for its losses comes later.
    AsSent,
    Apply,
    Release,
    Inspect,
}

type Event = Box<dyn FnOnce(&mut State) + Send>;

#[derive(Default)]
pub struct State {
    /// How often each device was lost.
    losses: [u64; 2],
    /// The devices for which somebody has asked that.
    pub counted: BTreeSet<DeviceId>,
    /// The devices that count as lost now.
    pub away: Vec<u8>,
    /// The device that the driver does not have.
    pub unknown: Option<u8>,
    /// The points that are not where they were at the beginning, each with its object and its device.
    pub moved: BTreeMap<u8, (u8, u8)>,
    /// Whether each device has the name of the other.
    pub are_swapped: bool,
    /// Whether a release gets no answer.
    pub keeps_all: bool,
    /// Whether a device adds a half to each number that it is given, and the read right after the write gets lost.
    pub rounds_unseen: bool,
    /// What happens at the next calls of these kinds, in this order.
    script: VecDeque<(Call, Event)>,
    /// The places that were looked at, in order, by the names of the beginning.
    looked_at: Vec<String>,
}

impl State {
    /// The driver has lost the device and has it back, `times` in a row, and no look of the path was between.
    pub fn lose(&mut self, device: u8, times: u64) {
        self.losses[usize::from(device) - 1] += times;
    }

    /// The place of an object by the name that its device has now.
    fn named(&self, (number, on): (u8, u8)) -> WritePlace {
        let name = if self.are_swapped { 3 - on } else { on };
        WritePlace {
            device: device(on),
            ..place(number, name)
        }
    }
}

#[derive(Clone)]
pub struct Devices {
    pub slots: Slots,
    state: Arc<Mutex<State>>,
}

impl Devices {
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// `event` happens at the next `call`, after all that was said before.
    pub fn then(&self, call: Call, event: impl FnOnce(&mut State) + Send + 'static) {
        self.state().script.push_back((call, Box::new(event)));
    }

    /// Whether everything has happened.
    pub fn is_through(&self) -> bool {
        self.state().script.is_empty()
    }

    /// Puts `value` into a slot, as another system does.
    pub fn put(&self, place: &WritePlace, value: f64) {
        let mut held = self.slots.held.lock().unwrap();
        held.insert(place.to_string(), Value::Number(value));
    }

    /// The places that were looked at since this was asked last, sorted.
    pub fn looked_at(&self) -> Vec<String> {
        let mut places = std::mem::take(&mut self.state().looked_at);
        places.sort();
        places
    }

    fn at(&self, call: Call) {
        let mut state = self.state();
        if state.script.front().is_some_and(|(next, _)| *next == call) {
            let (_, event) = state.script.pop_front().unwrap();
            event(&mut state);
        }
    }

    /// The same place by the name that its device had at the beginning. The slots stay with the device.
    fn in_slots(place: WritePlace) -> WritePlace {
        let on = number_of(place.device);
        WritePlace {
            identity: self::place(1, on).identity,
            ..place
        }
    }
}

fn number_of(of: DeviceId) -> u8 {
    (1..=2).find(|number| device(*number) == of).unwrap()
}

impl WriteHalf for Devices {
    fn may_write(&self, of: DeviceId) -> Result<(), WriteBlocked> {
        let number = number_of(of);
        let is_away = self.state().away.contains(&number);
        self.at(Call::MayWrite(number));
        let lost = WriteBlocked::DeviceLost(DownReason::NoAnswer { missed: 3 });
        if is_away { Err(lost) } else { Ok(()) }
    }

    fn may_release(&self, _: &WritePlace) -> Result<(), WriteBlocked> {
        Ok(())
    }

    fn losses(&self, of: DeviceId) -> u64 {
        let mut state = self.state();
        state.counted.insert(of);
        state.losses[usize::from(number_of(of)) - 1]
    }

    fn in_flight(&self) -> Duration {
        self.slots.in_flight()
    }

    fn calls(&self) -> Calls {
        self.slots.calls()
    }

    fn place_of(&self, point: PointId) -> Result<WritePlace, NotSent> {
        let number = (1..=4).find(|number| id(*number) == point).unwrap();
        let state = self.state();
        let at_first = (number, if number > 2 { 2 } else { 1 });
        let at = state.moved.get(&number).copied().unwrap_or(at_first);
        if state.unknown == Some(at.1) {
            return Err(NotSent::NotCollected(point));
        }
        Ok(state.named(at))
    }

    fn place_named(&self, name: &str) -> Result<WritePlace, NotSent> {
        let state = self.state();
        let devices = (1..=2).filter(|on| Some(*on) != state.unknown);
        let places = devices.flat_map(|on| (1..=4).map(move |number| (number, on)));
        let mut places = places.map(|at| state.named(at));
        let place = places.find(|place| place.to_string() == name);
        place.ok_or(NotSent::OtherDevice)
    }

    fn address_of(&self, _: DeviceId) -> Option<StationAddress> {
        Some(StationAddress::Ip("127.0.0.2:47808".parse().unwrap()))
    }

    fn as_sent(&self, point: PointId, value: &Value) -> Result<Value, NotSent> {
        self.at(Call::AsSent);
        self.slots.as_sent(point, value)
    }

    fn apply(&self, order: WriteOrder) -> Pending<'static, Result<Report, NotSent>> {
        self.at(Call::Apply);
        let place = Self::in_slots(order.place);
        let rounds_unseen = self.state().rounds_unseen;
        let value = match order.value {
            Value::Number(number) if rounds_unseen => Value::Number(number + 0.5),
            value => value,
        };
        let report = self.slots.apply(WriteOrder {
            place,
            value,
            ..order
        });
        Box::pin(async move {
            let mut report = report.await?;
            if rounds_unseen {
                report.after = Err(CallError::NoAnswer);
            }
            Ok(report)
        })
    }

    fn release(&self, order: ReleaseOrder) -> Pending<'static, Result<Report, NotSent>> {
        self.at(Call::Release);
        if self.state().keeps_all {
            return Box::pin(async { Err(NotSent::Unread(CallError::NoAnswer)) });
        }
        let place = Self::in_slots(order.place);
        self.slots.release(ReleaseOrder { place, ..order })
    }

    fn inspect(&self, place: WritePlace) -> Pending<'static, Result<Levels, NotSent>> {
        self.at(Call::Inspect);
        let place = Self::in_slots(place);
        self.state().looked_at.push(place.to_string());
        self.slots.inspect(place)
    }
}

/// What outlives the node: its file, its clock and the devices.
pub struct Building {
    clock: SimulatedClock,
    folder: Folder,
    pub devices: Devices,
}

impl Building {
    pub fn new() -> Self {
        let clock = SimulatedClock::starting_at(UNIX_EPOCH + Duration::from_secs(1_800_000_000));
        let mut slots = Slots::slow(SECOND, 2 * SECOND);
        slots.clock = Some(clock.clock());
        let state = Arc::default();
        Self {
            clock,
            folder: Folder::new(),
            devices: Devices { slots, state },
        }
    }

    /// The building with a node in which a claim on the point 1 and one on the point 3 are in force.
    pub async fn with_claims() -> (Self, NodeCommands, JoinHandle<()>) {
        let building = Self::new();
        let (commands, path) = building.start(&[1, 2, 3, 4]);
        for number in [1, 3] {
            let outcome = building
                .write(&commands, request(number, AskedEnd::Default))
                .await;
            assert_eq!(outcome, Outcome::Applied);
        }
        building.pass(A_WHILE).await;
        assert_eq!(states(&commands), [APPLIED, APPLIED]);
        building.devices.looked_at();
        (building, commands, path)
    }

    /// The path of a node that may write to `points`, before it has looked at anything.
    pub fn open(&self, points: &[u8]) -> (CommandPath, NodeCommands) {
        let store = Store::open(&self.folder.file()).unwrap();
        let points = points.iter().map(|number| Point {
            id: id(*number),
            ..setpoint()
        });
        let settings = CommandSettings {
            allowed: points.collect(),
            ..settings(boot("first", false))
        };
        let (devices, clock) = (Box::new(self.devices.clone()), self.clock.clock());
        CommandPath::open(settings, devices, &store, clock, Heartbeat::default()).unwrap()
    }

    pub fn start(&self, points: &[u8]) -> (NodeCommands, JoinHandle<()>) {
        let (path, commands) = self.open(points);
        (commands, run(path))
    }

    pub async fn pass(&self, time: Duration) {
        let step = SECOND / 10;
        for _ in 0..time.as_millis() / step.as_millis() {
            self.clock.advance(step);
            sleep(step).await;
        }
    }

    pub async fn write(&self, commands: &NodeCommands, request: WriteRequest) -> Outcome {
        self.answer(commands.write(request)).await.outcome
    }

    /// Lets time pass until there is an `answer`, which is as the path gave it.
    pub async fn answer<T: Send + 'static>(
        &self,
        answer: impl Future<Output = T> + Send + 'static,
    ) -> T {
        let answer = tokio::spawn(answer);
        while !answer.is_finished() {
            self.pass(SECOND / 10).await;
        }
        answer.await.unwrap()
    }

    /// Lets time pass until the path looks at a slot, which takes the driver a second.
    pub async fn until_it_looks(&self) {
        for _ in 0..20 {
            if !self.devices.state().looked_at.is_empty() {
                return;
            }
            self.pass(SECOND / 10).await;
        }
        panic!("it never looks");
    }
}

pub fn run(path: CommandPath) -> JoinHandle<()> {
    tokio::spawn(async move {
        path.run().await;
    })
}

/// The claims that are not over, by their points.
pub fn claims(commands: &NodeCommands) -> Vec<Claim> {
    let mut claims = commands.open_claims();
    claims.sort_by_key(|claim| claim.point);
    claims
}

pub fn states(commands: &NodeCommands) -> Vec<ClaimState> {
    claims(commands).iter().map(|claim| claim.state).collect()
}
