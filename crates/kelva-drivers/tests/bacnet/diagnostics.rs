//! What the driver records of its requests, and what it never sends.

use std::collections::BTreeSet;
use std::time::{Duration, UNIX_EPOCH};

use bacnet_encoding::apdu::{Apdu, decode_apdu};
use bacnet_encoding::npdu::decode_npdu;
use bacnet_types::enums::{ConfirmedServiceChoice, PropertyIdentifier, UnconfirmedServiceChoice};
use bacnet_types::primitives::PropertyValue;
use bytes::Bytes;
use kelva_base::id::{ClaimId, PersonId};
use kelva_bench_device::{Instead, Point};
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    CallError, Cause, Covers, DownReason, NotOffered, Operation, Outcome, Principal, ReleaseOrder,
    ScanScope, Spent, Update, Value, Via, Wire, WriteOrder,
};

use crate::support::{
    Bench, INSTANCE, POLL, READ, SECOND, device_id, person, point, samples, values, waiting,
};

#[tokio::test(start_paused = true)]
async fn every_record_names_its_cause_and_each_cause_has_its_own_account() {
    let (bench, _device) = Bench::with_device().await;
    let _updates = bench.watch(&READ);
    bench.settle().await;
    let points = [point(1), point(3)];
    for cause in [Cause::CommandAuthority, person(), person()] {
        let found = bench.read.read_now(&points, cause).await.unwrap();
        assert_eq!(values(&found), [Value::Number(13.0), Value::Boolean(false)]);
        assert!(found.iter().all(|sample| sample.via == Via::CheckRead));
        bench.pass(SECOND).await;
    }
    let records = bench.exchanges();
    let causes: Vec<_> = records.iter().map(|record| record.cause).collect();
    let expected = [
        Cause::Collection,
        Cause::CommandAuthority,
        person(),
        person(),
    ];
    assert_eq!(causes, expected);
    let numbers: Vec<_> = records.iter().map(|record| record.id.get()).collect();
    assert_eq!(numbers, [1, 2, 3, 4]);
    for record in &records {
        assert_eq!(record.device, Some(device_id()));
        assert!(matches!(record.covers, Covers::Call { requests: 1, .. }));
        // Nothing is known of a single request, and nothing is made up.
        assert_eq!(record.wire, Wire::default());
    }
    assert_eq!(records[1].operation, Operation::ReadNow);

    let usage = bench.read.health().usage;
    let exchanges = |spent: Spent| (spent.exchanges, spent.requests);
    assert_eq!(exchanges(usage.collection), (1, 1));
    assert_eq!(exchanges(usage.command_authority), (1, 1));
    assert_eq!(exchanges(usage.diagnose), (2, 2));
}

#[tokio::test(start_paused = true)]
async fn whoever_looks_for_a_fault_gets_a_quarter_of_the_rate_and_collection_goes_on() {
    let limits = Limits {
        requests_per_second: 8,
        ..Limits::default()
    };
    let (bench, _device) = Bench::with_limits(limits).await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;
    let survey = async {
        loop {
            bench.read.read_now(&[point(1)], person()).await.unwrap();
        }
    };
    tokio::select! {
        () = survey => {}
        () = bench.pass(60 * SECOND) => {}
    }
    let usage = bench.read.health().usage;
    assert!(
        (115..=125).contains(&usage.diagnose.requests),
        "{:?}",
        usage.diagnose
    );
    assert!(usage.diagnose.waited > 50 * SECOND);
    assert_eq!(usage.collection.requests, 13);
    assert_eq!(bench.read.health().late_polls, 0);
    // The read that was given up when the survey ended is in the log as well, a moment later.
    bench.settle().await;
    let given_up = bench.exchanges().into_iter();
    let given_up: Vec<_> = given_up
        .filter(|record| record.outcome == Outcome::Abandoned)
        .collect();
    assert_eq!(given_up.len(), 1);
    assert_eq!(given_up[0].cause, person());
}

#[tokio::test(start_paused = true)]
async fn the_exchange_log_holds_its_limit_and_tells_what_was_missed() {
    let limits = Limits {
        exchanges_kept: 10,
        text_octets_kept: 0,
        ..Limits::default()
    };
    let (bench, device) = Bench::with_limits(limits).await;
    let air = Point::SupplyAirTemperature.object();
    let text = PropertyValue::CharacterString("21.5".into());
    device.answer_with(air, PropertyIdentifier::PRESENT_VALUE, Instead::Value(text));
    let _updates = bench.watch(&READ);
    bench.settle().await;
    bench.pass(99 * POLL).await;
    let page = bench.diagnose.exchanges(None, usize::MAX);
    assert_eq!((page.records.len(), page.missed), (10, 90));
    assert!(page.records.iter().all(|record| record.texts.is_empty()));
    let last = page.records[9].id;
    assert_eq!(last.get(), 100);
    let page = bench.diagnose.exchanges(Some(last), usize::MAX);
    assert_eq!((page.records.len(), page.missed), (0, 0));
    let some = bench.diagnose.exchanges(None, 4).records;
    assert_eq!(some.len(), 4);
}

/// What happened in one run of a scenario with a loss, a return and a question from a person.
async fn trace() -> Vec<String> {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    let mut trace = Vec::new();
    for second in 0..120 {
        match second {
            12 => device.stop_answering(),
            47 => device.resume_answering(),
            70 => {
                let found = bench.read.read_now(&[point(2)], person()).await;
                trace.push(format!("{found:?}"));
            }
            80 => bench.link.cut_off_node(),
            90 => bench.link.reconnect_node(),
            _ => {}
        }
        bench.pass(SECOND).await;
        let found = waiting(&mut updates).await;
        trace.extend(found.iter().map(|update| format!("{second} {update:?}")));
    }
    let records = bench.exchanges().into_iter();
    trace.extend(records.map(|record| format!("{record:?}")));
    let frames = bench.link.sent_by_node().into_iter();
    trace.extend(frames.map(|frame| format!("{frame:?}")));
    trace.push(format!("{:?}", bench.read.health()));
    trace
}

#[tokio::test(start_paused = true)]
async fn the_same_scenario_gives_the_same_trace_twice() {
    let first = trace().await;
    assert!(first.len() > 60, "{}", first.len());
    assert!(first.iter().any(|line| line.contains("Down")));
    assert_eq!(first, trace().await);
}

/// The service that a frame asks for, by its number.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Asked {
    Confirmed(u8),
    Unconfirmed(u8),
    Other(String),
}

fn asked(frame: Bytes) -> Asked {
    let frame = decode_npdu(frame).unwrap();
    if frame.is_network_message() {
        return Asked::Other(format!("{frame:?}"));
    }
    match decode_apdu(frame.payload).unwrap() {
        Apdu::ConfirmedRequest(request) => Asked::Confirmed(request.service_choice.to_raw()),
        Apdu::UnconfirmedRequest(request) => Asked::Unconfirmed(request.service_choice.to_raw()),
        other => Asked::Other(format!("{other:?}")),
    }
}

#[tokio::test(start_paused = true)]
async fn whatever_is_asked_of_the_driver_only_reads_and_one_who_is_leave_the_node() {
    let (bench, device) = Bench::with_device().await;
    let updates = bench.watch(&Point::ALL);
    bench.pass(12 * SECOND).await;
    let one = ScanScope::BacnetInstances(INSTANCE..=INSTANCE);
    bench.read.scan(one, Cause::Collection).await.unwrap();
    bench.read.inventory(device_id(), person()).await.unwrap();
    bench
        .read
        .read_now(&[point(1)], Cause::CommandAuthority)
        .await
        .unwrap();

    // The write half is there and sends nothing.
    let claim = ClaimId::mint(UNIX_EPOCH, [1; 10]).unwrap();
    let apply = WriteOrder {
        claim,
        point: point(1),
        value: Value::Boolean(true),
        level: Some(16),
        deadline: bench.now().monotonic().saturating_add(SECOND),
    };
    let release = ReleaseOrder {
        claim,
        point: point(1),
        written: Value::Boolean(true),
        level: Some(16),
    };
    let refused = |call| NotOffered { call };
    assert_eq!(bench.write.apply(apply).await, Err(refused("apply")));
    assert_eq!(bench.write.release(release).await, Err(refused("release")));
    let inspected = bench.write.inspect(point(1)).await;
    assert_eq!(inspected, Err(refused("inspect")));
    let principal = Principal::Person(PersonId::mint(UNIX_EPOCH, [1; 10]).unwrap());
    let tool = bench.diagnose.run_tool("probe", principal).await;
    assert_eq!(tool, Err(refused("run_tool")));
    assert_eq!(bench.diagnose.tap(principal), Err(refused("tap")));

    // A device without ReadPropertyMultiple, a loss, a return, a failed link and the end.
    device.refuse_multiple();
    bench.pass(12 * SECOND).await;
    device.stop_answering();
    bench.pass(60 * SECOND).await;
    device.resume_answering();
    bench.pass(60 * SECOND).await;
    bench.link.cut_off_node();
    bench.pass(12 * SECOND).await;
    bench.link.reconnect_node();
    bench.pass(60 * SECOND).await;
    drop(updates);
    let link = bench.link;
    bench.task.stop().await;
    tokio::time::sleep(Duration::from_secs(60)).await;

    let frames = link.sent_by_node();
    let who_is = Asked::Unconfirmed(UnconfirmedServiceChoice::WHO_IS.to_raw());
    let services: Vec<_> = frames.into_iter().map(asked).collect();
    assert_eq!(services.iter().filter(|one| **one == who_is).count(), 1);
    let found: BTreeSet<_> = services.into_iter().collect();
    let reads = [
        ConfirmedServiceChoice::READ_PROPERTY,
        ConfirmedServiceChoice::READ_PROPERTY_MULTIPLE,
    ];
    let allowed: BTreeSet<_> = reads
        .map(|service| Asked::Confirmed(service.to_raw()))
        .into_iter()
        .chain([who_is])
        .collect();
    assert_eq!(found, allowed);
}

#[tokio::test(start_paused = true)]
async fn a_point_that_is_not_watched_cannot_be_read_now() {
    let (bench, _device) = Bench::with_device().await;
    let _updates = bench.watch(&READ);
    bench.settle().await;
    let sent = bench.link.sent_by_node().len();
    let points = [point(1), point(77)];
    let refused = bench.read.read_now(&points, person()).await;
    assert_eq!(refused.unwrap_err(), CallError::NotWatched(point(77)));
    assert_eq!(bench.read.read_now(&[], person()).await, Ok(vec![]));
    assert_eq!(bench.link.sent_by_node().len(), sent);
}

#[tokio::test(start_paused = true)]
async fn many_reads_at_once_do_not_hold_up_the_news_that_the_device_is_lost() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;
    device.stop_answering();
    let began = bench.now();
    let mut asking = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let read = std::sync::Arc::clone(&bench.read);
        asking.spawn(async move { read.read_now(&[point(1)], person()).await });
    }
    let mut lost = None;
    bench.pass(60 * SECOND).await;
    for update in waiting(&mut updates).await {
        if let Update::Down(down) = update {
            lost = Some(down.at);
        }
    }
    let took = lost
        .unwrap()
        .monotonic()
        .checked_duration_since(began.monotonic())
        .unwrap();
    // 18 seconds without any of them. Each regular read waits for one of them at the most.
    assert!(took <= 27 * SECOND, "{took:?}");

    let mut refused = 0;
    while let Some(read) = asking.join_next().await {
        match read.unwrap().unwrap_err() {
            CallError::NoAnswer => {}
            CallError::DeviceLost(DownReason::NoAnswer { .. }) => refused += 1,
            other => panic!("{other:?}"),
        }
    }
    assert!(refused >= 3, "{refused}");
}

#[tokio::test(start_paused = true)]
async fn a_lost_device_is_not_asked_for_a_read_now_until_it_is_back() {
    let (bench, device) = Bench::with_device().await;
    let _updates = bench.watch(&READ);
    device.stop_answering();
    bench.pass(30 * SECOND).await;
    let sent = bench.link.sent_by_node().len();
    let before = bench.now();
    for cause in [Cause::CommandAuthority, Cause::Collection, person()] {
        let refused = bench.read.read_now(&[point(1)], cause).await;
        assert!(
            matches!(
                refused,
                Err(CallError::DeviceLost(DownReason::NoAnswer { .. }))
            ),
            "{refused:?}"
        );
    }
    assert_eq!(
        (bench.now(), bench.link.sent_by_node().len()),
        (before, sent)
    );
    device.resume_answering();
    bench.pass(60 * SECOND).await;
    let found = bench.read.read_now(&[point(1)], person()).await;
    assert_eq!(values(&found.unwrap()), [Value::Number(13.0)]);
}

#[tokio::test(start_paused = true)]
async fn a_command_does_not_wait_behind_those_who_look_for_a_fault() {
    let (bench, device) = Bench::with_device().await;
    let _updates = bench.watch(&READ);
    bench.settle().await;
    device.answer_after(SECOND);
    let points = [point(1)];
    let slow = || bench.read.read_now(&points, person());
    let began = bench.now().monotonic();
    let command = async {
        let found = bench.read.read_now(&points, Cause::CommandAuthority).await;
        assert!(found.is_ok());
        bench.now().monotonic().checked_duration_since(began)
    };
    let ((), took, ..) = tokio::join!(
        bench.pass(20 * SECOND),
        command,
        slow(),
        slow(),
        slow(),
        slow()
    );
    assert!(took.unwrap() <= 3 * SECOND, "{took:?}");
}
