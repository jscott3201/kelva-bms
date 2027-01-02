//! Every request has one record in the log, with the call that it was made for, and that call's record comes after.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bacnet_encoding::apdu::{Apdu, decode_apdu};
use bacnet_encoding::npdu::decode_npdu;
use bacnet_types::enums::{ConfirmedServiceChoice, UnconfirmedServiceChoice};
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    Asker, CallError, CallId, Cause, Covers, Exchange, Operation, Outcome, Pending, Sample,
    ScanScope, Service, WriteAnswer,
};

use crate::orders::{collecting, collecting_with, finished, write};
use crate::support::{Bench, POLL, READ, SECOND, STEP, confirmed, device_id, i_am, person, point};

/// The record of a call, and those of its requests.
pub struct Recorded {
    pub call: Arc<Exchange>,
    pub requests: Vec<Arc<Exchange>>,
}

/// How many requests this call sent, as its record says.
fn sent_by(call: &Exchange) -> u64 {
    match call.covers {
        Covers::Call { requests, .. } => requests.into(),
        Covers::Request { .. } => panic!("{call:?}"),
    }
}

impl Recorded {
    /// How many requests the record of the call says that it sent.
    pub fn told(&self) -> usize {
        sent_by(&self.call).try_into().unwrap()
    }

    pub fn outcomes(&self) -> Vec<Outcome> {
        self.requests.iter().map(|one| one.outcome).collect()
    }
}

impl Bench {
    /// Every call in the log with its requests. The test fails when a request stands after its call or differs from it in
    /// its cause, its operation or its device, and when one belongs to no call.
    pub fn recorded(&self) -> Vec<Recorded> {
        let mut open: HashMap<CallId, Vec<Arc<Exchange>>> = HashMap::new();
        let (mut ended, mut found) = (HashSet::new(), Vec::new());
        for record in self.diagnose.exchanges(None, usize::MAX).records {
            match record.covers {
                Covers::Request {
                    by: Asker::Call(call),
                } => {
                    assert!(!ended.contains(&call), "after its call: {record:?}");
                    open.entry(call).or_default().push(record);
                }
                Covers::Request { by } => panic!("{by:?} asked: {record:?}"),
                Covers::Call { call, .. } => {
                    assert!(ended.insert(call), "a second record: {record:?}");
                    let requests = open.remove(&call).unwrap_or_default();
                    for one in &requests {
                        let of = |one: &Exchange| (one.cause, one.operation, one.device);
                        assert_eq!(of(one), of(&record));
                        // The stack measures with the other clock, which is a step behind at most.
                        let latest = one.began.monotonic().saturating_add(2 * STEP);
                        assert!(latest >= record.began.monotonic(), "{one:?} {record:?}");
                        assert!(one.ended.monotonic() <= record.ended.monotonic());
                    }
                    found.push(Recorded {
                        call: record,
                        requests,
                    });
                }
            }
        }
        found
    }

    /// The calls of this operation.
    pub fn recorded_as(&self, operation: Operation) -> Vec<Recorded> {
        let mut found = self.recorded();
        found.retain(|one| one.call.operation == Some(operation));
        found
    }

    /// The one call of this operation.
    pub fn only(&self, operation: Operation) -> Recorded {
        let mut found = self.recorded_as(operation);
        assert_eq!(found.len(), 1, "{operation:?}");
        found.remove(0)
    }

    /// A read of these points for a person, which goes on in a task of its own.
    pub fn reading(&self, points: &[u8]) -> Pending<'static, Result<Vec<Sample>, CallError>> {
        let read = Arc::clone(&self.read);
        let points: Vec<_> = points.iter().copied().map(point).collect();
        Box::pin(async move { read.read_now(&points, person()).await })
    }

    /// The services of the requests that wait for an answer, among the frames after the first `before`.
    fn asked_since(&self, before: usize) -> Vec<Option<Service>> {
        let frames = self.link.sent_by_node().split_off(before);
        let services = frames.into_iter().filter_map(confirmed);
        services.map(|(service, _)| Some(of(service))).collect()
    }
}

pub fn of(service: ConfirmedServiceChoice) -> Service {
    Service::Confirmed(service.to_raw().into())
}

#[tokio::test(start_paused = true)]
async fn a_read_an_inventory_and_an_order_have_one_record_for_each_request_that_went_out() {
    for one_at_a_time in [false, true] {
        for operation in [Operation::ReadNow, Operation::Inventory, Operation::Write] {
            // No regular read comes in between.
            let limits = Limits {
                poll_interval: 600 * SECOND,
                longest_probe_wait: 600 * SECOND,
                ..Limits::default()
            };
            let (bench, device, _updates) = collecting_with(limits).await;
            if one_at_a_time {
                device.refuse_multiple();
            }
            let before = bench.link.sent_by_node().len();
            let cause = match operation {
                Operation::Write => {
                    let order = bench.write.apply(write(&bench, 21.0));
                    let report = finished(&bench, order).await.unwrap();
                    assert_eq!(report.answer, WriteAnswer::Accepted);
                    Cause::CommandAuthority
                }
                Operation::Inventory => {
                    let found = bench.read.inventory(device_id(), person());
                    let (found, ()) = tokio::join!(found, bench.pass(60 * SECOND));
                    assert_eq!(found.unwrap().stopped, None);
                    person()
                }
                _ => {
                    finished(&bench, bench.reading(&[1, 3])).await.unwrap();
                    person()
                }
            };
            let asked = bench.asked_since(before);
            let calls = bench.recorded_as(operation);
            let requests = calls.iter().flat_map(|one| &one.requests);
            let services: Vec<_> = requests.clone().map(|one| one.wire.service).collect();
            assert_eq!(services, asked, "{operation:?} {one_at_a_time}");
            assert!(requests.clone().all(|one| one.cause == cause));
            for call in &calls {
                assert_eq!(call.told(), call.requests.len(), "{operation:?}");
            }
            let is_one_request = operation == Operation::ReadNow && !one_at_a_time;
            assert_eq!(asked.len() > 1, !is_one_request, "{operation:?}");
            // Each part of an inventory is a call.
            let is_in_parts = operation == Operation::Inventory;
            assert_eq!(calls.len() > 1, is_in_parts, "{operation:?}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_scan_has_one_record_for_its_question_however_many_answer() {
    let (bench, _device) = Bench::with_device().await;
    bench.settle().await;
    for turn in 1..=2 {
        let before = bench.link.sent_by_node().len();
        let everything = ScanScope::BacnetInstances(0..=4_194_302);
        let scan = bench.read.scan(everything, person());
        let (scan, ()) = tokio::join!(scan, async {
            bench.settle().await;
            bench.link.hand_to_node(i_am(7, 1476, None));
            bench.pass(30 * SECOND).await;
        });
        assert!(!scan.unwrap().is_empty());
        assert_eq!(bench.link.sent_by_node().len(), before + 1);
        let scans = bench.recorded_as(Operation::Scan);
        assert_eq!(scans.len(), turn);
        let scan = &scans[turn - 1];
        assert_eq!((scan.told(), scan.outcomes()), (1, vec![Outcome::Sent]));
        let wire = scan.requests[0].wire;
        let who_is = UnconfirmedServiceChoice::WHO_IS.to_raw().into();
        assert_eq!(wire.service, Some(Service::Unconfirmed(who_is)));
        assert_eq!((wire.transaction, wire.round_trip), (None, None));
    }
}

#[tokio::test(start_paused = true)]
async fn an_answer_in_segments_is_one_record_with_what_went_over_the_wire() {
    let (bench, device, _updates) = collecting().await;
    bench.pass(SECOND).await;
    device.answer_in_segments(4, SECOND / 10);
    let before = bench.link.sent_by_node().len();
    finished(&bench, bench.reading(&[1])).await.unwrap();
    // The request, and what the node says of the segments.
    assert!(bench.link.sent_by_node().len() > before + 1);
    let read = bench.only(Operation::ReadNow);
    let [request] = &read.requests[..] else {
        panic!("{:?}", read.requests);
    };
    assert_eq!(request.outcome, Outcome::Answered);
    let wire = request.wire;
    let service = of(ConfirmedServiceChoice::READ_PROPERTY_MULTIPLE);
    assert_eq!(wire.service, Some(service));
    assert!(wire.transaction.is_some() && wire.error.is_none());
    assert!(wire.request_octets.unwrap() > 0 && wire.answer_octets.unwrap() > 0);
    let round_trip = wire.round_trip.unwrap();
    assert!(round_trip >= 3 * SECOND / 10, "{round_trip:?}");
    let ended = request.ended.monotonic();
    let took = ended.checked_duration_since(request.began.monotonic());
    assert!(took.unwrap() >= round_trip, "{took:?}");
}

/// What each request holds is compared with its frame, in the order in which they went out.
#[tokio::test(start_paused = true)]
async fn a_record_has_the_number_and_the_size_of_its_own_request_and_a_size_only_of_an_answer() {
    let limits = Limits {
        poll_interval: 600 * SECOND,
        longest_probe_wait: 600 * SECOND,
        ..Limits::default()
    };
    let (bench, device, _updates) = collecting_with(limits).await;
    let order = bench.write.apply(write(&bench, 21.0));
    finished(&bench, order).await.unwrap();
    device.refuse_multiple();
    finished(&bench, bench.reading(&[1, 3])).await.unwrap();
    device.stop_answering();
    let read = finished(&bench, bench.reading(&[1])).await;
    assert_eq!(read, Err(CallError::NoAnswer));

    let frames = bench.link.sent_by_node().into_iter();
    let of_a_frame = |frame| match decode_apdu(decode_npdu(frame).unwrap().payload).unwrap() {
        Apdu::ConfirmedRequest(one) => (u32::from(one.invoke_id), one.service_request.len()),
        other => panic!("{other:?}"),
    };
    let sent: Vec<_> = frames.map(of_a_frame).collect();
    let requests: Vec<_> = bench.requests().into_iter().map(|(_, one)| one).collect();
    let wires = requests.iter().map(|one| one.wire);
    let told = wires.map(|wire| {
        let octets = wire.request_octets.unwrap();
        (wire.transaction.unwrap(), octets as usize)
    });
    assert_eq!(told.collect::<Vec<_>>(), sent);

    let (mut refused, mut unanswered, mut read) = (0, 0, 0);
    let write = Some(of(ConfirmedServiceChoice::WRITE_PROPERTY));
    for one in &requests {
        let wire = one.wire;
        match one.outcome {
            Outcome::Refused(_) => refused += 1,
            Outcome::NoAnswer => unanswered += 1,
            // The answer to a write holds nothing.
            Outcome::Answered if wire.service == write => {
                assert_eq!(wire.answer_octets, Some(0));
                continue;
            }
            // The answer to a read repeats the question and adds the value.
            Outcome::Answered => {
                assert!(wire.answer_octets > wire.request_octets, "{one:?}");
                read += 1;
                continue;
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(wire.answer_octets, None, "{one:?}");
    }
    assert!(refused > 0 && unanswered == 1 && read > 3);
}

/// What came of a run with a queue of some size.
struct Run {
    /// What it leaves behind, but for the records of requests.
    left: Vec<String>,
    /// The requests that its calls sent.
    sent: u64,
    /// The records of requests in the log, and those that found the queue full.
    kept: u64,
    unrecorded: u64,
}

/// Reads and losses with a queue that has room for so many records.
async fn with_room_for(exchanges_waiting: usize) -> Run {
    let limits = Limits {
        exchanges_waiting,
        ..Limits::default()
    };
    let (bench, device) = Bench::with_limits(limits).await;
    let _updates = bench.watch(&READ);
    device.refuse_multiple();
    bench.settle().await;
    bench.pass(4 * POLL).await;
    finished(&bench, bench.reading(&[1, 2])).await.unwrap();
    device.stop_answering();
    bench.pass(4 * POLL).await;
    let frames = bench.link.sent_by_node().into_iter();
    let mut left: Vec<_> = frames.map(|frame| format!("{frame:?}")).collect();
    for call in bench.exchanges() {
        let of = (call.cause, call.operation, call.outcome, call.covers);
        left.push(format!("{of:?} {:?} {:?}", call.began, call.ended));
    }
    let health = bench.read.health();
    left.push(format!("{:?}", health.usage));
    Run {
        left,
        sent: bench.exchanges().iter().map(|one| sent_by(one)).sum(),
        kept: bench.requests().len() as u64,
        unrecorded: health.unrecorded,
    }
}

#[tokio::test(start_paused = true)]
async fn a_full_queue_is_counted_and_changes_neither_what_goes_out_nor_when_nor_the_calls() {
    let (narrow, wide) = (with_room_for(1).await, with_room_for(1_024).await);
    assert_eq!(narrow.left, wide.left);
    assert_eq!((wide.kept, wide.unrecorded), (wide.sent, 0));
    assert!(narrow.unrecorded > 5);
    assert_eq!(narrow.kept + narrow.unrecorded, narrow.sent);
}
