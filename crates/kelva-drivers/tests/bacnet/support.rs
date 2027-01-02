//! A driver and a simulated device on one in-memory link, and time that moves for both clocks.

use std::future::pending;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bacnet_encoding::apdu::{Apdu, UnconfirmedRequest, decode_apdu, encode_apdu};
use bacnet_encoding::npdu::{Npdu, NpduAddress, decode_npdu, encode_npdu};
use bacnet_services::who_is::IAmRequest;
use bacnet_services::write_property::WritePropertyRequest;
use bacnet_transport::port::{ReceivedNpdu, TransportPort};
use bacnet_types::data_link::DataLink;
use bacnet_types::enums::{
    ConfirmedServiceChoice, ObjectType, Segmentation, UnconfirmedServiceChoice,
};
use bacnet_types::error::Error;
use bacnet_types::primitives::ObjectIdentifier;
use bytes::{Bytes, BytesMut};
use kelva_base::clock::{Moment, SimulatedClock};
use kelva_base::id::{DeviceId, NetworkId, PersonId, PointId};
use kelva_base::supervision::{Heartbeat, Pulse};
use kelva_bench_device::{DeviceOptions, InMemoryLink, NodePort, Point, SimulatedDevice};
use kelva_drivers::bacnet::{DeviceSettings, Limits, NetworkSettings, start_on};
use kelva_drivers::contract::{
    Asker, Cause, Covers, DeviceHealth, DiagnoseHalf, Down, Driver, DriverTask, Exchange,
    PointAddress, PointSource, Principal, ReadHalf, Sample, StationAddress, Update, Updates, Value,
    WriteHalf,
};
use tokio::sync::mpsc;
use tokio::time::{sleep, timeout};

/// Both clocks move in steps of this length, so they are never further apart.
pub const STEP: Duration = Duration::from_millis(50);

/// The poll interval of every network here, unless a test sets another.
pub const POLL: Duration = Duration::from_secs(5);

pub const SECOND: Duration = Duration::from_secs(1);

pub const INSTANCE: u32 = 1001;

/// An ordinary date for a clock to start at.
fn start() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

pub fn point(number: u8) -> PointId {
    PointId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

pub fn device_id() -> DeviceId {
    DeviceId::mint(UNIX_EPOCH, [1; 10]).unwrap()
}

pub fn person() -> Cause {
    let id = PersonId::mint(UNIX_EPOCH, [1; 10]).unwrap();
    Cause::Diagnose {
        principal: Principal::Person(id),
    }
}

pub fn address_of(object: ObjectIdentifier) -> PointAddress {
    let object_type = u16::try_from(object.object_type().to_raw()).unwrap();
    PointAddress::present_value(object_type, object.instance_number())
}

/// The point with the id of this number, at the present value of `object`.
pub fn source(number: u8, object: ObjectIdentifier) -> PointSource {
    PointSource {
        point: point(number),
        device: device_id(),
        address: address_of(object),
    }
}

/// The temperature, the freezestat and the fan status, as the points 1, 2 and 3.
pub const READ: [Point; 3] = [
    Point::SupplyAirTemperature,
    Point::Freezestat,
    Point::SupplyFanStatus,
];

pub fn sources(points: &[Point]) -> Vec<PointSource> {
    let numbered = points.iter().zip(1..);
    numbered
        .map(|(point, number)| source(number, point.object()))
        .collect()
}

pub fn input(number: u8) -> ObjectIdentifier {
    ObjectIdentifier::new(ObjectType::ANALOG_INPUT, number.into()).unwrap()
}

/// The analog inputs 1 to `last` as the points of the same numbers. The device has only the first
/// and says so of each of the others, which is an answer too.
pub fn inputs(last: u8) -> Vec<PointSource> {
    (1..=last)
        .map(|number| source(number, input(number)))
        .collect()
}

/// What a device announces of itself, as anyone can send it. `behind` is its address on another network,
/// if it is behind a router.
pub fn i_am(instance: u32, max_apdu_length: u32, behind: Option<NpduAddress>) -> Bytes {
    let announced = IAmRequest {
        object_identifier: ObjectIdentifier::new(ObjectType::DEVICE, instance).unwrap(),
        max_apdu_length,
        segmentation_supported: Segmentation::SEGMENTED_BOTH,
        vendor_id: 999,
    };
    let (mut service_request, mut payload, mut frame) =
        (BytesMut::new(), BytesMut::new(), BytesMut::new());
    announced.encode(&mut service_request);
    let request = Apdu::UnconfirmedRequest(UnconfirmedRequest {
        service_choice: UnconfirmedServiceChoice::I_AM,
        service_request: service_request.freeze(),
    });
    encode_apdu(&mut payload, &request).unwrap();
    let npdu = Npdu {
        source: behind,
        payload: payload.freeze(),
        ..Npdu::default()
    };
    encode_npdu(&mut frame, &npdu).unwrap();
    frame.freeze()
}

/// What a frame asks for, or `None` when it asks for nothing: the number of the service, and the request.
pub fn confirmed(frame: Bytes) -> Option<(ConfirmedServiceChoice, Bytes)> {
    let frame = decode_npdu(frame).unwrap();
    if frame.is_network_message() {
        return None;
    }
    match decode_apdu(frame.payload).unwrap() {
        Apdu::ConfirmedRequest(request) => Some((request.service_choice, request.service_request)),
        _ => None,
    }
}

/// Every request that the node sent so far and that could change something, in order. One that is not a
/// plain write of one property fails the test.
pub fn written(link: &InMemoryLink) -> Vec<WritePropertyRequest> {
    let reads = [
        ConfirmedServiceChoice::READ_PROPERTY,
        ConfirmedServiceChoice::READ_PROPERTY_MULTIPLE,
    ];
    let requests = link.sent_by_node().into_iter().filter_map(confirmed);
    requests
        .filter(|(service, _)| !reads.contains(service))
        .map(|(service, request)| {
            assert_eq!(service, ConfirmedServiceChoice::WRITE_PROPERTY);
            WritePropertyRequest::decode(&request).unwrap()
        })
        .collect()
}

pub fn settings(limits: Limits) -> NetworkSettings {
    NetworkSettings {
        network: NetworkId::mint(UNIX_EPOCH, [1; 10]).unwrap(),
        device: DeviceSettings {
            id: device_id(),
            instance: INSTANCE,
            address: StationAddress::Mac(InMemoryLink::DEVICE_MAC.to_vec()),
        },
        limits,
    }
}

/// How the node's port closes.
#[derive(Default)]
pub struct Closing {
    /// How long it takes. The port is open meanwhile.
    pub takes: Mutex<Duration>,
    /// How often it began.
    pub begun: AtomicU32,
    /// While it is set, the stack's client panics when it asks the port whether somebody closed it.
    pub panics_when_asked: AtomicBool,
}

/// A driver on an in-memory link, with the parts a test steers.
pub struct Bench {
    pub link: InMemoryLink,
    pub clock: SimulatedClock,
    pub read: Arc<dyn ReadHalf>,
    pub write: Box<dyn WriteHalf>,
    pub diagnose: Arc<dyn DiagnoseHalf>,
    pub task: DriverTask,
    /// Where a look sees whether the task of the network goes on.
    pub pulse: Pulse,
    /// While it is set, the driver panics when it sends.
    pub defect: Arc<AtomicBool>,
    /// Set once the driver has closed its port and waited for it.
    pub closed: Arc<AtomicBool>,
    /// How long the port takes to open.
    pub opening: Arc<Mutex<Duration>>,
    pub closing: Arc<Closing>,
    /// While it is set, no broadcast gets out and none fails.
    pub stuck: Arc<AtomicBool>,
    /// While it is set, a request that writes is lost on the way to the device.
    pub loses_writes: Arc<AtomicBool>,
    /// While it is set, the link takes no request that writes, and every other one.
    pub refuses_writes: Arc<AtomicBool>,
    /// While it is set, the device keeps whole numbers only: every number that is written to it is rounded.
    pub rounds_writes: Arc<AtomicBool>,
}

impl Bench {
    /// A driver that just started, on a link without a device.
    pub fn new(limits: Limits) -> Self {
        Self::on(InMemoryLink::new(), limits)
    }

    pub fn on(link: InMemoryLink, limits: Limits) -> Self {
        let clock = SimulatedClock::starting_at(start());
        let heartbeat = Heartbeat::default();
        let pulse = heartbeat.pulse();
        let defect = Arc::new(AtomicBool::new(false));
        let closed = Arc::new(AtomicBool::new(false));
        let opening = Arc::default();
        let closing = Arc::default();
        let stuck = Arc::new(AtomicBool::new(false));
        let loses_writes = Arc::new(AtomicBool::new(false));
        let refuses_writes = Arc::new(AtomicBool::new(false));
        let rounds_writes = Arc::new(AtomicBool::new(false));
        let (port, trap, end) = (link.clone(), Arc::clone(&defect), Arc::clone(&closed));
        let (opens, is_stuck) = (Arc::clone(&opening), Arc::clone(&stuck));
        let closes = Arc::clone(&closing);
        let loses = Arc::clone(&loses_writes);
        let refuses = Arc::clone(&refuses_writes);
        let rounds = Arc::clone(&rounds_writes);
        let Driver {
            read,
            write,
            diagnose,
            task,
        } = start_on(settings(limits), clock.clock(), heartbeat, move || {
            Ok(Trapped {
                port: port.node_port(),
                trap: Arc::clone(&trap),
                closed: Arc::clone(&end),
                opening: Arc::clone(&opens),
                closing: Arc::clone(&closes),
                stuck: Arc::clone(&is_stuck),
                loses_writes: Arc::clone(&loses),
                refuses_writes: Arc::clone(&refuses),
                rounds_writes: Arc::clone(&rounds),
            })
        })
        .unwrap();
        Self {
            link,
            clock,
            read,
            write,
            diagnose,
            task,
            pulse,
            defect,
            closed,
            opening,
            closing,
            stuck,
            loses_writes,
            refuses_writes,
            rounds_writes,
        }
    }

    /// The same with the configured device running, and nothing watched yet.
    pub async fn with_device() -> (Self, SimulatedDevice) {
        Self::with_limits(Limits::default()).await
    }

    pub async fn with_limits(limits: Limits) -> (Self, SimulatedDevice) {
        let bench = Self::new(limits);
        let device = bench.start_device(INSTANCE).await;
        (bench, device)
    }

    /// Starts a device at the configured address, in the place of the one there.
    pub async fn start_device(&self, instance: u32) -> SimulatedDevice {
        let options = DeviceOptions {
            instance,
            clock: None,
        };
        SimulatedDevice::start_on(&self.link, options)
            .await
            .unwrap()
    }

    pub fn now(&self) -> Moment {
        self.clock.clock().now()
    }

    /// Lets `time` pass on both clocks, a step at a time.
    pub async fn pass(&self, time: Duration) {
        let mut left = time;
        while !left.is_zero() {
            let step = left.min(STEP);
            self.clock.advance(step);
            sleep(step).await;
            left -= step;
        }
    }

    /// Lets enough time pass for an answer, and none for the next regular read.
    pub async fn settle(&self) {
        self.pass(2 * STEP).await;
    }

    pub fn watch(&self, points: &[Point]) -> Updates {
        self.read.watch(sources(points)).unwrap()
    }

    pub fn device(&self) -> DeviceHealth {
        self.read.health().devices.remove(0)
    }

    /// The record of every call that the log holds, the oldest first.
    pub fn exchanges(&self) -> Vec<Arc<Exchange>> {
        calls_in(&*self.diagnose)
    }

    /// The record of every request that the log holds, the oldest first, with who made it.
    pub fn requests(&self) -> Vec<(Asker, Arc<Exchange>)> {
        let records = self.diagnose.exchanges(None, usize::MAX).records;
        let of_a_request = |one: Arc<Exchange>| match one.covers {
            Covers::Request { by } => Some((by, one)),
            Covers::Call { .. } => None,
        };
        records.into_iter().filter_map(of_a_request).collect()
    }

    /// Whether this moment is no more than a step and a half before now.
    pub fn is_fresh(&self, moment: Moment) -> bool {
        let age = self
            .now()
            .monotonic()
            .checked_duration_since(moment.monotonic())
            .unwrap();
        age <= 2 * STEP
    }
}

/// The record of every call that the log holds, the oldest first.
pub fn calls_in(log: &dyn DiagnoseHalf) -> Vec<Arc<Exchange>> {
    let is_call = |one: &Arc<Exchange>| matches!(one.covers, Covers::Call { .. });
    let records = log.exchanges(None, usize::MAX).records;
    records.into_iter().filter(is_call).collect()
}

/// Every update that waits in the stream now.
pub async fn waiting(updates: &mut Updates) -> Vec<Update> {
    let mut found = Vec::new();
    while let Ok(Some(update)) = timeout(Duration::ZERO, updates.next()).await {
        found.push(update);
    }
    found
}

/// Every sample that waits in the stream now. Anything else there fails the test.
pub async fn samples(updates: &mut Updates) -> Vec<Sample> {
    let only_samples = |update| match update {
        Update::Sample(sample) => sample,
        Update::Down(down) => panic!("{down:?}"),
    };
    let found = waiting(updates).await;
    found.into_iter().map(only_samples).collect()
}

/// Every down mark that waits in the stream now. Anything else there fails the test.
pub async fn downs(updates: &mut Updates) -> Vec<Down> {
    let only_downs = |update| match update {
        Update::Down(down) => down,
        Update::Sample(sample) => panic!("{sample:?}"),
    };
    let found = waiting(updates).await;
    found.into_iter().map(only_downs).collect()
}

pub fn values(samples: &[Sample]) -> Vec<Value> {
    let value = |sample: &Sample| sample.value.clone().unwrap();
    samples.iter().map(value).collect()
}

/// The frame with its number rounded, if it writes one. A device that keeps whole numbers only does the same
/// when the frame arrives.
fn with_a_whole_number(npdu: &[u8]) -> Option<Vec<u8>> {
    let (service, request) = confirmed(Bytes::copy_from_slice(npdu))?;
    if service != ConfirmedServiceChoice::WRITE_PROPERTY {
        return None;
    }
    let value = WritePropertyRequest::decode(&request)
        .unwrap()
        .property_value;
    // The tag of a number of four octets.
    let [0x44, number @ ..] = value.as_slice() else {
        return None;
    };
    let number = f32::from_be_bytes(number.try_into().unwrap()).round();
    let at = npdu.windows(value.len()).position(|part| part == value);
    let mut npdu = npdu.to_vec();
    npdu[at.unwrap() + 1..][..4].copy_from_slice(&number.to_be_bytes());
    Some(npdu)
}

/// The node's port with a defect to set off: it panics in the task that sends.
pub struct Trapped {
    port: NodePort,
    trap: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    opening: Arc<Mutex<Duration>>,
    closing: Arc<Closing>,
    stuck: Arc<AtomicBool>,
    loses_writes: Arc<AtomicBool>,
    refuses_writes: Arc<AtomicBool>,
    rounds_writes: Arc<AtomicBool>,
}

impl Trapped {
    fn check(&self) {
        assert!(
            !self.trap.load(Ordering::Relaxed),
            "a defect\nin the driver"
        );
    }
}

impl TransportPort for Trapped {
    async fn start(&mut self) -> Result<mpsc::Receiver<ReceivedNpdu>, Error> {
        let takes = *self.opening.lock().unwrap();
        sleep(takes).await;
        self.port.start().await
    }

    async fn stop(&self) -> Result<(), Error> {
        self.closing.begun.fetch_add(1, Ordering::Relaxed);
        let takes = *self.closing.takes.lock().unwrap();
        sleep(takes).await;
        let stopped = self.port.stop().await;
        self.closed.store(true, Ordering::Relaxed);
        stopped
    }

    fn abort(&self) {
        self.port.abort();
    }

    fn closed_on_purpose(&self) -> bool {
        let panics = self.closing.panics_when_asked.load(Ordering::Relaxed);
        assert!(!panics, "a defect of the port");
        self.port.closed_on_purpose()
    }

    async fn send_unicast(&self, npdu: &[u8], mac: &[u8]) -> Result<(), Error> {
        self.check();
        let writes = confirmed(Bytes::copy_from_slice(npdu))
            .is_some_and(|(service, _)| service == ConfirmedServiceChoice::WRITE_PROPERTY);
        if writes && self.refuses_writes.load(Ordering::Relaxed) {
            return Err(Error::Transport(io::Error::other("not now")));
        }
        if writes && self.loses_writes.load(Ordering::Relaxed) {
            return Ok(());
        }
        let rounded = self.rounds_writes.load(Ordering::Relaxed);
        let rounded = rounded.then(|| with_a_whole_number(npdu)).flatten();
        let npdu = rounded.as_deref().unwrap_or(npdu);
        self.port.send_unicast(npdu, mac).await
    }

    async fn send_broadcast(&self, npdu: &[u8]) -> Result<(), Error> {
        self.check();
        if self.stuck.load(Ordering::Relaxed) {
            pending::<()>().await;
        }
        self.port.send_broadcast(npdu).await
    }

    fn data_link(&self) -> Option<DataLink> {
        self.port.data_link()
    }

    fn local_mac(&self) -> &[u8] {
        self.port.local_mac()
    }

    fn local_receive_apdu_capacity(&self) -> u16 {
        self.port.local_receive_apdu_capacity()
    }
}
