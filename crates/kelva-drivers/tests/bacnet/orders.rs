//! Orders to write the setpoint of the simulated device, and to release it.

use std::time::{Duration, UNIX_EPOCH};

use bacnet_types::primitives::PropertyValue;
use kelva_base::id::ClaimId;
use kelva_bench_device::{Point, SimulatedDevice};
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    DeviceUnit, Pending, ReleaseOrder, Updates, Value, WriteOrder, WritePlace,
};

use crate::support::{Bench, SECOND, confirmed, point};

pub const SETPOINT: Point = Point::SupplyAirTemperatureSetpoint;
pub const CELSIUS: DeviceUnit = DeviceUnit::Bacnet(62);

/// A bench that collects the setpoint as point 1, the fan command as point 2 and the temperature as point
/// 3, each read once.
pub async fn collecting() -> (Bench, SimulatedDevice, Updates) {
    collecting_with(Limits::default()).await
}

/// The same with these limits of the driver.
pub async fn collecting_with(limits: Limits) -> (Bench, SimulatedDevice, Updates) {
    let (bench, device) = Bench::with_limits(limits).await;
    let points = [
        SETPOINT,
        Point::SupplyFanCommand,
        Point::SupplyAirTemperature,
    ];
    let updates = bench.watch(&points);
    bench.settle().await;
    (bench, device, updates)
}

pub fn claim() -> ClaimId {
    ClaimId::mint(UNIX_EPOCH, [1; 10]).unwrap()
}

/// A write of the setpoint at level 8 that has a minute.
pub fn write(bench: &Bench, value: f64) -> WriteOrder {
    write_as(bench, 1, value)
}

/// The same for a bench that has the setpoint as the point of this number.
pub fn write_as(bench: &Bench, number: u8, value: f64) -> WriteOrder {
    WriteOrder {
        claim: claim(),
        point: point(number),
        place: bench.write.place_of(point(number)).unwrap(),
        value: Value::Number(value),
        unit: Some(CELSIUS),
        level: Some(8),
        ours: Vec::new(),
        deadline: bench.now().monotonic().saturating_add(60 * SECOND),
    }
}

pub fn release(bench: &Bench, ours: &[f64]) -> ReleaseOrder {
    release_at(bench.write.place_of(point(1)).unwrap(), ours)
}

pub fn release_at(place: WritePlace, ours: &[f64]) -> ReleaseOrder {
    ReleaseOrder {
        claim: claim(),
        place,
        level: Some(8),
        ours: ours.iter().copied().map(Value::Number).collect(),
    }
}

/// What `call` gives, while time passes on both clocks.
pub async fn finished<T: Send + 'static>(bench: &Bench, call: Pending<'static, T>) -> T {
    let call = tokio::spawn(call);
    while !call.is_finished() {
        bench.pass(Duration::from_millis(50)).await;
    }
    call.await.unwrap()
}

/// What the slots 8 and 16 of the setpoint hold.
pub async fn slots(device: &SimulatedDevice) -> (PropertyValue, PropertyValue) {
    let slots = device.priority_array(SETPOINT).await.unwrap();
    (slots[7].clone(), slots[15].clone())
}

/// The services of the requests among the frames that the node sent after the first `before`.
pub fn services_since(bench: &Bench, before: usize) -> Vec<u8> {
    let frames = bench.link.sent_by_node().split_off(before);
    let services = frames.into_iter().filter_map(confirmed);
    services.map(|(service, _)| service.to_raw()).collect()
}
