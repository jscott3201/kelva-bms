//! Two devices on one driver, which counts the losses of each: what one loses is no matter of the other.
//!
//! The points 1 and 2 are on the first device, 3 and 4 on the second, and the odd ones have a claim. Every order
//! takes the driver a second, so a claim that is in doubt is seen before its slot is read.

use std::collections::BTreeSet;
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
    AskedEnd, Claim, ClaimState, CommandPath, CommandSettings, NodeCommands, Outcome, RequestKey,
    WriteRequest,
};
use kelva_points::point::Point;
use tokio::task::JoinHandle;
use tokio::time::sleep;

use crate::slow_disk::{Slots, request};
use crate::support::{Folder, SECOND, boot, id, setpoint, settings};

const APPLIED: ClaimState = ClaimState::Applied;
const IN_DOUBT: ClaimState = ClaimState::Unconfirmed;

/// Longer than the path needs to hear of a loss and to read every slot, and shorter than it leaves a claim alone.
const A_WHILE: Duration = Duration::from_secs(8);

fn device(number: u8) -> DeviceId {
    DeviceId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// The place of the point `number` on the device `on`.
fn place(number: u8, on: u8) -> WritePlace {
    WritePlace {
        device: device(on),
        identity: DeviceIdentity::Bacnet(1000 + u32::from(on)),
        address: PointAddress::present_value(2, number.into()),
    }
}

#[derive(Default)]
struct State {
    /// How often each device was lost.
    losses: [u64; 2],
    /// The devices for which somebody has asked that.
    counted: BTreeSet<DeviceId>,
    /// The devices that count as lost now.
    away: Vec<u8>,
    /// The device that is lost, and back, right after the path has asked whether it is there.
    is_lost_when_asked: Option<u8>,
    /// The device that the driver does not have.
    unknown: Option<u8>,
    /// Whether the point 1 is on the second device now.
    has_moved: bool,
    /// Whether a release gets no answer.
    keeps_all: bool,
    /// Whether the device of a write is lost, and back, right after it has the value.
    is_lost_by_a_write: bool,
    /// The places that were looked at, in order.
    looked_at: Vec<String>,
}

#[derive(Clone)]
struct Devices {
    slots: Slots,
    state: Arc<Mutex<State>>,
}

impl Devices {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// The driver has lost these devices and has them back, `times` in a row, and no look of the path was between.
    fn lose(&self, devices: &[u8], times: u64) {
        for device in devices {
            self.state().losses[usize::from(*device) - 1] += times;
        }
    }

    /// The places that were looked at since this was asked last, sorted.
    fn looked_at(&self) -> Vec<String> {
        let mut places = std::mem::take(&mut self.state().looked_at);
        places.sort();
        places
    }
}

impl WriteHalf for Devices {
    fn may_write(&self, of: DeviceId) -> Result<(), WriteBlocked> {
        let is_away = self.state().away.iter().any(|away| device(*away) == of);
        let mut state = self.state();
        let lost = state
            .is_lost_when_asked
            .take_if(|number| device(*number) == of);
        drop(state);
        self.lose(lost.as_slice(), 1);
        let lost = WriteBlocked::DeviceLost(DownReason::NoAnswer { missed: 3 });
        if is_away { Err(lost) } else { Ok(()) }
    }

    fn may_release(&self, _: &WritePlace) -> Result<(), WriteBlocked> {
        Ok(())
    }

    fn losses(&self, of: DeviceId) -> u64 {
        let mut state = self.state();
        state.counted.insert(of);
        let number = (1..=2).find(|number| device(*number) == of).unwrap();
        state.losses[usize::from(number) - 1]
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
        let on = 1 + u8::from(number > 2 || state.has_moved);
        if state.unknown == Some(on) {
            return Err(NotSent::NotCollected(point));
        }
        Ok(place(number, on))
    }

    fn place_named(&self, name: &str) -> Result<WritePlace, NotSent> {
        let unknown = self.state().unknown;
        let devices = (1..=2).filter(|on| Some(*on) != unknown);
        let mut places = devices.flat_map(|on| (1..=4).map(move |number| place(number, on)));
        let place = places.find(|place| place.to_string() == name);
        place.ok_or(NotSent::OtherDevice)
    }

    fn address_of(&self, _: DeviceId) -> Option<StationAddress> {
        Some(StationAddress::Ip("127.0.0.2:47808".parse().unwrap()))
    }

    fn as_sent(&self, point: PointId, value: &Value) -> Result<Value, NotSent> {
        self.slots.as_sent(point, value)
    }

    fn apply(&self, order: WriteOrder) -> Pending<'static, Result<Report, NotSent>> {
        if self.state().is_lost_by_a_write {
            let number = if order.place.device == device(1) {
                1
            } else {
                2
            };
            self.lose(&[number], 1);
        }
        self.slots.apply(order)
    }

    fn release(&self, order: ReleaseOrder) -> Pending<'static, Result<Report, NotSent>> {
        if self.state().keeps_all {
            return Box::pin(async { Err(NotSent::Unread(CallError::NoAnswer)) });
        }
        self.slots.release(order)
    }

    fn inspect(&self, place: WritePlace) -> Pending<'static, Result<Levels, NotSent>> {
        self.state().looked_at.push(place.to_string());
        self.slots.inspect(place)
    }
}

/// What outlives the node: its file, its clock and the devices.
struct Building {
    clock: SimulatedClock,
    folder: Folder,
    devices: Devices,
}

impl Building {
    fn new() -> Self {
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
    async fn with_claims() -> (Self, NodeCommands, JoinHandle<()>) {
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
    fn open(&self, points: &[u8]) -> (CommandPath, NodeCommands) {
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

    fn start(&self, points: &[u8]) -> (NodeCommands, JoinHandle<()>) {
        let (path, commands) = self.open(points);
        (commands, run(path))
    }

    async fn pass(&self, time: Duration) {
        let step = SECOND / 10;
        for _ in 0..time.as_millis() / step.as_millis() {
            self.clock.advance(step);
            sleep(step).await;
        }
    }

    async fn write(&self, commands: &NodeCommands, request: WriteRequest) -> Outcome {
        let answer = tokio::spawn(commands.write(request));
        while !answer.is_finished() {
            self.pass(SECOND / 10).await;
        }
        answer.await.unwrap().outcome
    }

    /// Lets time pass until the path looks at a slot, which takes the driver a second.
    async fn until_it_looks(&self) {
        for _ in 0..20 {
            if !self.devices.state().looked_at.is_empty() {
                return;
            }
            self.pass(SECOND / 10).await;
        }
        panic!("it never looks");
    }
}

fn run(path: CommandPath) -> JoinHandle<()> {
    tokio::spawn(async move {
        path.run().await;
    })
}

/// The claims that are not over, by their points.
fn claims(commands: &NodeCommands) -> Vec<Claim> {
    let mut claims = commands.open_claims();
    claims.sort_by_key(|claim| claim.point);
    claims
}

fn states(commands: &NodeCommands) -> Vec<ClaimState> {
    claims(commands).iter().map(|claim| claim.state).collect()
}

/// The places of the points of `devices`, sorted.
fn places_on(devices: &[u8]) -> Vec<String> {
    let points = [(1, 1), (2, 1), (3, 2), (4, 2)].into_iter();
    let points = points.filter(|(_, on)| devices.contains(on));
    points.map(|(at, on)| place(at, on).to_string()).collect()
}

/// A link that fails is a loss of both.
#[tokio::test(start_paused = true)]
async fn a_loss_puts_the_claims_on_its_device_alone_in_doubt_and_has_its_slots_read_again_once() {
    for (lost, times) in [(&[1][..], 1), (&[2], 1), (&[1, 2], 1), (&[1], 2), (&[2], 2)] {
        let case = format!("{lost:?} lost {times} times");
        let (building, commands, _path) = Building::with_claims().await;
        let before = claims(&commands);
        building.devices.lose(lost, times);
        building.until_it_looks().await;
        for ((claim, before), on) in claims(&commands).iter().zip(&before).zip([1, 2]) {
            if lost.contains(&on) {
                assert_eq!(claim.state, IN_DOUBT, "{case}");
            } else {
                assert_eq!(claim, before, "{case}");
            }
        }
        building.pass(A_WHILE).await;
        assert_eq!(building.devices.looked_at(), places_on(lost), "{case}");
        assert_eq!(states(&commands), [APPLIED, APPLIED], "{case}");
        // It was heard, and it is not heard again. The path looks at each claim every minute in any case.
        building.pass(A_WHILE).await;
        assert!(building.devices.looked_at().is_empty(), "{case}");
    }
}

#[tokio::test(start_paused = true)]
async fn while_one_device_is_away_the_other_is_written_to_and_nothing_there_is_read_again() {
    let (building, commands, _path) = Building::with_claims().await;
    building.devices.state().away.push(1);
    building.devices.lose(&[1], 1);
    building.pass(A_WHILE).await;
    assert_eq!(states(&commands), [IN_DOUBT, APPLIED]);
    let outcome = building
        .write(&commands, request(4, AskedEnd::Default))
        .await;
    assert_eq!(outcome, Outcome::Applied);
    assert_eq!(states(&commands), [IN_DOUBT, APPLIED, APPLIED]);
    assert!(building.devices.looked_at().is_empty());

    // It comes back with the slots that it had, and one more that nobody has a claim for.
    let (left, held) = (place(2, 1).to_string(), &building.devices.slots.held);
    held.lock().unwrap().insert(left, Value::Number(19.0));
    building.devices.state().away.clear();
    building.pass(A_WHILE).await;
    assert_eq!(building.devices.looked_at(), places_on(&[1]));
    assert_eq!(states(&commands), [APPLIED, APPLIED, APPLIED]);
    let orphans = commands.orphans().found;
    assert_eq!(orphans.len(), 1);
    assert_eq!(orphans[0].point, id(2));
}

/// The driver goes on while the path looks at one slot after the other.
#[tokio::test(start_paused = true)]
async fn a_loss_while_the_path_asks_about_the_devices_is_heard_by_every_slot_at_the_next_look() {
    for lost in [1, 2] {
        let (building, commands, _path) = Building::with_claims().await;
        building.devices.state().is_lost_when_asked = Some(lost);
        building.pass(2 * A_WHILE).await;
        assert_eq!(building.devices.state().is_lost_when_asked, None);
        assert_eq!(building.devices.looked_at(), places_on(&[lost]));
        assert_eq!(states(&commands), [APPLIED, APPLIED]);
    }
}

/// The counts are above zero by then. Every slot is read after a start in any case, so what shows that a loss this early
/// is heard by its count is that the path has asked for the counts when it opened.
#[tokio::test(start_paused = true)]
async fn a_path_that_opens_takes_the_counts_and_reads_every_slot_once_after_a_loss_before_its_first_look()
 {
    let (building, commands, path) = Building::with_claims().await;
    building.devices.lose(&[1, 2], 3);
    path.abort();
    assert!(path.await.unwrap_err().is_cancelled());
    drop(commands);
    building.devices.state().counted.clear();

    let (path, commands) = building.open(&[1, 2, 3, 4]);
    let counted = building.devices.state().counted.clone();
    assert_eq!(counted, BTreeSet::from([device(1), device(2)]));
    building.devices.lose(&[1], 1);
    let _path = run(path);
    building.pass(2 * A_WHILE).await;
    assert_eq!(building.devices.looked_at(), places_on(&[1, 2]));
    assert_eq!(states(&commands), [APPLIED, APPLIED]);
}

/// The settings name the first device no more.
#[tokio::test(start_paused = true)]
async fn a_claim_on_a_device_that_the_driver_does_not_have_stays_as_it_is_whatever_the_other_loses()
{
    let (building, commands, path) = Building::with_claims().await;
    path.abort();
    assert!(path.await.unwrap_err().is_cancelled());
    drop(commands);
    building.devices.state().unknown = Some(1);
    let (commands, _path) = building.start(&[3, 4]);
    building.pass(A_WHILE).await;
    let before = claims(&commands);
    assert_eq!(states(&commands), [IN_DOUBT, APPLIED]);
    building.devices.looked_at();
    building.devices.lose(&[2], 1);
    building.pass(A_WHILE).await;
    assert_eq!(building.devices.looked_at(), places_on(&[2]));
    assert_eq!(claims(&commands)[0], before[0]);
}

/// It was lost before, which is no matter of this path.
#[tokio::test(start_paused = true)]
async fn a_device_that_the_driver_has_only_later_is_read_once_and_each_loss_from_then_on_is_heard()
{
    let building = Building::new();
    building.devices.state().unknown = Some(1);
    building.devices.lose(&[1], 4);
    let (_commands, _path) = building.start(&[1, 2, 3, 4]);
    building.pass(A_WHILE).await;
    assert_eq!(building.devices.looked_at(), places_on(&[2]));
    building.devices.state().unknown = None;
    building.pass(2 * A_WHILE).await;
    assert_eq!(building.devices.looked_at(), places_on(&[1]));
    building.devices.lose(&[1], 1);
    building.pass(A_WHILE).await;
    assert_eq!(building.devices.looked_at(), places_on(&[1]));
}

/// The value of the earlier claim is on the first device, and its release is done by the write itself, which goes to the
/// second. No slot of that one was looked after before.
#[tokio::test(start_paused = true)]
async fn a_claim_hears_of_the_losses_of_its_device_from_its_write_on_also_when_its_point_has_moved()
{
    for is_lost in [false, true] {
        let building = Building::new();
        let (commands, _path) = building.start(&[1]);
        let first = request(1, AskedEnd::After(5 * SECOND));
        let outcome = building.write(&commands, first).await;
        assert_eq!(outcome, Outcome::Applied);
        building.devices.lose(&[2], 4);
        building.devices.state().has_moved = true;
        building.devices.state().keeps_all = true;
        building.pass(7 * SECOND).await;
        let ending = ClaimState::Ending {
            is_abandoned: false,
        };
        assert_eq!(states(&commands), [ending]);

        building.devices.state().keeps_all = false;
        building.devices.state().is_lost_by_a_write = is_lost;
        building.devices.looked_at();
        let second = WriteRequest {
            key: RequestKey::new("second").unwrap(),
            ..request(1, AskedEnd::Default)
        };
        let outcome = building.write(&commands, second).await;
        assert_eq!(outcome, Outcome::Applied);
        building.pass(A_WHILE).await;
        let expected: &[String] = if is_lost {
            &[place(1, 2).to_string()]
        } else {
            &[]
        };
        assert_eq!(building.devices.looked_at(), expected, "{is_lost}");
        assert_eq!(states(&commands), [APPLIED]);
    }
}
