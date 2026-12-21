//! What a write reads back, from the BACnet driver through the collector into the table, as any sample goes.

use std::time::{Duration, UNIX_EPOCH};

use bacnet_types::primitives::PropertyValue;
use kelva_base::clock::{MonotonicTime, SimulatedClock};
use kelva_base::id::{ClaimId, DeviceId, NetworkId, PointId};
use kelva_bench_device::{DeviceOptions, InMemoryLink, Point as Simulated, SimulatedDevice};
use kelva_drivers::bacnet::{DeviceSettings, Limits, NetworkSettings, start_on};
use kelva_drivers::contract::{
    self, DeviceUnit, Driver, PointAddress, PointSource, Report, StationAddress, Update, Updates,
    WriteOrder,
};
use kelva_points::collection::{Collector, Counts};
use kelva_points::point::{Accepts, Point, PointUnit, Scale, Unit};
use kelva_points::sample::{Value, Via};
use kelva_points::table::{Intake, LatestValues, PointState};
use kelva_points::text::FieldText;
use tokio::time::sleep;

const SECOND: Duration = Duration::from_secs(1);
const STEP: Duration = Duration::from_millis(50);
const SETPOINT: Simulated = Simulated::SupplyAirTemperatureSetpoint;

fn setpoint() -> PointId {
    PointId::mint(UNIX_EPOCH, [1; 10]).unwrap()
}

/// A node that collects the setpoint of the simulated device, and hands what its stream brings to the
/// collector only when a test says so.
struct Node {
    clock: SimulatedClock,
    latest: LatestValues,
    collector: Collector,
    driver: Driver,
    updates: Updates,
    device: SimulatedDevice,
}

impl Node {
    async fn start() -> Self {
        let clock = SimulatedClock::starting_at(UNIX_EPOCH + Duration::from_secs(1_800_000_000));
        let point = Point {
            id: setpoint(),
            name: FieldText::new("The setpoint of the simulated device"),
            accepts: Accepts::Number {
                unit: Some(PointUnit {
                    unit: Unit::DegreesCelsius,
                    scale: Scale::Absolute,
                }),
                range: Some(-40.0..=80.0),
            },
            stale_after: 15 * SECOND,
            enabled: true,
        };
        let intake = Intake::new([point], clock.clock(), 1).unwrap();
        let latest = intake.latest_values();
        let device_id = DeviceId::mint(UNIX_EPOCH, [1; 10]).unwrap();
        let settings = NetworkSettings {
            network: NetworkId::mint(UNIX_EPOCH, [1; 10]).unwrap(),
            device: DeviceSettings {
                id: device_id,
                instance: DeviceOptions::default().instance,
                address: StationAddress::Mac(InMemoryLink::DEVICE_MAC.to_vec()),
            },
            limits: Limits::default(),
        };
        let link = InMemoryLink::new();
        let port = link.clone();
        let driver = start_on(settings, clock.clock(), move || Ok(port.node_port())).unwrap();
        let device = SimulatedDevice::start_on(&link, DeviceOptions::default())
            .await
            .unwrap();
        let object = SETPOINT.object();
        let object_type = u16::try_from(object.object_type().to_raw()).unwrap();
        let source = PointSource {
            point: setpoint(),
            device: device_id,
            address: PointAddress::present_value(object_type, object.instance_number()),
        };
        let updates = driver.read.watch(vec![source]).unwrap();
        let mut node = Self {
            clock,
            latest,
            collector: Collector::new(intake),
            driver,
            updates,
            device,
        };
        node.pass(SECOND).await;
        let first = node.next().await;
        node.collector.take(first);
        node
    }

    /// Lets `time` pass on both clocks.
    async fn pass(&self, time: Duration) {
        let mut left = time;
        while !left.is_zero() {
            let step = left.min(STEP);
            self.clock.advance(step);
            sleep(step).await;
            left -= step;
        }
    }

    /// The update that the stream holds now.
    async fn next(&mut self) -> Update {
        tokio::time::timeout(Duration::ZERO, self.updates.next())
            .await
            .unwrap()
            .unwrap()
    }

    /// Writes `value` at priority 8 over what the node wrote there before, while time passes.
    async fn write(&self, value: f64, ours: Option<f64>) -> Report {
        let write = &self.driver.write;
        let order = WriteOrder {
            claim: ClaimId::mint(UNIX_EPOCH, [1; 10]).unwrap(),
            point: setpoint(),
            place: write.place_of(setpoint()).unwrap(),
            value: contract::Value::Number(value),
            unit: Some(DeviceUnit::Bacnet(62)),
            level: Some(8),
            ours: ours.into_iter().map(contract::Value::Number).collect(),
            deadline: self.now().saturating_add(60 * SECOND),
        };
        let applied = tokio::spawn(write.apply(order));
        while !applied.is_finished() {
            self.pass(STEP).await;
        }
        applied.await.unwrap().unwrap()
    }

    fn now(&self) -> MonotonicTime {
        self.clock.clock().now().monotonic()
    }

    fn value(&self) -> (f64, Via) {
        let reading = self.latest.read(setpoint()).unwrap();
        let via = reading.arrival().unwrap().via;
        match reading.state() {
            PointState::Ok {
                value: Value::Number(number),
                ..
            } => (*number, via),
            other => panic!("{other:?}"),
        }
    }

    fn counts(&self) -> Counts {
        self.collector.counts()
    }
}

fn is_read_back(update: &Update) -> bool {
    matches!(update, Update::Sample(sample) if sample.via == contract::Via::CheckRead)
}

#[tokio::test(start_paused = true)]
async fn a_write_shows_its_value_in_the_table_before_the_next_poll() {
    let mut node = Node::start().await;
    let (before, via) = node.value();
    assert_eq!(via, Via::FirstRead);
    let report = node.write(21.0, None).await;
    assert_eq!(report.answer, contract::WriteAnswer::Accepted);
    assert_ne!(before, 21.0);
    let read_back = node.next().await;
    assert!(is_read_back(&read_back), "{read_back:?}");
    node.collector.take(read_back);
    assert_eq!(node.value(), (21.0, Via::CheckRead));
    assert_eq!(node.counts().samples, 2);
    assert_eq!(node.counts().outdated, 0);
}

#[tokio::test(start_paused = true)]
async fn a_read_back_that_comes_after_a_newer_sample_was_taken_is_refused_and_counted() {
    let mut node = Node::start().await;
    let report = node.write(22.0, None).await;
    assert_eq!(report.answer, contract::WriteAnswer::Accepted);
    // It waits somewhere on its way to the table.
    let late = node.next().await;
    assert!(is_read_back(&late), "{late:?}");

    // Meanwhile a stronger slot takes over, and the next poll brings that value to the table first.
    node.device
        .write_slot(SETPOINT, 7, PropertyValue::Real(19.0))
        .await
        .unwrap();
    node.pass(5 * SECOND).await;
    let poll = node.next().await;
    let Update::Sample(sample) = &poll else {
        panic!("{poll:?}");
    };
    assert_eq!(sample.via, contract::Via::Poll);
    node.collector.take(poll);
    assert_eq!(node.value(), (19.0, Via::Poll));

    // What is known of the point does not go back in time.
    node.collector.take(late);
    assert_eq!(node.value(), (19.0, Via::Poll));
    let counts = node.counts();
    assert_eq!((counts.samples, counts.outdated), (2, 1));
}
