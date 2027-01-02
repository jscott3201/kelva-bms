//! What a write reads back, on the stream of the point, before the next regular read; and that a release
//! hands nothing on and sends what it sent before.

use bacnet_types::enums::{ErrorClass, ErrorCode, PropertyIdentifier};
use bacnet_types::primitives::PropertyValue;
use kelva_bench_device::{Instead, SimulatedDevice};
use kelva_drivers::contract::{
    Cause, Flags, Operation, Outcome, Report, Sample, Update, Updates, Value, Via, WriteAnswer,
};

use crate::orders::{CELSIUS, SETPOINT, collecting, finished, release, services_since, write};
use crate::support::{Bench, POLL, SECOND, input, point, waiting};

/// Every sample that waits in the stream and came of a read beside the regular ones.
pub async fn read_back(updates: &mut Updates) -> Vec<Sample> {
    let found = waiting(updates).await.into_iter();
    let found = found.filter_map(|update| match update {
        Update::Sample(sample) if sample.via == Via::CheckRead => Some(sample),
        _ => None,
    });
    found.collect()
}

/// The flags as the device sends them: the four bits of Status_Flags, the first of them highest.
fn status_flags(bits: u8) -> Instead {
    Instead::Value(PropertyValue::BitString {
        unused_bits: 4,
        data: vec![bits],
    })
}

/// The outcome that the exchange log records for the last order.
fn last_order(bench: &Bench) -> (Operation, Outcome) {
    let records = bench.exchanges().into_iter().rev();
    let mut orders = records.filter(|record| record.cause == Cause::CommandAuthority);
    let record = orders.next().unwrap();
    (record.operation.unwrap(), record.outcome)
}

#[tokio::test(start_paused = true)]
async fn a_write_shows_its_value_on_the_stream_of_the_point_before_the_next_regular_read() {
    let (bench, _device, mut updates) = collecting().await;
    waiting(&mut updates).await;
    let before = bench.link.sent_by_node().len();
    let report = finished(&bench, bench.write.apply(write(&bench, 21.0)));
    let report = report.await.unwrap();
    let after = report.after.clone().unwrap();
    assert_eq!(after.present, Ok(Value::Number(21.0)));

    // The point that was written, and no other, has the value at once: no regular read came.
    let [sample] = read_back(&mut updates).await.try_into().unwrap();
    assert_eq!(sample.point, point(1));
    assert_eq!(sample.value, Ok(Value::Number(21.0)));
    assert_eq!(sample.unit, Ok(Some(CELSIUS)));
    assert_eq!(sample.flags, Some(Flags::default()));
    assert_eq!(sample.via, Via::CheckRead);
    // It is as old as the read that brought it: not younger than the write, not older than the read.
    assert!(report.before.read.monotonic() < sample.arrived.monotonic());
    assert!(sample.arrived.monotonic() <= after.read.monotonic());
    assert_eq!(waiting(&mut updates).await, []);

    // Who it is and what the slots hold, the write, the same again, and the flags with who it is.
    assert_eq!(services_since(&bench, before), [14, 15, 14, 14]);
    assert_eq!(last_order(&bench), (Operation::Write, Outcome::Answered));
}

#[tokio::test(start_paused = true)]
async fn a_release_sends_exactly_the_requests_it_sent_before_and_publishes_nothing() {
    let (bench, device, mut updates) = collecting().await;
    device
        .write_slot(SETPOINT, 16, PropertyValue::Real(14.0))
        .await
        .unwrap();
    let applied = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    assert_eq!(applied.unwrap().answer, WriteAnswer::Accepted);
    assert_eq!(read_back(&mut updates).await.len(), 1);

    let before = bench.link.sent_by_node().len();
    let released = finished(&bench, bench.write.release(release(&bench, &[21.0])));
    let released = released.await.unwrap();
    assert_eq!(released.after.unwrap().present, Ok(Value::Number(14.0)));
    // Who it is and what the slots hold, the release, the stack's own read of the slots, and the read back
    // for the report: no flags, so a release keeps the pace it had.
    assert_eq!(services_since(&bench, before), [14, 15, 14, 14]);
    assert_eq!(last_order(&bench), (Operation::Release, Outcome::Answered));
    assert_eq!(read_back(&mut updates).await, []);

    // The next regular read brings the value that the release left.
    bench.pass(POLL).await;
    let found = waiting(&mut updates).await;
    let polled = |update: &Update| {
        matches!(update, Update::Sample(sample)
            if sample.point == point(1) && sample.via == Via::Poll
                && sample.value == Ok(Value::Number(14.0)))
    };
    assert!(found.iter().any(polled), "{found:?}");
    assert!(
        !found
            .iter()
            .any(|update| matches!(update, Update::Sample(sample) if sample.via == Via::CheckRead))
    );
}

#[tokio::test(start_paused = true)]
async fn the_device_s_flags_come_with_the_value_read_back_so_a_fault_holds_the_input() {
    let (bench, device, mut updates) = collecting().await;
    let flags = PropertyIdentifier::STATUS_FLAGS;
    let cases = [
        (
            0x40,
            Flags {
                fault: true,
                ..Flags::default()
            },
        ),
        (
            0x10,
            Flags {
                out_of_service: true,
                ..Flags::default()
            },
        ),
        (
            0xF0,
            Flags {
                in_alarm: true,
                fault: true,
                overridden: true,
                out_of_service: true,
            },
        ),
    ];
    for (number, (bits, expected)) in (20..).zip(cases) {
        waiting(&mut updates).await;
        // The device says so from now on, and no regular read has heard it yet.
        device.answer_with(SETPOINT.object(), flags, status_flags(bits));
        let value = f64::from(number);
        let mut order = write(&bench, value);
        order.ours = vec![Value::Number(value - 1.0)];
        let applied = finished(&bench, bench.write.apply(order)).await;
        assert_eq!(applied.unwrap().answer, WriteAnswer::Accepted);
        let [sample] = read_back(&mut updates).await.try_into().unwrap();
        assert_eq!(sample.value, Ok(Value::Number(value)));
        // The input gate holds an input whose device reports a fault, and one out of service where the
        // binding says so. It reads a sample without flags as one without a fault.
        assert_eq!(sample.flags, Some(expected), "{bits:#x}");
    }
}

/// A write of 21 °C on a bench that collects the setpoint, with the device's answer for the Status_Flags of
/// the setpoint replaced by `flags` after the first reads: what it reports, what the stream got after the
/// first reads, and what the exchange log records for it.
async fn written_with(flags: Option<Instead>) -> (Report, Vec<Sample>, (Operation, Outcome)) {
    let (bench, device, mut updates) = collecting().await;
    waiting(&mut updates).await;
    if let Some(flags) = flags {
        let property = PropertyIdentifier::STATUS_FLAGS;
        device.answer_with(SETPOINT.object(), property, flags);
    }
    let report = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    let published = read_back(&mut updates).await;
    (report.unwrap(), published, last_order(&bench))
}

#[tokio::test(start_paused = true)]
async fn flags_that_cannot_be_read_leave_the_report_as_it_was_and_publish_nothing() {
    let (report, published, order) = written_with(None).await;
    assert_eq!(published.len(), 1);
    assert_eq!(order, (Operation::Write, Outcome::Answered));
    let unknown = Instead::Error(ErrorClass::PROPERTY, ErrorCode::UNKNOWN_PROPERTY);
    let denied = Instead::Error(ErrorClass::PROPERTY, ErrorCode::READ_ACCESS_DENIED);
    let unreadable = [
        unknown,
        denied,
        Instead::Nothing,
        Instead::Value(PropertyValue::Real(1.0)),
        Instead::Value(PropertyValue::BitString {
            unused_bits: 0,
            data: vec![0x40, 0x00],
        }),
        Instead::OfAnotherObject(input(9)),
    ];
    for flags in unreadable {
        let what = format!("{flags:?}");
        let (seen, published, seen_order) = written_with(Some(flags)).await;
        assert_eq!(seen, report, "{what}");
        assert_eq!(published, [], "{what}");
        assert_eq!(seen_order, order, "{what}");
    }

    // An answer that does not decode at all is asked for again property by property, and then the device's
    // own flags come: never what the broken answer seemed to say.
    let broken = Instead::Octets(vec![0x24, 0x01]);
    let (seen, published, seen_order) = written_with(Some(broken)).await;
    assert_eq!(seen, report);
    assert_eq!(seen_order, order);
    let [sample] = published.try_into().unwrap();
    assert_eq!(sample.flags, Some(Flags::default()));
}

/// A bench that collects only the setpoint, from a device made so by `made`.
async fn setpoint_only(made: impl Fn(&SimulatedDevice)) -> (Bench, SimulatedDevice, Updates) {
    let (bench, device) = Bench::with_device().await;
    made(&device);
    let updates = bench.watch(&[SETPOINT]);
    bench.pass(3 * SECOND).await;
    (bench, device, updates)
}

#[tokio::test(start_paused = true)]
async fn a_device_that_takes_few_properties_in_a_request_still_has_its_value_read_back() {
    // Four is what the read after the write asks for: the device's name, the value, its unit and the array.
    // The flags come in a request of their own, so that read is not made larger.
    let at_most_four = |device: &SimulatedDevice| device.answer_at_most(4);
    // A slow one, so that the time of the read back is told apart from the time at which the array was asked
    // for: that comes after the value was read.
    let one_at_a_time = |device: &SimulatedDevice| {
        device.refuse_multiple();
        device.answer_after(SECOND / 4);
    };
    for (what, made) in [
        ("four at most", &at_most_four as &dyn Fn(&SimulatedDevice)),
        ("one at a time", &one_at_a_time),
    ] {
        let (bench, _device, mut updates) = setpoint_only(made).await;
        waiting(&mut updates).await;
        let report = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
        let report = report.unwrap();
        assert_eq!(report.answer, WriteAnswer::Accepted, "{what}");
        let after = report.after.unwrap();
        assert_eq!(after.present, Ok(Value::Number(21.0)), "{what}");
        let [sample] = read_back(&mut updates).await.try_into().unwrap();
        assert_eq!(sample.value, Ok(Value::Number(21.0)), "{what}");
        assert_eq!(sample.flags, Some(Flags::default()), "{what}");
        // The time of the sample is the time at which the read back began, before the value was read.
        assert!(
            sample.arrived.monotonic() <= after.read.monotonic(),
            "{what}"
        );
        if what == "one at a time" {
            assert!(
                sample.arrived.monotonic() < after.read.monotonic(),
                "{sample:?} {after:?}"
            );
        }
    }
}
