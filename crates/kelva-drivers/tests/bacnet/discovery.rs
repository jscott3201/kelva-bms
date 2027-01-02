//! Looking for the device, and listing what it offers.

use bacnet_types::enums::{ErrorClass, ErrorCode, ObjectType, PropertyIdentifier};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_base::id::DeviceId;
use kelva_bench_device::{InMemoryLink, Instead, Point};
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    BacnetError, CallError, Cause, DeviceIdentity, DeviceUnit, FoundDevice, Operation, Outcome,
    PropertyProblem, ProtocolError, ReadProblem, ScanScope, StationAddress,
};

use crate::support::{Bench, INSTANCE, SECOND, address_of, device_id, person};

fn only(instance: u32) -> ScanScope {
    ScanScope::BacnetInstances(instance..=instance)
}

#[tokio::test(start_paused = true)]
async fn a_scan_for_one_instance_finds_that_device_with_one_question() {
    let (bench, _device) = Bench::with_device().await;
    bench.settle().await;
    let found = bench.read.scan(only(INSTANCE), person()).await.unwrap();
    let expected = FoundDevice {
        identity: Some(DeviceIdentity::Bacnet(INSTANCE)),
        address: StationAddress::Mac(InMemoryLink::DEVICE_MAC.to_vec()),
        network: None,
        vendor: Some(999),
        duplicate: false,
    };
    assert_eq!(found, [expected]);
    assert_eq!(bench.link.sent_by_node().len(), 1);
    let record = bench.exchanges().pop().unwrap();
    assert_eq!(
        (record.operation, record.device),
        (Some(Operation::Scan), None)
    );
    assert_eq!(record.cause, person());

    // Found is not collected.
    bench.pass(60 * SECOND).await;
    assert_eq!(bench.link.sent_by_node().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_scan_that_nobody_answers_is_empty_and_one_of_no_device_sends_nothing() {
    let (bench, _device) = Bench::with_device().await;
    bench.settle().await;
    let none = bench.read.scan(only(7), Cause::Collection).await.unwrap();
    assert_eq!(none, []);
    let record = bench.exchanges().pop().unwrap();
    assert_eq!(record.outcome, Outcome::NoAnswer);

    let sent = bench.link.sent_by_node().len();
    #[expect(clippy::reversed_empty_ranges, reason = "the range is the mistake")]
    let backwards = ScanScope::BacnetInstances(5..=4);
    for scope in [backwards, only(4_194_303), only(u32::MAX)] {
        let refused = bench.read.scan(scope, Cause::Collection).await;
        assert_eq!(refused.unwrap_err(), CallError::InvalidScope);
    }
    assert_eq!(bench.link.sent_by_node().len(), sent);
}

#[tokio::test(start_paused = true)]
async fn an_inventory_lists_every_point_with_its_name_its_unit_and_whether_it_takes_commands() {
    let (bench, _device) = Bench::with_device().await;
    bench.settle().await;
    let found = bench
        .read
        .inventory(device_id(), Cause::Collection)
        .await
        .unwrap();
    let name = found.device.name.unwrap();
    assert_eq!(name.uncleaned(), "Simulated supply fan controller");
    assert_eq!((found.unread, found.stopped), (vec![], None));
    for point in Point::ALL {
        let address = address_of(point.object());
        let row = found.points.iter().find(|row| row.address == address);
        let row = row.unwrap();
        assert!(row.name.is_some());
        let is_analog = matches!(
            point,
            Point::SupplyAirTemperature | Point::SupplyAirTemperatureSetpoint
        );
        assert_eq!(row.unit, is_analog.then_some(DeviceUnit::Bacnet(62)));
        let takes_commands = matches!(
            point,
            Point::SupplyFanCommand | Point::SupplyAirTemperatureSetpoint
        );
        assert_eq!(row.commandable, Some(takes_commands), "{point:?}");
    }
    let records = bench.exchanges();
    assert!(records.len() >= 3);
    for record in &records {
        assert_eq!(record.operation, Some(Operation::Inventory));
        assert_eq!(record.device, Some(device_id()));
    }
}

#[tokio::test(start_paused = true)]
async fn a_problem_with_one_property_stays_on_its_row_and_text_is_bounded() {
    let limits = Limits {
        longest_text: 16,
        ..Limits::default()
    };
    let (bench, device) = Bench::with_limits(limits).await;
    bench.settle().await;
    let (air, stat) = (
        Point::SupplyAirTemperature.object(),
        Point::Freezestat.object(),
    );
    let denied = Instead::Error(ErrorClass::PROPERTY, ErrorCode::READ_ACCESS_DENIED);
    device.answer_with(air, PropertyIdentifier::UNITS, denied);
    let long = PropertyValue::CharacterString("stat\u{7}".repeat(200));
    device.answer_with(stat, PropertyIdentifier::OBJECT_NAME, Instead::Value(long));

    let found = bench.read.inventory(device_id(), person()).await.unwrap();
    let row = |object| {
        let address = address_of(object);
        let mut rows = found.points.iter();
        rows.find(|row| row.address == address).unwrap()
    };
    let error = BacnetError::Error { class: 2, code: 27 };
    let problem = PropertyProblem {
        property: PropertyIdentifier::UNITS.to_raw(),
        problem: ReadProblem::Refused(ProtocolError::Bacnet(error)),
    };
    assert_eq!(row(air).unit, None);
    assert!(row(air).problems.contains(&problem));
    let name = row(stat).name.clone().unwrap();
    assert_eq!((name.uncleaned().len(), name.is_cut()), (16, true));
    assert!(row(stat).problems.is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_inventory_reads_no_more_objects_than_its_limit_and_names_the_others() {
    let limits = Limits {
        inventory_objects: 2,
        ..Limits::default()
    };
    let (bench, _device) = Bench::with_limits(limits).await;
    bench.settle().await;
    let found = bench.read.inventory(device_id(), person()).await.unwrap();
    assert_eq!(found.points.len(), 2);
    assert!(found.unread.len() >= 3);
    assert_eq!(found.stopped, None);
}

#[tokio::test(start_paused = true)]
async fn an_inventory_of_the_wrong_device_or_of_a_silent_one_fails_by_name() {
    let (bench, device) = Bench::with_device().await;
    bench.settle().await;
    let other = DeviceId::mint(std::time::UNIX_EPOCH, [9; 10]).unwrap();
    let unknown = bench.read.inventory(other, person()).await;
    assert_eq!(unknown.unwrap_err(), CallError::UnknownDevice(other));

    device.stop_answering();
    let silent = bench.read.inventory(device_id(), person()).await;
    assert_eq!(silent.unwrap_err(), CallError::NoAnswer);

    let _other = bench.start_device(INSTANCE + 1).await;
    let wrong = bench.read.inventory(device_id(), person()).await;
    assert_eq!(wrong.unwrap_err(), CallError::WrongDevice);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_falls_silent_during_its_inventory_leaves_what_was_read_and_the_reason() {
    let (bench, device) = Bench::with_device().await;
    bench.settle().await;
    // One object at a time, so that the list is read in many requests.
    device.refuse_multiple();
    let inventory = bench.read.inventory(device_id(), person());
    let (found, ()) = tokio::join!(inventory, async {
        while bench.exchanges().len() < 4 {
            bench.pass(SECOND / 10).await;
        }
        device.stop_answering();
    });
    let found = found.unwrap();
    assert_eq!(found.stopped, Some(CallError::NoAnswer));
    assert!(!found.points.is_empty());
    assert!(!found.unread.is_empty());
    let first = ObjectIdentifier::new(ObjectType::BINARY_OUTPUT, 1).unwrap();
    assert!(
        found
            .unread
            .iter()
            .all(|unread| unread.address != address_of(first))
    );
}

#[tokio::test(start_paused = true)]
async fn an_inventory_that_takes_too_long_leaves_what_was_read_and_the_reason() {
    let limits = Limits {
        inventory_time: 10 * SECOND,
        ..Limits::default()
    };
    let (bench, device) = Bench::with_limits(limits).await;
    bench.settle().await;
    let began = bench.now().monotonic();
    // Every answer comes in time, and there are many of them.
    device.refuse_multiple();
    device.answer_after(SECOND / 5);
    let inventory = async {
        let found = bench.read.inventory(device_id(), person()).await;
        (found, bench.now().monotonic().checked_duration_since(began))
    };
    let ((found, took), ()) = tokio::join!(inventory, bench.pass(30 * SECOND));
    let found = found.unwrap();
    assert_eq!(found.stopped, Some(CallError::TookTooLong));
    assert!(!found.points.is_empty());
    assert!(!found.unread.is_empty());
    let took = took.unwrap();
    assert!((9 * SECOND..=11 * SECOND).contains(&took), "{took:?}");
    let last = bench.exchanges().pop().unwrap();
    assert_eq!(last.outcome, Outcome::Abandoned);

    // Too slow even for what comes first.
    device.answer_after(2 * SECOND);
    let inventory = bench.read.inventory(device_id(), person());
    let (found, ()) = tokio::join!(inventory, bench.pass(30 * SECOND));
    assert_eq!(found, Err(CallError::TookTooLong));
}
