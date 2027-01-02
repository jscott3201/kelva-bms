//! How a request ended, in its own record and in that of its call.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use bacnet_types::enums::{ConfirmedServiceChoice, PropertyIdentifier};
use bytes::Bytes;
use kelva_bench_device::Instead;
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    BacnetError, CallError, Cause, Exchange, NotSent, Operation, Outcome, ProtocolError, ScanScope,
    WriteAnswer, WriteBlocked,
};
use tokio::time::timeout;

use crate::orders::{SETPOINT, collecting, collecting_with, finished, write};
use crate::recorded::{Recorded, of};
use crate::support::{INSTANCE, SECOND, i_am, written};
use crate::writing::held_back;

/// The pace of these networks leaves a second between two requests, and no regular read comes in between.
fn slow() -> Limits {
    Limits {
        poll_interval: 600 * SECOND,
        longest_probe_wait: 600 * SECOND,
        requests_per_second: 1,
        ..Limits::default()
    }
}

/// The request that writes, of this order.
fn that_writes(order: &Recorded) -> &Exchange {
    let service = Some(of(ConfirmedServiceChoice::WRITE_PROPERTY));
    let mut writes = order
        .requests
        .iter()
        .filter(|one| one.wire.service == service);
    let write = writes.next().unwrap();
    assert!(writes.next().is_none(), "{:?}", order.requests);
    write
}

#[tokio::test(start_paused = true)]
async fn a_write_that_the_gate_stopped_was_not_sent() {
    let (bench, _device, _updates, held) = held_back(false).await;
    let (read, one) = (Arc::clone(&bench.read), INSTANCE..=INSTANCE);
    // Somebody has to ask who is there, or the node takes no notice of who says so.
    let scan = tokio::spawn(async move {
        let scope = ScanScope::BacnetInstances(one);
        read.scan(scope, Cause::Collection).await
    });
    bench.pass(SECOND / 10).await;
    bench.link.hand_to_node(i_am(INSTANCE + 1, 1476, None));
    let held = finished(&bench, Box::pin(held)).await.unwrap();
    assert_eq!(held, Err(NotSent::Blocked(WriteBlocked::Replaced)));
    assert_eq!(written(&bench.link), []);
    let order = bench.only(Operation::Write);
    assert_eq!(order.call.outcome, Outcome::Withheld);
    assert_eq!(that_writes(&order).outcome, Outcome::NotSent);
    scan.abort();
}

#[tokio::test(start_paused = true)]
async fn a_write_that_the_link_took_and_nobody_answered_reads_as_unanswered() {
    let (bench, _device, _updates) = collecting().await;
    bench.loses_writes.store(true, Ordering::Relaxed);
    let report = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    assert_eq!(report.unwrap().answer, WriteAnswer::Nothing);
    let order = bench.only(Operation::Write);
    assert_eq!(that_writes(&order).outcome, Outcome::NoAnswer);
}

/// The log is read while the order still asks what the slot holds after the write.
#[tokio::test(start_paused = true)]
async fn a_write_that_the_link_refused_never_reads_as_not_sent() {
    let (bench, device, _updates) = collecting().await;
    bench.refuses_writes.store(true, Ordering::Relaxed);
    device.answer_after(SECOND);
    let order = tokio::spawn(bench.write.apply(write(&bench, 21.0)));
    let service = Some(of(ConfirmedServiceChoice::WRITE_PROPERTY));
    let mut seen = None;
    while !order.is_finished() {
        bench.pass(SECOND / 20).await;
        let requests = bench.requests().into_iter();
        let found = requests
            .map(|(_, one)| one)
            .find(|one| one.wire.service == service);
        if let (None, Some(found)) = (&seen, found) {
            assert!(!order.is_finished(), "the order is still under way");
            assert!(bench.recorded_as(Operation::Write).is_empty());
            seen = Some(found);
        }
    }
    assert_eq!(seen.unwrap().outcome, Outcome::LinkFailed);
    let report = order.await.unwrap().unwrap();
    assert_eq!((report.taken, report.answer), (false, WriteAnswer::Nothing));
    let order = bench.only(Operation::Write);
    assert_eq!(that_writes(&order).outcome, Outcome::LinkFailed);
    assert_eq!(written(&bench.link), []);
}

#[tokio::test(start_paused = true)]
async fn an_answer_whose_frame_cannot_be_read_is_none_and_one_whose_content_cannot_is_an_answer() {
    let (bench, device, _updates) = collecting().await;
    device.stop_answering();
    let read = tokio::spawn(bench.reading(&[1]));
    for _ in 0..40 {
        // A frame that breaks off after the kind of its content, and one that is none.
        bench.link.hand_to_node(Bytes::from_static(&[1, 0, 0x30]));
        bench.link.hand_to_node(Bytes::from_static(&[0xFF; 40]));
        bench.pass(SECOND / 2).await;
    }
    assert_eq!(read.await.unwrap(), Err(CallError::NoAnswer));
    let read = bench.only(Operation::ReadNow);
    assert_eq!(read.outcomes(), [Outcome::NoAnswer]);
    assert_eq!(read.call.outcome, Outcome::NoAnswer);

    let (bench, device, _updates) = collecting().await;
    let array = PropertyIdentifier::PRIORITY_ARRAY;
    let short = Instead::Octets(vec![0; 15]);
    device.answer_with(SETPOINT.object(), array, short);
    let order = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    assert_eq!(order, Err(NotSent::Unread(CallError::Unreadable)));
    let order = bench.only(Operation::Write);
    assert!(!order.requests.is_empty());
    assert!(order.outcomes().iter().all(|one| *one == Outcome::Answered));
    assert_eq!(order.call.outcome, Outcome::Unreadable);
}

#[tokio::test(start_paused = true)]
async fn a_request_that_the_device_refused_names_the_error() {
    let (bench, device, _updates) = collecting().await;
    device.refuse_multiple();
    let read = bench.reading(&[3]);
    finished(&bench, read).await.unwrap();
    let read = bench.only(Operation::ReadNow);
    let error = ProtocolError::Bacnet(BacnetError::Reject(9));
    let refused = &read.requests[0];
    assert_eq!(refused.outcome, Outcome::Refused(error));
    assert_eq!(refused.wire.error, Some(error));
    // The same again, one at a time.
    let others = read.outcomes().split_off(1);
    assert!(!others.is_empty() && others.iter().all(|one| *one == Outcome::Answered));
}

#[tokio::test(start_paused = true)]
async fn a_call_that_is_dropped_keeps_its_open_request_and_one_that_still_waits_has_none() {
    for (is_open, requests) in [(true, vec![Outcome::Abandoned]), (false, vec![])] {
        let (bench, device, _updates) = collecting_with(slow()).await;
        if is_open {
            bench.pass(2 * SECOND).await;
            device.stop_answering();
        }
        let sent = bench.link.sent_by_node().len();
        // Once the caller gives up by itself, and once its task is ended.
        for turn in 1..=2 {
            let read = bench.reading(&[1]);
            if turn == 1 {
                let (given_up, ()) =
                    tokio::join!(timeout(SECOND / 2, read), bench.pass(SECOND / 2));
                assert!(given_up.is_err());
            } else {
                let read = tokio::spawn(read);
                bench.pass(SECOND / 4).await;
                read.abort();
                assert!(read.await.unwrap_err().is_cancelled());
            }
            bench.settle().await;
            let read = bench.recorded_as(Operation::ReadNow).pop().unwrap();
            assert_eq!(read.call.outcome, Outcome::Abandoned, "{is_open} {turn}");
            assert_eq!(read.outcomes(), requests, "{is_open} {turn}");
            assert_eq!(read.told(), requests.len());
            if is_open {
                // The next one goes out at once.
                bench.pass(2 * SECOND).await;
            } else {
                break;
            }
        }
        let asked = bench.link.sent_by_node().len() - sent;
        assert_eq!(asked, 2 * requests.len());
    }
}

#[tokio::test(start_paused = true)]
async fn a_link_that_ends_fails_the_call_and_no_request_of_it_reads_as_unanswered() {
    for is_open in [true, false] {
        let (bench, device, _updates) = collecting_with(slow()).await;
        if is_open {
            bench.pass(2 * SECOND).await;
            device.stop_answering();
        }
        let sent = bench.link.sent_by_node().len();
        let read = tokio::spawn(bench.reading(&[1]));
        bench.pass(SECOND / 2).await;
        let asked = bench.link.sent_by_node().len() - sent;
        assert_eq!(asked, usize::from(is_open));
        bench.link.end_receiving();
        bench.settle().await;
        assert_eq!(read.await.unwrap(), Err(CallError::LinkFailed));
        let read = bench.only(Operation::ReadNow);
        assert_eq!(read.call.outcome, Outcome::LinkFailed);
        assert_eq!(read.told(), asked);
        assert_eq!(read.requests.len(), asked);
        let says_nothing = [Outcome::LinkFailed, Outcome::Abandoned];
        let outcomes = read.outcomes();
        assert!(outcomes.iter().all(|one| says_nothing.contains(one)));
        let requests: Vec<Arc<Exchange>> = bench.requests().into_iter().map(|one| one.1).collect();
        assert!(requests.iter().all(|one| one.outcome != Outcome::NoAnswer));
    }
}

/// Only a request that writes may be out when the link refused it. The one write before it changes nothing in that.
#[tokio::test(start_paused = true)]
async fn a_read_that_the_link_refused_was_not_sent_also_after_a_write_that_went_out() {
    let (bench, _device, _updates) = collecting().await;
    let report = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    assert_eq!(report.unwrap().answer, WriteAnswer::Accepted);
    bench.link.cut_off_node();
    let read = finished(&bench, bench.reading(&[1])).await;
    assert_eq!(read, Err(CallError::LinkFailed));
    let read = bench.only(Operation::ReadNow);
    assert_eq!(read.outcomes(), [Outcome::NotSent]);
    assert_eq!(read.call.outcome, Outcome::LinkFailed);
}

#[tokio::test(start_paused = true)]
async fn a_request_began_before_it_waited_for_the_limits() {
    let (bench, _device, _updates) = collecting_with(slow()).await;
    finished(&bench, bench.reading(&[1])).await.unwrap();
    let read = bench.only(Operation::ReadNow);
    let request = &read.requests[0];
    assert_eq!(request.outcome, Outcome::Answered);
    let took = request.ended.monotonic();
    let took = took.checked_duration_since(request.began.monotonic());
    // It was answered at once, so nearly all of its time is the wait.
    assert!(took.unwrap() > SECOND / 2, "{took:?}");
    assert!(request.wire.round_trip.unwrap() < SECOND / 10);
}

/// The stack makes the record of a question to the whole network when the link has said what it did with it.
#[tokio::test(start_paused = true)]
async fn a_question_that_the_link_refused_has_a_record_and_one_given_up_in_the_send_only_counts() {
    for (is_refused, count, outcomes) in [(true, 0, vec![Outcome::NotSent]), (false, 1, vec![])] {
        let (bench, _device, _updates) = collecting().await;
        if is_refused {
            bench.link.cut_off_node();
        } else {
            bench.stuck.store(true, Ordering::Relaxed);
        }
        let read = Arc::clone(&bench.read);
        let scope = ScanScope::BacnetInstances(7..=7);
        let scan = async move { read.scan(scope, Cause::Collection).await };
        assert!(finished(&bench, Box::pin(scan)).await.is_err());
        let scan = bench.only(Operation::Scan);
        assert_eq!((scan.told(), scan.outcomes()), (count, outcomes));
    }
}
