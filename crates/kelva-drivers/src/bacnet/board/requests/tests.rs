#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::time::UNIX_EPOCH;

use bacnet_client::client::{BACnetClient, ClientConfig, ClientOptions, RequestSettings};
use bacnet_ops::limits::records::caller_records;
use bacnet_ops::limits::{RequestLimits, charged};
use bacnet_ops::{Device, PropertyRef};
use bacnet_types::enums::{AbortReason, ErrorClass, ErrorCode, PropertyIdentifier, RejectReason};
use kelva_base::clock::SimulatedClock;
use kelva_bench_device::{DeviceOptions, Flaw, InMemoryLink, Point, SimulatedDevice};
use tokio::time::timeout;

use super::*;
use crate::bacnet::board::Board;
use crate::bacnet::board::signs::{Unanswered, Word};
use crate::bacnet::board::tests::{answer, board, board_with};
use crate::bacnet::connection::Connection;
use crate::bacnet::settings::Limits;
use crate::contract::{BacnetError, Exchange};

const SECOND: Duration = Duration::from_secs(1);

fn records(board: &Board) -> Vec<Arc<Exchange>> {
    board.log.page(None, usize::MAX).records
}

/// A request that ended with `outcome` at the configured device, on `account`.
fn heard(board: &Board, account: Option<&Arc<Account>>, outcome: Outcome) -> Heard {
    Heard {
        account: account.cloned(),
        origin: Origin::Asked,
        device: Some(board.settings.device),
        took: Duration::ZERO,
        at: Instant::now(),
        reads_one: false,
        outcome,
        wire: Wire::default(),
    }
}

#[test]
fn every_ending_of_the_stack_has_its_word_in_the_log() {
    let refused = |error| Outcome::Refused(ProtocolError::Bacnet(error));
    let failed = |cause| stack::Outcome::Failed { cause };
    let aborted = |by| stack::Outcome::Abort {
        reason: AbortReason::OUT_OF_RESOURCES,
        by,
    };
    let (class, code) = (ErrorClass::PROPERTY, ErrorCode::WRITE_ACCESS_DENIED);
    let reason = RejectReason::UNRECOGNIZED_SERVICE;
    let [answered, in_segments] = [false, true].map(|segmented| stack::Outcome::Answered {
        ack: stack::AckKind::Complex,
        segmented,
    });
    for (ended, expected) in [
        (answered, Outcome::Answered),
        (in_segments, Outcome::Answered),
        (stack::Outcome::Sent, Outcome::Sent),
        (
            stack::Outcome::Error { class, code },
            refused(BacnetError::Error { class: 2, code: 40 }),
        ),
        (
            stack::Outcome::Reject { reason },
            refused(BacnetError::Reject(9)),
        ),
        (aborted(AbortedBy::Peer), refused(BacnetError::Abort(9))),
        (aborted(AbortedBy::Client), Outcome::Unreadable),
        (aborted(AbortedBy::Unknown), Outcome::Other),
        (stack::Outcome::Timeout, Outcome::NoAnswer),
        (failed(FailureCause::RouterRefused), Outcome::NoRoute),
        (failed(FailureCause::WrongAck), Outcome::Unreadable),
        (failed(FailureCause::Stopped), Outcome::LinkFailed),
        (failed(FailureCause::ReceiveEnded), Outcome::LinkFailed),
        (
            failed(FailureCause::InitiationDisabled),
            Outcome::LinkFailed,
        ),
        (failed(FailureCause::Link), Outcome::LinkFailed),
        (failed(FailureCause::Other), Outcome::Other),
    ] {
        for is_handed in [false, true] {
            for service in [READ_PROPERTY, WRITE_PROPERTY] {
                let word = outcome_of(ended, service, Some(0), is_handed);
                assert_eq!(word, expected, "{ended:?} {service:?}");
            }
        }
    }
    // Only the gate knows whether the link had the frame of a write, and it says nothing of a read. With a transaction
    // number a request that was given up may be out too. The number 0 is one.
    let (not_sent, cancelled) = (stack::Outcome::NotSent, stack::Outcome::Cancelled);
    for (ended, transaction, is_handed, a_write, a_read) in [
        (not_sent, Some(0), false, Outcome::NotSent, Outcome::NotSent),
        (not_sent, None, false, Outcome::NotSent, Outcome::NotSent),
        (
            not_sent,
            Some(0),
            true,
            Outcome::LinkFailed,
            Outcome::NotSent,
        ),
        (not_sent, None, true, Outcome::LinkFailed, Outcome::NotSent),
        (cancelled, None, false, Outcome::NotSent, Outcome::NotSent),
        (cancelled, None, true, Outcome::LinkFailed, Outcome::NotSent),
        (
            cancelled,
            Some(0),
            false,
            Outcome::Abandoned,
            Outcome::Abandoned,
        ),
        (
            cancelled,
            Some(0),
            true,
            Outcome::Abandoned,
            Outcome::Abandoned,
        ),
    ] {
        let of = |service| outcome_of(ended, service, transaction, is_handed);
        let words = (of(WRITE_PROPERTY), of(READ_PROPERTY));
        assert_eq!(
            words,
            (a_write, a_read),
            "{ended:?} {transaction:?} {is_handed}"
        );
    }
}

#[test]
fn a_request_took_its_round_trip_and_both_of_its_waits() {
    let (one, two, four) = (Some(SECOND), Some(2 * SECOND), 4 * SECOND);
    for (waited, round_trip, limits_waited, took) in [
        (four, one, two, 7 * SECOND),
        (four, None, None, four),
        (Duration::ZERO, one, None, SECOND),
        (Duration::ZERO, None, two, 2 * SECOND),
        (Duration::MAX, one, two, Duration::MAX),
    ] {
        assert_eq!(took_by(waited, round_trip, limits_waited), took);
    }
}

#[test]
fn a_station_is_the_device_only_with_its_address_on_its_network() {
    let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
    let here = InMemoryLink::DEVICE_MAC;
    let mut neighbour = here;
    neighbour[5] ^= 1;
    let device = Some(board.settings.device);
    for (network, mac, expected) in [
        (0, here, device),
        (0, neighbour, None),
        (7, here, None),
        (7, neighbour, None),
    ] {
        let destination = stack::Destination::Station {
            network,
            mac: mac.as_slice().into(),
            router: None,
        };
        assert_eq!(
            board.requests.device_at(&destination),
            expected,
            "{destination:?}"
        );
    }
    let everybody = stack::Destination::LocalBroadcast;
    assert_eq!(board.requests.device_at(&everybody), None);
}

#[test]
fn the_account_says_whose_a_request_is_and_then_the_origin() {
    let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
    let device = Some(board.settings.device);
    let (hub, nobody) = (Arc::default(), Arc::default());
    let signs = board.requests.hub_began(&hub, board.settings.device);
    let call = board.begin(device, Cause::CommandAuthority, Operation::Write);
    let scan = board.begin(None, Cause::Collection, Operation::Scan);
    let origins = [
        (stack::Origin::Caller, Origin::Asked),
        (stack::Origin::CovRenewal, Origin::Renewal),
        (stack::Origin::WatchPoll, Origin::Poll),
        (stack::Origin::WatchCheck, Origin::Check),
    ];
    for (of_the_stack, origin) in origins {
        assert_eq!(origin_of(of_the_stack), origin);
        // Who, and the call, the cause, the operation and the device that its record has.
        let collection = (Asker::Stack(origin), Cause::Collection, None, device);
        let accounts = [
            (Some(&hub), collection),
            (None, collection),
            (Some(&nobody), collection),
            (
                Some(call.account()),
                (
                    Asker::Call(call.id()),
                    Cause::CommandAuthority,
                    Some(Operation::Write),
                    device,
                ),
            ),
            (
                Some(scan.account()),
                (
                    Asker::Call(scan.id()),
                    Cause::Collection,
                    Some(Operation::Scan),
                    None,
                ),
            ),
        ];
        for (account, (by, cause, operation, device)) in accounts {
            let at = Instant::now();
            board.requests.heard(Heard {
                origin,
                at,
                ..heard(&board, account, Outcome::Answered)
            });
            let record = records(&board).pop().unwrap();
            assert_eq!(record.covers, Covers::Request { by });
            let of = (record.cause, record.operation, record.device);
            assert_eq!(of, (cause, operation, device), "{by:?}");
            // Only the hub's own requests are signs for it.
            let is_of_the_hub = account.is_some_and(|account| Arc::ptr_eq(account, &hub));
            let is_noted = signs.last().is_some_and(|told| told.at == at);
            assert_eq!(is_noted, is_of_the_hub, "{by:?}");
        }
    }
    // A station that the driver has no name for is no sign of the device.
    let before = signs.last();
    board.requests.heard(Heard {
        device: None,
        ..heard(&board, Some(&hub), Outcome::NoAnswer)
    });
    assert_eq!(signs.last(), before);
    assert_eq!(records(&board).pop().unwrap().device, None);
}

#[test]
fn an_account_is_let_go_of_when_its_call_ends() {
    let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
    for number in 1..=1_000 {
        let call = board.begin(None, Cause::Collection, Operation::Scan);
        assert_eq!(call.id().get(), number);
        assert_eq!(board.requests.accounts().len(), 1);
        drop(call);
        assert_eq!(board.requests.accounts().len(), 0);
    }
}

#[test]
fn a_request_began_before_its_waits_and_its_round_trip_and_a_late_one_has_its_own_time() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH + 100 * SECOND);
    let board = board(&clock);
    for took in [SECOND, 5 * SECOND, Duration::ZERO] {
        clock.advance(10 * SECOND);
        board.requests.heard(Heard {
            took,
            ..heard(&board, None, Outcome::Answered)
        });
        let now = clock.clock().now();
        let record = records(&board).pop().unwrap();
        assert_eq!((record.began, record.ended), (now.before(took), now));
    }
    // Of several requests at once the first has the waits of them all. None began before its call.
    let call = board.begin(None, Cause::Collection, Operation::Scan);
    let call_began = clock.clock().now();
    clock.advance(SECOND);
    for (took, began) in [
        (5 * SECOND, call_began),
        (SECOND / 2, clock.clock().now().before(SECOND / 2)),
    ] {
        board.requests.heard(Heard {
            took,
            ..heard(&board, Some(call.account()), Outcome::Answered)
        });
        assert_eq!(records(&board).pop().unwrap().began, began);
    }
    // It took longer than the clock has run.
    board.requests.heard(Heard {
        took: Duration::MAX,
        ..heard(&board, None, Outcome::Answered)
    });
    let record = records(&board).pop().unwrap();
    assert_eq!(record.began.monotonic().since_origin(), Duration::ZERO);
}

#[test]
fn a_full_queue_changes_neither_the_signs_of_a_hub_nor_the_records_and_costs_of_calls() {
    let limits = Limits {
        exchanges_waiting: 2,
        ..Limits::default()
    };
    let board = board_with(&SimulatedClock::starting_at(UNIX_EPOCH), limits);
    let hub = Arc::default();
    let signs = board.requests.hub_began(&hub, board.settings.device);
    answer(&board);
    for _ in 0..5 {
        board
            .requests
            .heard(heard(&board, Some(&hub), Outcome::NoAnswer));
    }
    assert_eq!(signs.unanswered().in_a_row, 5);
    answer(&board);
    let health = board.health();
    assert_eq!(
        (health.unrecorded, health.usage.collection.exchanges),
        (3, 2)
    );
    let calls = |covers| matches!(covers, Covers::Call { .. });
    let calls: Vec<_> = records(&board)
        .iter()
        .map(|one| calls(one.covers))
        .collect();
    assert_eq!(calls, [true, false, false, true]);
}

#[test]
fn whoever_reads_the_health_makes_room_in_the_queue() {
    let limits = Limits {
        exchanges_waiting: 2,
        ..Limits::default()
    };
    let board = board_with(&SimulatedClock::starting_at(UNIX_EPOCH), limits);
    for _ in 0..3 {
        for _ in 0..2 {
            board.requests.heard(heard(&board, None, Outcome::Answered));
        }
        assert_eq!(board.health().unrecorded, 0);
    }
    assert_eq!(records(&board).len(), 6);
}

/// The task of the network goes on without the lock of the board, and the copy of the health has the count.
#[tokio::test(start_paused = true)]
async fn the_task_of_the_network_empties_the_queue_once_a_second_whoever_has_the_board() {
    let limits = Limits {
        exchanges_waiting: 2,
        ..Limits::default()
    };
    let board = board_with(&SimulatedClock::starting_at(UNIX_EPOCH), limits);
    let asks = async {
        for turn in 1..=5 {
            tokio::time::sleep(SECOND / 2).await;
            let hangs = board.state.lock().unwrap();
            for _ in 0..3 {
                board.requests.heard(heard(&board, None, Outcome::Answered));
            }
            drop(hangs);
            assert_eq!(board.log.dropped(), turn);
            tokio::time::sleep(SECOND / 2 + SECOND / 10).await;
            assert_eq!(board.health_copy().health.unrecorded, turn);
            tokio::time::sleep(SECOND - SECOND / 10).await;
        }
    };
    tokio::select! {
        never = board.leave_copies() => match never {},
        () = asks => {}
    }
    assert_eq!(records(&board).len(), 10);
}

/// The client of the driver never holds a request back by itself. This one does, for two seconds after the last.
#[tokio::test(start_paused = true)]
async fn a_request_that_the_client_held_back_took_that_long_and_was_not_sent_if_it_was_given_up_there()
 {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    clock.advance(100 * SECOND);
    let board = board(&clock);
    let link = InMemoryLink::new();
    let _device = SimulatedDevice::start_on(&link, DeviceOptions::default())
        .await
        .unwrap();
    let sink = Sink::new(Arc::clone(&board.requests), Arc::default());
    let options = ClientOptions::default().with_request_records(caller_records(Arc::new(sink)));
    let config = ClientConfig {
        requests: RequestSettings::new().with_min_request_interval(2 * SECOND),
        ..ClientConfig::default()
    };
    let client = BACnetClient::start_with_options(config, link.node_port(), options);
    let client = client.await.unwrap();
    let air = Point::SupplyAirTemperature.object();
    for (longest, outcome, is_sent, took) in [
        (5 * SECOND, Outcome::Answered, true, Duration::ZERO),
        (SECOND / 2, Outcome::NotSent, false, SECOND / 2),
        (5 * SECOND, Outcome::Answered, true, 3 * SECOND / 2),
    ] {
        let value = PropertyIdentifier::PRESENT_VALUE;
        let read = client.read_property(&InMemoryLink::DEVICE_MAC, air, value, None);
        let _ = timeout(longest, read).await;
        let record = records(&board).pop().unwrap();
        assert_eq!(record.outcome, outcome);
        assert_eq!(record.wire.transaction.is_some(), is_sent);
        let (began, ended) = (record.began.monotonic(), record.ended.monotonic());
        let found = ended.checked_duration_since(began).unwrap();
        // The timer of Tokio has whole milliseconds.
        assert!(found.abs_diff(took) < SECOND / 50, "{found:?} {took:?}");
    }
}

/// A device on a link, and a hub that asks it. Its requests are made here as the hub of the stack makes them: on its
/// own account.
struct HubOnALink {
    board: Board,
    connection: Connection<kelva_bench_device::NodePort>,
    device: SimulatedDevice,
    hub: Arc<Account>,
    signs: Arc<Signs>,
}

impl HubOnALink {
    async fn new() -> Self {
        let limits = Limits {
            requests_per_second: 1_000,
            ..Limits::default()
        };
        let clock = SimulatedClock::starting_at(UNIX_EPOCH);
        let board = board_with(&clock, limits);
        let link = InMemoryLink::new();
        let options = DeviceOptions {
            instance: 1001,
            clock: None,
        };
        let device = SimulatedDevice::start_on(&link, options).await.unwrap();
        let limits = Arc::new(RequestLimits::new(limits.requests_per_second));
        let connection = Connection::open(link.node_port(), &board, limits);
        let connection = connection.await.unwrap();
        let hub = Arc::default();
        let signs = board.requests.hub_began(&hub, board.settings.device);
        Self {
            board,
            connection,
            device,
            hub,
            signs,
        }
    }

    /// Asks for two properties at once on the account of the hub, and gives the records that this brings.
    async fn ask(&self, longest: Duration) -> Vec<Arc<Exchange>> {
        let before = records(&self.board).len();
        let air = Point::SupplyAirTemperature.object();
        let wanted = [PropertyIdentifier::PRESENT_VALUE, PropertyIdentifier::UNITS];
        let wanted = wanted.map(|property| PropertyRef::new(air, property));
        let asked = self.connection.device.read_many(wanted.to_vec());
        let _ = timeout(longest, charged(Arc::clone(&self.hub), asked)).await;
        records(&self.board).split_off(before)
    }
}

#[tokio::test(start_paused = true)]
async fn the_signs_tell_a_read_of_one_property_and_leave_out_another_station() {
    let bench = HubOnALink::new().await;
    let air = Point::SupplyAirTemperature.object();
    let value = PropertyRef::new(air, PropertyIdentifier::PRESENT_VALUE);
    let on_the_hub = async |device: &Device<_>| {
        let asked = charged(Arc::clone(&bench.hub), device.read(value));
        timeout(60 * SECOND, asked).await.unwrap().is_ok()
    };
    assert!(on_the_hub(&bench.connection.device).await);
    assert!(bench.signs.last().unwrap().reads_one);
    assert_eq!(bench.ask(5 * SECOND).await[0].outcome, Outcome::Answered);
    assert!(!bench.signs.last().unwrap().reads_one);

    // Nobody is at the other station.
    let (before, mut neighbour) = (bench.signs.last(), InMemoryLink::DEVICE_MAC);
    neighbour[5] ^= 1;
    let client = &bench.connection.client;
    client.low_level().add_device(77, &neighbour).await.unwrap();
    let neighbour = DeviceAddress::local(&neighbour).unwrap();
    let neighbour = client.device(neighbour).await.unwrap();
    assert!(!on_the_hub(&neighbour).await);
    let record = records(&bench.board).pop().unwrap();
    assert_eq!((record.outcome, record.device), (Outcome::NoAnswer, None));
    assert_eq!(bench.signs.last(), before);
    assert_eq!(bench.signs.unanswered(), Unanswered::default());
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_cannot_be_put_together_is_unreadable_and_says_that_the_device_is_there() {
    for flaw in [Flaw::FirstNumber, Flaw::ErrorInside] {
        let bench = HubOnALink::new().await;
        bench.device.stop_answering();
        for silent in 1..=3 {
            let asked = bench.ask(60 * SECOND).await;
            assert_eq!(asked.len(), 1);
            assert_eq!(asked[0].outcome, Outcome::NoAnswer);
            assert_eq!(bench.signs.unanswered().in_a_row, silent);
            assert_eq!(bench.signs.last().unwrap().word, Word::NoAnswer);
        }
        bench.device.resume_answering();
        bench.device.answer_in_flawed_segments(3, SECOND / 10, flaw);
        let asked = bench.ask(60 * SECOND).await;
        let first = &asked[0];
        assert_eq!(first.outcome, Outcome::Unreadable, "{flaw:?}");
        assert_eq!((first.operation, first.cause), (None, Cause::Collection));
        let by = Asker::Stack(Origin::Asked);
        assert_eq!(first.covers, Covers::Request { by });
        assert_eq!(first.device, Some(bench.board.settings.device));
        // The stack does not give the node's own abort as an error of the device.
        assert_eq!(first.wire.error, None);
        assert_eq!(bench.signs.unanswered(), Unanswered::default());
        let told = bench.signs.last_but_silence().unwrap();
        assert_eq!(told.word, Word::Answered, "{flaw:?}");
    }
}

/// The time of the signs is the stack's, and the clock of the node stands still here.
#[tokio::test(start_paused = true)]
async fn a_request_that_is_dropped_still_finds_its_account_and_is_no_sign_of_the_device() {
    let bench = HubOnALink::new().await;
    let asked_at = tokio::time::Instant::now().into_std();
    bench.device.answer_after(SECOND);
    assert_eq!(bench.ask(5 * SECOND).await[0].outcome, Outcome::Answered);
    let heard = bench.signs.last();
    assert!(heard.unwrap().at >= asked_at + SECOND, "{heard:?}");
    bench.device.stop_answering();
    let dropped = bench.ask(SECOND).await;
    assert_eq!(dropped.len(), 1);
    assert_eq!(dropped[0].outcome, Outcome::Abandoned);
    assert_eq!(dropped[0].operation, None);
    assert_eq!(bench.signs.last(), heard);
    assert_eq!(bench.signs.unanswered().in_a_row, 0);
}
