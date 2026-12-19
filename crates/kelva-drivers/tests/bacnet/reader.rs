//! A reader of the stream that is slow, or gone.

use bacnet_types::primitives::PropertyValue;
use kelva_bench_device::Point;
use kelva_drivers::contract::{DeviceState, Update, Value};

use crate::support::{Bench, POLL, READ, SECOND, samples, waiting};

#[tokio::test(start_paused = true)]
async fn a_reader_that_sleeps_for_an_hour_holds_up_nothing_and_wakes_to_the_latest_values() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.pass(3_600 * SECOND).await;
    device
        .set_value(Point::SupplyAirTemperature, PropertyValue::Real(21.5))
        .await
        .unwrap();
    bench.pass(POLL).await;
    bench.settle().await;

    // The reads went on at their pace.
    let polls = bench.read.health().usage.collection.requests;
    assert_eq!(polls, 3_600 / 5 + 2);
    assert_eq!(bench.read.health().late_polls, 0);
    // One update waits for each point, and every other one is counted.
    assert_eq!(bench.read.health().superseded, (polls - 1) * 3);
    let found = samples(&mut updates).await;
    assert_eq!(found.len(), 3);
    assert_eq!(found[0].value, Ok(Value::Number(21.5)));
    assert!(
        found
            .iter()
            .all(|sample| sample.arrived == found[0].arrived)
    );
    // The count outlives the stream.
    drop(updates);
    bench.pass(POLL).await;
    assert_eq!(bench.read.health().superseded, (polls - 1) * 3);
}

#[tokio::test(start_paused = true)]
async fn a_reader_that_slept_through_a_loss_still_hears_of_it_after_the_last_value() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ[..1]);
    bench.pass(20 * SECOND).await;
    device.stop_answering();
    bench.pass(300 * SECOND).await;
    let found = waiting(&mut updates).await;
    assert!(
        matches!(found[..], [Update::Sample(_), Update::Down(_)]),
        "{found:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_reader_that_is_gone_does_not_stop_another() {
    let (bench, _device) = Bench::with_device().await;
    let gone = bench.watch(&READ[..1]);
    let more = vec![crate::support::source(9, Point::Freezestat.object())];
    let mut stays = bench.read.watch(more).unwrap();
    bench.settle().await;
    drop(gone);
    samples(&mut stays).await;
    bench.pass(POLL).await;
    assert_eq!(samples(&mut stays).await.len(), 1);
    assert_eq!(bench.device().points, 1);
    assert_eq!(bench.device().state, DeviceState::Online);
}
