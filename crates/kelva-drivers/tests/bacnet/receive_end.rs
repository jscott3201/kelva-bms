//! The end of the link's receive side, with the reason that the stack gives for it: while the driver collects,
//! with a call under way, and while the driver closes the link itself.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use bacnet_services::read_property::ReadPropertyRequest;
use bacnet_types::enums::{ConfirmedServiceChoice, PropertyIdentifier};
use kelva_bench_device::InMemoryLink;
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    CallError, DeviceState, DownReason, FailureKind, NetworkState, NotSent, Operation, Outcome,
    Pending, ScanScope, Value, Via, WriteAnswer,
};
use tokio::task::{JoinSet, yield_now};
use tokio::time::timeout;

use crate::orders::{collecting, collecting_with, finished, release, write};
use crate::support::{
    Bench, Closing, INSTANCE, POLL, READ, SECOND, confirmed, device_id, downs, inputs, person,
    point, samples, written,
};

/// Ends the receive side of the node's open port.
type End = fn(&InMemoryLink, &Closing);

/// Every way in which the receive side can end that is not the driver's own, and what the failure says of it.
const ENDS: [(End, &str); 3] = [
    (
        |link, _| link.end_receiving(),
        "its transport stopped receiving by itself",
    ),
    (
        |link, _| link.close_node(),
        "its transport was closed on purpose",
    ),
    (
        |link, closing| {
            closing.panics_when_asked.store(true, Ordering::Relaxed);
            link.end_receiving();
        },
        "the task that takes what it receives has ended",
    ),
];

/// How long a port takes to close here: a part of the time that the driver gives it, and longer than that.
const CLOSINGS: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(60 * 60)];

fn everything() -> ScanScope {
    ScanScope::BacnetInstances(0..=4_194_302)
}

impl Bench {
    fn end(&self, end: End) {
        end(&self.link, &self.closing);
    }

    /// What came of the calls after the first `before`.
    fn outcomes(&self, before: usize) -> Vec<(Operation, Outcome)> {
        let after = self.exchanges().split_off(before);
        let outcomes = after
            .iter()
            .map(|one| (one.operation.unwrap(), one.outcome));
        outcomes.collect()
    }

    /// The next port that ends says why.
    fn mend(&self) {
        let panics = &self.closing.panics_when_asked;
        panics.store(false, Ordering::Relaxed);
    }

    /// Lets time pass until the driver closes its port, which takes `takes`, and ends the receive side then.
    /// Gives the driver time to open another, which works.
    async fn end_while_it_closes(&self, takes: Duration, end: End) {
        *self.closing.takes.lock().unwrap() = takes;
        let before = self.closing.begun.load(Ordering::Relaxed);
        while self.closing.begun.load(Ordering::Relaxed) == before {
            self.pass(SECOND / 20).await;
        }
        self.end(end);
        self.settle().await;
        self.mend();
        self.link.reconnect_node();
        *self.closing.takes.lock().unwrap() = Duration::ZERO;
        self.pass(3 * SECOND).await;
    }
}

#[tokio::test(start_paused = true)]
async fn whatever_ends_the_receive_side_while_the_driver_collects_the_link_has_failed_and_opens_again()
 {
    for (end, reason) in ENDS {
        let (bench, _device, mut updates) = collecting().await;
        samples(&mut updates).await;
        for (restarts, wait) in [(1, 1), (2, 2), (3, 4)] {
            bench.end(end);
            bench.settle().await;
            bench.mend();
            let lost = downs(&mut updates).await;
            assert_eq!(lost.len(), 3, "{reason}");
            assert!(lost.iter().all(|it| it.reason == DownReason::DriverFailed));
            let health = bench.read.health();
            let next_start = wait * SECOND;
            assert_eq!(health.state, NetworkState::Down { next_start }, "{reason}");
            let failure = health.last_failure.unwrap();
            assert_eq!(failure.kind, FailureKind::Link);
            let text = format!("the link no longer receives: {reason}");
            assert_eq!(failure.text, text);

            bench.pass(next_start).await;
            let health = bench.read.health();
            assert_eq!(health.state, NetworkState::Up, "{reason}");
            assert_eq!((health.restarts, health.reopened), (restarts, 0));
            let found = samples(&mut updates).await;
            assert_eq!(found.len(), 3, "{reason}");
            assert!(found.iter().all(|sample| sample.via == Via::FirstRead));
        }
    }
}

/// Why `operation` brought nothing, or not all, and whether a request that writes went out for it.
fn ends_with(bench: &Bench, operation: Operation) -> Pending<'static, (Option<CallError>, bool)> {
    let why = |error| match error {
        NotSent::Unread(error) => Some(error),
        NotSent::LinkFailed(_) => Some(CallError::LinkFailed),
        other => panic!("{other:?}"),
    };
    let order = match operation {
        Operation::Write => bench.write.apply(write(bench, 22.0)),
        Operation::Release => bench.write.release(release(bench, &[21.0])),
        Operation::Inspect => {
            let look = bench.write.inspect(bench.write.place_of(point(1)).unwrap());
            return Box::pin(async move { (look.await.err().and_then(why), false) });
        }
        _ => {
            let read = Arc::clone(&bench.read);
            return Box::pin(async move {
                let error = match operation {
                    Operation::ReadNow => read.read_now(&[point(1)], person()).await.err(),
                    Operation::Scan => read.scan(everything(), person()).await.err(),
                    Operation::Inventory => {
                        let found = read.inventory(device_id(), person()).await;
                        found.map_or_else(Some, |found| found.stopped)
                    }
                    other => panic!("nobody waits for {other:?}"),
                };
                (error, false)
            });
        }
    };
    Box::pin(async move {
        match order.await {
            Ok(report) => (report.after.err(), true),
            Err(error) => (why(error), false),
        }
    })
}

#[tokio::test(start_paused = true)]
async fn what_waits_for_the_device_when_the_receive_side_ends_fails_at_once_and_is_no_miss_of_it() {
    for operation in [
        Operation::Poll,
        Operation::ReadNow,
        Operation::Inventory,
        Operation::Write,
    ] {
        for (end, reason) in ENDS {
            let (bench, device, mut updates) = collecting().await;
            samples(&mut updates).await;
            if operation == Operation::Poll {
                bench.pass(POLL - 2 * SECOND).await;
            }
            device.stop_answering();
            let sent = bench.link.sent_by_node().len();
            let ends = async {
                // The regular read comes in the middle of this, and the others at once.
                bench.pass(5 * SECOND / 2).await;
                let waits = bench.link.sent_by_node().len() == sent + 1;
                assert!(waits, "{operation:?}");
                let before = bench.exchanges().len();
                bench.end(end);
                bench.settle().await;
                let failed = [(operation, Outcome::LinkFailed)];
                assert_eq!(bench.outcomes(before), failed, "{reason}");
            };
            if operation == Operation::Poll {
                // Nobody asks for the regular read, so nobody is told of it.
                ends.await;
            } else {
                let (told, ()) = tokio::join!(ends_with(&bench, operation), ends);
                assert_eq!(told, (Some(CallError::LinkFailed), false), "{operation:?}");
            }
            let lost = downs(&mut updates).await;
            let reasons: Vec<_> = lost.iter().map(|down| down.reason).collect();
            assert_eq!(reasons, [DownReason::DriverFailed; 3], "{operation:?}");
            assert_eq!(bench.device().state, DeviceState::NotAsked, "{operation:?}");
            let health = bench.read.health();
            assert!(matches!(health.state, NetworkState::Down { .. }));
            let failure = health.last_failure.unwrap();
            assert!(failure.text.ends_with(reason), "{failure:?}");
            assert_eq!(written(&bench.link), []);
        }
    }
}

/// The device reads one property at a time here, so a regular read takes many requests, and nearly all of its time
/// goes by while the next one waits for the pace of the network.
#[tokio::test(start_paused = true)]
async fn a_regular_read_that_waits_for_its_pace_when_the_receive_side_ends_has_a_failed_link_too() {
    for (end, reason) in ENDS {
        for tenths in 0..30 {
            let (bench, device, mut updates) = collecting_with(Limits {
                requests_per_second: 1,
                ..Limits::default()
            })
            .await;
            samples(&mut updates).await;
            device.refuse_multiple();
            let sent = bench.link.sent_by_node().len();
            while bench.link.sent_by_node().len() == sent {
                bench.pass(SECOND / 20).await;
            }
            let before = bench.exchanges().len();
            bench.pass(tenths * SECOND / 10).await;
            bench.end(end);
            bench.settle().await;
            let failed = [(Operation::Poll, Outcome::LinkFailed)];
            assert_eq!(bench.outcomes(before), failed, "{tenths} {reason}");
            let lost = downs(&mut updates).await;
            let reasons: Vec<_> = lost.iter().map(|down| down.reason).collect();
            assert_eq!(reasons, [DownReason::DriverFailed; 3], "{tenths} {reason}");

            bench.mend();
            bench.pass(2 * SECOND).await;
            let health = bench.read.health();
            assert_eq!((health.state, health.restarts), (NetworkState::Up, 1));
            let failure = health.last_failure.unwrap();
            assert!(failure.text.ends_with(reason), "{tenths} {failure:?}");
        }
    }
}

/// Each call is cut off at many moments of its whole course, and nearly all of these are in a wait for the pace.
/// An order says that a request went out if and only if one did.
#[tokio::test(start_paused = true)]
async fn whoever_waits_for_the_pace_when_the_receive_side_ends_is_told_at_once_that_the_link_failed()
 {
    for (operation, at_least) in [
        (Operation::ReadNow, 15),
        (Operation::Inventory, 60),
        (Operation::Scan, 10),
        (Operation::Inspect, 15),
        (Operation::Write, 35),
        (Operation::Release, 35),
    ] {
        for (end, reason) in ENDS {
            let (mut cut, mut cut_after_the_write) = (0, 0);
            // The inventory goes on for longer than that.
            for quarters in 0..60 {
                let limits = Limits {
                    poll_interval: 600 * SECOND,
                    longest_probe_wait: 600 * SECOND,
                    requests_per_second: 1,
                    ..Limits::default()
                };
                let (bench, device, _updates) = collecting_with(limits).await;
                if operation == Operation::Release {
                    let order = bench.write.apply(write(&bench, 21.0));
                    finished(&bench, order).await.unwrap();
                }
                device.refuse_multiple();
                let (before, frames) = (bench.exchanges().len(), written(&bench.link).len());
                let call = tokio::spawn(ends_with(&bench, operation));
                bench.pass(quarters * SECOND / 4).await;
                if call.is_finished() {
                    break;
                }
                bench.end(end);
                bench.settle().await;
                let at = format!("{operation:?} {quarters} {reason}");
                assert!(call.is_finished(), "{at}");
                let (error, has_written) = call.await.unwrap();
                let frames = written(&bench.link).len() - frames;
                assert_eq!(frames, usize::from(has_written), "{at}");
                let ended = bench.exchanges().split_off(before);
                let last = ended.last().unwrap();
                assert_eq!(last.operation, Some(operation), "{at}");
                let was_abandoned = ended.iter().any(|one| one.outcome == Outcome::Abandoned);
                assert!(!was_abandoned, "{at}");
                // The slot was read after the write, and only the flags of its value were still to come.
                if error.is_none() && operation == Operation::Write {
                    assert_eq!(last.outcome, Outcome::Answered, "{at}");
                    continue;
                }
                assert_eq!(error, Some(CallError::LinkFailed), "{at}");
                // The device had taken the write, and said so.
                let took_it = Outcome::AnsweredInPart { problems: 1 };
                let is_told =
                    last.outcome == Outcome::LinkFailed || (has_written && last.outcome == took_it);
                assert!(is_told, "{at} {:?}", last.outcome);
                cut += 1;
                cut_after_the_write += frames;
            }
            assert!(cut >= at_least, "{operation:?} {cut}");
            let writes = matches!(operation, Operation::Write | Operation::Release);
            assert_eq!(cut_after_the_write >= 10, writes, "{operation:?}");
        }
    }
}

/// What `call` gives when the link ends while it waits for its next turn. Two others of the same cause stand in that
/// line `after` so long. The first has the turn then, and when it is the turn of `call`, the driver has closed the link.
async fn cut_off_in_line<V: Send + 'static>(
    bench: &Bench,
    after: Duration,
    end: End,
    call: Pending<'static, V>,
) -> V {
    let call = tokio::spawn(call);
    bench.pass(after).await;
    let first = tokio::spawn(ends_with(bench, Operation::ReadNow));
    let _second = tokio::spawn(ends_with(bench, Operation::ReadNow));
    bench.pass(SECOND).await;
    assert!(!call.is_finished());
    bench.end(end);
    bench.settle().await;
    assert_eq!(first.await.unwrap().0, Some(CallError::LinkFailed));
    assert!(call.is_finished());
    call.await.unwrap()
}

/// It waits after the facts, after the list, or between two facts when they took too long in one request.
#[tokio::test(start_paused = true)]
async fn an_inventory_that_waits_between_two_questions_when_the_receive_side_ends_has_a_failed_link_too()
 {
    let limits = Limits {
        request_timeout: 2 * SECOND,
        longest_call: 2 * SECOND,
        ..Limits::default()
    };
    let asked = |outcome| (Operation::Inventory, outcome);
    let (answered, slow) = (asked(Outcome::Answered), asked(Outcome::Abandoned));
    for (halves, own) in [(1, vec![answered]), (3, vec![answered; 2]), (3, vec![slow])] {
        for (end, reason) in ENDS {
            let (bench, device, _updates) = collecting_with(limits).await;
            device.answer_after(SECOND);
            if own == [slow] {
                device.refuse_multiple();
            }
            let call = ends_with(&bench, Operation::Inventory);
            let (told, _) = cut_off_in_line(&bench, halves * SECOND / 2, end, call).await;
            assert_eq!(told, Some(CallError::LinkFailed), "{own:?} {reason}");
            let mut outcomes = bench.outcomes(1);
            outcomes.retain(|one| *one != (Operation::ReadNow, Outcome::LinkFailed));
            assert_eq!(outcomes, own, "{reason}");
        }
    }
}

/// So many points take two requests.
#[tokio::test(start_paused = true)]
async fn a_read_now_that_waits_between_two_requests_when_the_receive_side_ends_has_a_failed_link_too()
 {
    for (end, reason) in ENDS {
        let (bench, device) = Bench::with_device().await;
        let _updates = bench.read.watch(inputs(20)).unwrap();
        bench.pass(SECOND).await;
        device.answer_after(SECOND);
        let (read, points) = (Arc::clone(&bench.read), Vec::from_iter((1..=20).map(point)));
        let call = Box::pin(async move { read.read_now(&points, person()).await });
        let told = cut_off_in_line(&bench, SECOND / 2, end, call).await;
        assert_eq!(told, Err(CallError::LinkFailed), "{reason}");
    }
}

/// The stack notes the end and then fails what is open. Between the two the driver may look, on another thread. That
/// it looks once more then has its test without chance beside the loop, in `network.rs`: here it seldom comes to that.
/// This one holds that with the real stack and real threads no read is given up, and each is told of the failed link.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn on_several_threads_a_regular_read_under_way_when_the_receive_side_ends_has_a_failed_link()
{
    let mut busy = JoinSet::new();
    for _ in 0..8 {
        busy.spawn(async {
            loop {
                yield_now().await;
            }
        });
    }
    let rounds = async {
        for round in 0..50 {
            let (bench, device) = Bench::with_device().await;
            device.stop_answering();
            let _updates = bench.watch(&READ);
            while bench.link.sent_by_node().is_empty() {
                yield_now().await;
            }
            bench.link.end_receiving();
            while !matches!(bench.read.health().state, NetworkState::Down { .. }) {
                yield_now().await;
            }
            let failed = [(Operation::Poll, Outcome::LinkFailed)];
            assert_eq!(bench.outcomes(0), failed, "{round}");
        }
    };
    timeout(60 * SECOND, rounds).await.unwrap();
}

/// The device refuses its whole list and gives the elements one by one. Where the link ends under one of them, that
/// is why there is no inventory, and not what the device said before.
#[tokio::test(start_paused = true)]
async fn an_inventory_element_by_element_whose_link_ends_is_a_failed_link_and_no_refusal() {
    // The first of these is the number of the others, and the last one is the last in the list.
    for element in [0, 1, 6] {
        for (end, reason) in ENDS {
            let (bench, device) = Bench::with_device().await;
            device.withhold_whole_list();
            device.answer_after(SECOND / 5);
            let inventory = tokio::spawn(ends_with(&bench, Operation::Inventory));
            while asked_for_element(&bench.link) != Some(element) {
                assert!(!inventory.is_finished());
                bench.pass(SECOND / 20).await;
            }
            bench.end(end);
            bench.settle().await;
            assert!(inventory.is_finished(), "{element} {reason}");
            let (error, _) = inventory.await.unwrap();
            assert_eq!(error, Some(CallError::LinkFailed), "{element} {reason}");
            let failed = (Operation::Inventory, Outcome::LinkFailed);
            assert_eq!(bench.outcomes(0).pop(), Some(failed), "{element} {reason}");
        }
    }
}

/// The element of the list of objects that the last request of the node is for.
fn asked_for_element(link: &InMemoryLink) -> Option<u32> {
    let (service, request) = confirmed(link.sent_by_node().pop()?)?;
    if service != ConfirmedServiceChoice::READ_PROPERTY {
        return None;
    }
    let asked = ReadPropertyRequest::decode(&request).unwrap();
    let is_list = asked.property_identifier == PropertyIdentifier::OBJECT_LIST;
    asked.property_array_index.filter(|_| is_list)
}

/// The write has reached the device by then, so nobody may say that it was not sent, and nobody sends it again.
#[tokio::test(start_paused = true)]
async fn an_order_whose_answer_is_cut_off_is_sent_once_and_the_slot_says_over_the_new_link_what_came_of_it()
 {
    for is_release in [false, true] {
        for (end, reason) in ENDS {
            let (bench, device, _updates) = collecting().await;
            if is_release {
                let written = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
                assert_eq!(written.unwrap().answer, WriteAnswer::Accepted);
            }
            device.answer_after(SECOND / 2);
            let before = written(&bench.link).len();
            let order = if is_release {
                bench.write.release(release(&bench, &[21.0]))
            } else {
                bench.write.apply(write(&bench, 21.0))
            };
            let order = tokio::spawn(order);
            // The slot was read, and the request waits at the device.
            bench.pass(SECOND * 3 / 4).await;
            assert_eq!(written(&bench.link).len(), before + 1, "{reason}");
            bench.end(end);
            bench.settle().await;
            bench.mend();
            assert!(order.is_finished(), "{reason}");
            let report = order.await.unwrap().unwrap();
            assert!(report.taken);
            assert_eq!(report.answer, WriteAnswer::Nothing, "{reason}");
            assert_eq!(report.after, Err(CallError::LinkFailed), "{reason}");

            bench.pass(10 * SECOND).await;
            assert_eq!(bench.read.health().state, NetworkState::Up);
            let place = bench.write.place_of(point(1)).unwrap();
            let levels = finished(&bench, bench.write.inspect(place)).await.unwrap();
            let held = (!is_release).then_some(Ok(Value::Number(21.0)));
            assert_eq!(levels.at(Some(8)), held.as_ref(), "{reason}");
            assert_eq!(written(&bench.link).len(), before + 1, "{reason}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_end_that_comes_while_the_driver_stops_is_no_failure() {
    for takes in CLOSINGS {
        for (end, reason) in ENDS {
            let (bench, _device, _updates) = collecting().await;
            *bench.closing.takes.lock().unwrap() = takes;
            let stopped = tokio::spawn(bench.task.stop());
            while bench.closing.begun.load(Ordering::Relaxed) == 0 {
                yield_now().await;
            }
            end(&bench.link, &bench.closing);
            stopped.await.unwrap();
            let health = bench.read.health();
            assert_eq!(health.state, NetworkState::Stopped, "{reason}");
            let failures = (health.last_failure, health.restarts);
            assert_eq!(failures, (None, 0), "{reason}");
        }
    }
}

/// The stop is asked for this many steps of the other tasks after the end, or before it.
#[tokio::test(start_paused = true)]
async fn an_end_at_any_moment_around_the_stop_is_no_failure_once_the_stop_was_asked_for() {
    for steps in -12_i32..=12 {
        for (end, reason) in ENDS {
            let (bench, _device, _updates) = collecting().await;
            if steps >= 0 {
                bench.end(end);
            }
            for _ in 0..steps {
                yield_now().await;
            }
            let before = bench.read.health();
            let stopped = tokio::spawn(bench.task.stop());
            for _ in steps..0 {
                yield_now().await;
            }
            if steps < 0 {
                end(&bench.link, &bench.closing);
            }
            stopped.await.unwrap();
            let health = bench.read.health();
            assert_eq!(health.state, NetworkState::Stopped, "{reason}");
            assert_eq!(health.last_failure, before.last_failure, "{steps} {reason}");
        }
    }
}

/// The driver closes the old link after a failure. That one is told, and no other comes with the close.
#[tokio::test(start_paused = true)]
async fn an_end_that_comes_while_the_driver_closes_a_failed_link_is_no_second_failure() {
    for takes in CLOSINGS {
        for (end, reason) in ENDS {
            let (bench, _device, _updates) = collecting().await;
            bench.link.cut_off_node();
            bench.end_while_it_closes(takes, end).await;
            let health = bench.read.health();
            assert_eq!(health.state, NetworkState::Up, "{reason}");
            assert_eq!(health.restarts, 1, "{reason}");
            let failure = health.last_failure.unwrap();
            assert!(failure.text.contains("cut the node off"), "{failure:?}");
        }
    }
}

/// The driver closes a link over which the device is silent, and opens another.
#[tokio::test(start_paused = true)]
async fn an_end_that_comes_while_the_driver_closes_a_silent_link_is_no_failure() {
    let limits = Limits {
        longest_probe_wait: 10 * SECOND,
        ..Limits::default()
    };
    for takes in CLOSINGS {
        for (end, reason) in ENDS {
            let (bench, device, _updates) = collecting_with(limits).await;
            device.stop_answering();
            bench.end_while_it_closes(takes, end).await;
            let health = bench.read.health();
            assert_eq!((health.reopened, health.restarts), (1, 0), "{reason}");
            assert_eq!(health.last_failure, None, "{reason}");

            device.resume_answering();
            bench.pass(11 * SECOND).await;
            assert_eq!(bench.device().state, DeviceState::Online, "{reason}");
            assert_eq!(bench.read.health().restarts, 0, "{reason}");
        }
    }
}

/// The first of these is a scan that runs to its end, which shows what the others had found.
#[tokio::test(start_paused = true)]
async fn a_scan_whose_link_ends_fails_at_once_whether_it_had_an_answer_or_not() {
    for answers in [0, 1] {
        for end in std::iter::once(None).chain(ENDS.map(Some)) {
            let bench = Bench::new(Limits::default());
            let _device = match answers {
                0 => None,
                _ => Some(bench.start_device(INSTANCE).await),
            };
            bench.settle().await;
            let scan = tokio::spawn({
                let read = Arc::clone(&bench.read);
                async move { read.scan(everything(), person()).await }
            });
            bench.pass(SECOND).await;
            assert!(!scan.is_finished());
            let Some((end, reason)) = end else {
                let found = finished(&bench, Box::pin(scan)).await.unwrap();
                assert_eq!(found.unwrap().len(), answers);
                continue;
            };
            bench.end(end);
            bench.settle().await;
            assert!(scan.is_finished(), "{reason}");
            let told = scan.await.unwrap();
            assert_eq!(told, Err(CallError::LinkFailed), "{answers} {reason}");
            let failed = (Operation::Scan, Outcome::LinkFailed);
            assert_eq!(bench.outcomes(0).pop(), Some(failed), "{reason}");
        }
    }
}

/// The driver closes the link then, and the scan that is under way cannot hear the rest.
#[tokio::test(start_paused = true)]
async fn a_scan_under_way_when_the_link_fails_for_another_reason_fails_too() {
    let (bench, _device) = Bench::with_device().await;
    let _updates = bench.watch(&READ);
    bench.pass(POLL - SECOND).await;
    let scan = bench.read.scan(everything(), person());
    let ((), failed) = tokio::join!(
        async {
            bench.settle().await;
            bench.link.cut_off_node();
            bench.pass(2 * SECOND).await;
        },
        scan
    );
    assert_eq!(failed, Err(CallError::LinkFailed));
}
