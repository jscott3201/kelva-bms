//! Answers that come in several parts.

use std::sync::Arc;
use std::time::Duration;

use bacnet_types::enums::ObjectType;
use bacnet_types::primitives::ObjectIdentifier;
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{CallError, DeviceState, DownReason, Exchange, Operation, Outcome};

use crate::orders::finished;
use crate::support::{
    Bench, INSTANCE, POLL, READ, SECOND, device_id, downs, person, samples, waiting,
};

fn took(record: &Exchange) -> Duration {
    let (began, ended) = (record.began.monotonic(), record.ended.monotonic());
    ended.checked_duration_since(began).unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_value_that_came_over_a_long_time_gets_the_time_before_it_was_asked_for() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    // As a whole within the request timeout, and then not, with no more than that between two parts.
    for (pause, is_prompt) in [(SECOND / 2, true), (2 * SECOND, false)] {
        device.answer_in_segments(4, pause);
        bench.pass(30 * SECOND).await;
        let found = samples(&mut updates).await;
        assert_eq!(found.len(), 3);
        let records = bench.exchanges();
        let arrived = found[0].arrived;
        let record = records
            .iter()
            .rfind(|record| arrived == record.began || arrived == record.ended)
            .unwrap();
        assert_eq!(record.outcome, Outcome::Answered);
        assert!(took(record) >= 3 * pause, "{record:?}");
        assert_eq!(arrived == record.ended, is_prompt, "{pause:?}");
        assert_eq!(bench.device().state, DeviceState::Online);
        assert_eq!(bench.device().missed, 0);
    }
}

#[tokio::test(start_paused = true)]
async fn a_device_that_stops_in_the_middle_of_an_answer_costs_one_request_timeout() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;
    device.answer_in_segments(4, 2 * SECOND);
    bench.pass(POLL + SECOND).await;
    device.stop_answering();
    bench.pass(4 * SECOND).await;
    let last = bench.exchanges().pop().unwrap();
    assert_eq!(last.outcome, Outcome::NoAnswer);
    assert!(took(&last) <= 4 * SECOND, "{last:?}");
    // Nothing of what did come is taken.
    assert_eq!(waiting(&mut updates).await, []);
    bench.pass(10 * SECOND).await;
    assert_eq!(downs(&mut updates).await.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_does_not_end_is_given_up_at_the_limit_of_a_call() {
    let limits = Limits {
        longest_call: 10 * SECOND,
        ..Limits::default()
    };
    let (bench, device) = Bench::with_limits(limits).await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;
    // One part after the other comes in time, for half a minute in all.
    device.answer_in_segments(16, 2 * SECOND);
    bench.pass(45 * SECOND).await;
    let polls = bench.exchanges().into_iter().skip(1);
    let polls: Vec<_> = polls
        .filter(|record| record.operation == Some(Operation::Poll))
        .collect();
    assert_eq!(polls.len(), 3);
    for record in polls {
        assert_eq!(record.outcome, Outcome::NoAnswer);
        assert!(took(&record) <= 10 * SECOND + SECOND / 10, "{record:?}");
    }
    let lost = downs(&mut updates).await;
    assert_eq!(lost[0].reason, DownReason::NoAnswer { missed: 3 });
    let error = bench.device().last_error.unwrap().text;
    assert!(error.contains("time for the call"), "{error}");
}

/// The device answers all the time, so it is not told as one that does not.
#[tokio::test(start_paused = true)]
async fn a_list_of_objects_that_is_given_up_at_the_limit_of_a_call_and_has_no_elements_took_too_long()
 {
    let (bench, device) = Bench::with_device().await;
    device.send_whole_list_in_segments(16, 2 * SECOND);
    let itself = ObjectIdentifier::new(ObjectType::DEVICE, INSTANCE).unwrap();
    let read = Arc::clone(&bench.read);
    let inventory = tokio::spawn(async move { read.inventory(device_id(), person()).await });
    // The facts are read by then, and the list is on its way.
    bench.pass(SECOND).await;
    device.ignore(itself);
    let found = finished(&bench, Box::pin(inventory)).await.unwrap();
    assert_eq!(found, Err(CallError::TookTooLong));
    let of_the_list = bench.exchanges().pop().unwrap();
    assert_eq!(of_the_list.outcome, Outcome::Abandoned);
}
