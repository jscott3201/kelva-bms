//! A node whose core has one runtime and whose services have another. Whatever blocks the one leaves the other as it is.

use std::future::poll_fn;
use std::pin::pin;
use std::task::Poll;

use kelva_faults::recorder::Now;
use kelva_points::command::{AskedEnd, Outcome, ReleaseRequest, WriteRequest};
use kelva_points::sample::Value;
use tokio::runtime::{Builder, Runtime};
use tokio::task::spawn_blocking;
use tokio::time::{Instant as TokioInstant, sleep, timeout};

use super::blocked_workers::{Site, Workers, while_it_runs};
use super::hanging::wait_until;
use super::*;
use crate::node::start::LONGEST_STEP;
use crate::node::tests::building::{OFF, ON, fan, left, setpoint};
use crate::node::tests::failing::assert_the_next_start_goes_on;
use crate::node::tests::order::STOP;
use crate::node::tests::releasing::request;
use crate::node::{Health, NotStarted, StartFailed, StepEnd};

const FAN: Simulated = Simulated::SupplyFanCommand;
const SETPOINT: Simulated = Simulated::SupplyAirTemperatureSetpoint;

/// Longer than a core part may be silent. Schedules and sequences will renew their claims past the API, as this test does.
#[test]
fn while_every_worker_of_the_services_is_blocked_claims_are_renewed_and_released_and_the_rule_goes_on()
 {
    const LEASE: Duration = Duration::from_secs(6);
    const LATE: Duration = Duration::from_secs(5);
    let (site, mut running) = Site::with_two(2, 2);
    let (building, outside, api) = (&site.building, &site.outside, running.api);
    let looker = running.node.parts.supervisor.looker();
    let sources = Arc::clone(&running.node.health.sources);
    let commands = &running.node.parts.authority;
    let commands = commands.as_ref().unwrap().commands.clone();

    let blocked = site.services().block_all();
    let asks = async { timeout(SECOND, api.get("/api/v0/points")).await };
    assert!(outside.block_on(asks).is_err(), "somebody serves the API");

    let writes = |key: &str, point, value| {
        let end = AskedEnd::After(LEASE);
        let request = WriteRequest {
            end,
            ..request(key, point, value)
        };
        let answer = async { timeout(LATE, commands.write(request)).await.unwrap() };
        let answer = outside.block_on(answer);
        assert_eq!(answer.outcome, Outcome::Applied, "{key}");
        answer.claim.unwrap()
    };
    let slot = |point| outside.block_on(building.slot(point));
    let before = sources.health();
    while_it_runs(&site.core, &mut running.node, || {
        let began = Instant::now();
        writes("fan", fan(), Value::Boolean(true));
        let mut claim = writes("0", setpoint(), Value::Number(20.0));
        let mut took = None;
        for degrees in [21.0, 22.0, 23.0, 24.0] {
            for _ in 0..30 {
                thread::sleep(SECOND / 10);
                assert!(slot(SETPOINT).is_some(), "{degrees}");
                if took.is_none() && slot(FAN).is_none() {
                    took = Some(began.elapsed());
                }
            }
            claim = writes(&degrees.to_string(), setpoint(), Value::Number(degrees));
        }
        let took = took.unwrap();
        assert!(LEASE <= took + SECOND && took < LEASE + LATE, "{took:?}");
        let release = commands.release(ReleaseRequest {
            claim: claim.id,
            by: claim.writer,
            reason: None,
        });
        let release = outside.block_on(async { timeout(LATE, release).await.unwrap() });
        assert!(!release.unwrap().is_open());
        assert_eq!(slot(SETPOINT), None);
        assert!(!building.exits.has_one());
    });
    let after = sources.health();
    // It has a frame every ten seconds.
    let last_frame = |health: &Health| match health.rule.now {
        Now::Says { read_at, .. } => Some(read_at),
        Now::Unknown(_) => None,
    };
    assert!(last_frame(&after) > last_frame(&before));
    assert!(after.values.samples > before.values.samples);
    assert_eq!(looker.service(Part::Api), (ChildState::Running, 0));

    drop(blocked);
    let (status, _) =
        outside.block_on(async { timeout(LATE, api.get("/api/v0/points")).await.unwrap() });
    assert_eq!(status, 200);
    let stopped = site.core.runtime.block_on(running.node.stop());
    assert!(stopped.is_in_order(), "{:?}", stopped.steps);
}

/// Only the API does not end by itself.
#[test]
fn a_stop_releases_every_claim_inside_its_limits_while_every_worker_of_the_services_is_blocked() {
    let (site, running) = Site::with_two(2, 2);
    site.outside.block_on(running.turn_on_the_fan());
    let blocked = site.services().block_all();
    let longest = specs::stop_limit(Part::Api) + 5 * SECOND;
    let stop = async { timeout(longest, running.node.stop()).await };
    let stopped = site.core.runtime.block_on(stop);
    let stopped = stopped.expect("the stop waits for the API no longer than its limit");
    let ends = STOP.map(|part| match part {
        Part::Api => (part, StepEnd::TookTooLong),
        _ => (part, StepEnd::InOrder),
    });
    assert_eq!(stopped.steps, ends);
    assert_eq!(left(&stopped), []);
    assert_eq!(site.outside.block_on(site.building.slot(FAN)), None);
    drop(blocked);
}

/// Nothing of the API is on the core: its socket, its connections, its questions to the store and its next start.
#[test]
fn while_every_worker_of_the_core_is_blocked_the_api_answers_and_the_next_one_too() {
    let (site, running) = Site::with_two(2, 1);
    let supervisor = &running.node.parts.supervisor;
    supervisor.judge_only(&[Part::Api]);
    let looker = supervisor.looker();
    let blocked = site.core.block_all();
    let expected = Answers {
        core: Some(Answer::Nothing),
        services: Some(Answer::InTime),
    };
    wait_until("a look has asked the runtimes", || {
        lock(&looker.children).answers == expected
    });
    let answers = || {
        for path in ["/api/v0/points", "/api/v0/events"] {
            let answer = async { timeout(20 * SECOND, running.api.get(path)).await };
            let (status, answer) = site.outside.block_on(answer).unwrap();
            assert_eq!(status, 200, "{answer}");
        }
    };
    answers();
    let _panics = supervisor.put_in(Part::Api, Fault::Panic);
    for state in [ChildState::BackingOff, ChildState::Running] {
        wait_until("the next one runs", || looker.service(Part::Api).0 == state);
    }
    answers();
    drop(blocked);
    let stopped = site.core.runtime.block_on(running.node.stop());
    assert!(stopped.is_in_order(), "{:?}", stopped.steps);
}

/// Tokio keeps the task that was woken last for the worker that woke it, and no other worker takes it. That is command
/// authority here, and on the runtime of that worker it would wait until the process ends.
#[test]
fn a_service_that_blocks_right_after_it_has_woken_command_authority_does_not_hold_it() {
    let (site, running) = Site::with_two(1, 1);
    let commands = &running.node.parts.authority.as_ref().unwrap().commands;
    // An order does not wake it while it reads the slots after a start.
    wait_until("it has read every slot", || {
        commands.orphans().not_read.is_empty()
    });
    let slot = || site.outside.block_on(site.building.slot(FAN));
    for (is_on, expected) in [(true, ON), (false, OFF)] {
        // Neither does one that comes while it is still at the write before.
        thread::sleep(SECOND / 5);
        let commands = commands.clone();
        let (lets_go, held) = channel::<()>();
        site.services().runtime.spawn(async move {
            let key = if is_on { "on" } else { "off" };
            drop(commands.write(request(key, fan(), Value::Boolean(is_on))));
            let _ = held.recv();
        });
        wait_until("the fan is as it was asked for", || {
            slot().as_ref() == Some(&expected)
        });
        drop(lets_go);
    }
    assert!(!site.building.exits.has_one());
    let stopped = site.core.runtime.block_on(running.node.stop());
    assert!(stopped.is_in_order(), "{:?}", stopped.steps);
}

/// A runtime for services that has one thread for what may block, and that is taken until what this gives is dropped.
fn without_a_thread_that_may_block() -> (Runtime, Sender<()>) {
    let mut services = Builder::new_multi_thread();
    let services = services.worker_threads(1).max_blocking_threads(1);
    let services = services.enable_all().build().unwrap();
    let (lets_go, held) = channel::<()>();
    let (tell, told) = channel();
    services.spawn_blocking(move || {
        tell.send(()).unwrap();
        let _ = held.recv();
    });
    told.recv().unwrap();
    (services, lets_go)
}

/// It waits there on the runtime of the services, and everything else runs by then. So the claim from before is released.
#[tokio::test(start_paused = true)]
async fn a_start_whose_first_api_waits_for_the_disk_is_given_up_after_its_limit_or_ends_with_a_stop()
 {
    for is_asked in [false, true] {
        let (mut building, node) = Building::with_node().await;
        node.turn_on_the_fan().await;
        node.crash().await;
        let (services, lets_go) = without_a_thread_that_may_block();
        building.services = Some(services.handle().clone());
        let (ask, asked) = watch::channel(false);
        let mut lets_go = Some(lets_go);
        let start = building.start_with("first", building.connect(), ask.clone(), asked);
        let start = timeout(3 * LONGEST_STEP, start);
        let began = TokioInstant::now();
        let asks = async {
            sleep(LONGEST_STEP / 2).await;
            if is_asked {
                ask.send_replace(true);
                // The clock of this runtime stands while a thread of its own is at work, and not for one of the services.
                let (tell, told) = channel::<()>();
                spawn_blocking(move || told.recv_timeout(30 * SECOND));
                lets_go.take();
                // They have one thread for this, so it comes after the open.
                services.spawn_blocking(move || drop(tell));
            }
        };
        let (started, ()) = tokio::join!(start, asks);
        let started = started.expect("the start waits for the API no longer than its limit");
        let refused = started.err().unwrap();
        assert!(began.elapsed() >= LONGEST_STEP / 2);
        assert!(
            match refused.why {
                StartFailed::Asked => is_asked,
                StartFailed::NoAnswer(part) => !is_asked && part == Part::Api,
                _ => false,
            },
            "{:?}",
            refused.why
        );
        let expected: Vec<_> = STOP[1..].iter().map(|it| (*it, StepEnd::InOrder)).collect();
        assert_eq!(refused.stopped.steps, expected);
        assert_eq!(left(&refused.stopped), []);
        assert_eq!(building.slot(FAN).await, None);
        drop(lets_go);
        services.shutdown_background();
    }
}

/// One start for each time that it waits for something, and one more that nobody asks in time.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_that_is_asked_for_in_any_wait_of_the_start_stops_what_runs_by_then() {
    let mut building = Building::new().await;
    let services = Workers::new(1).runtime;
    building.services = Some(services.handle().clone());
    let mut stopped_after = 0;
    loop {
        let (ask, asked) = watch::channel(false);
        let teller = ask.clone();
        let mut start = pin!(building.start_with("first", building.connect(), ask, asked));
        let mut waits = 0;
        let started = poll_fn(|context| {
            let came = start.as_mut().poll(context);
            if came.is_pending() {
                if waits == stopped_after {
                    teller.send_replace(true);
                }
                waits += 1;
            }
            came
        });
        match started.await {
            Err(refused) => {
                assert!(
                    matches!(refused.why, StartFailed::Asked),
                    "{:?}",
                    refused.why
                );
                let steps = refused.stopped.steps;
                let expected = STOP[STOP.len() - steps.len()..].iter();
                let expected = expected.map(|part| (*part, StepEnd::InOrder));
                assert!(expected.eq(steps.iter().cloned()), "{steps:?}");
            }
            Ok(node) => {
                assert!(waits <= stopped_after, "nobody has heard it");
                assert!(node.node.stop().await.is_in_order());
                break;
            }
        }
        stopped_after += 1;
    }
    assert!(stopped_after > 10, "{stopped_after}");
    services.shutdown_background();
}

/// As a loss of power does it in that moment. One start for each time that it waits for something, and the last one comes
/// through.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_node_that_ends_in_any_wait_of_its_start_leaves_the_claim_from_before_to_the_next() {
    let (mut building, node) = Building::with_node().await;
    let claim = node.turn_on_the_fan().await;
    node.crash().await;
    let services = Workers::new(1).runtime;
    building.services = Some(services.handle().clone());
    let mut ends_after = 0;
    loop {
        let (ask, asked) = watch::channel(false);
        let mut start = Box::pin(building.start_with("first", building.connect(), ask, asked));
        let mut waits = 0;
        let started = poll_fn(|context| match start.as_mut().poll(context) {
            Poll::Ready(started) => Poll::Ready(Some(started)),
            Poll::Pending if waits == ends_after => Poll::Ready(None),
            Poll::Pending => {
                waits += 1;
                Poll::Pending
            }
        });
        let started = started.await;
        drop(start);
        assert_eq!(building.slot(FAN).await, Some(ON), "{ends_after}");
        match started {
            None => ends_after += 1,
            // What the one before had begun at the disk ends by itself.
            Some(Err(NotStarted {
                why: StartFailed::Lock(_),
                ..
            })) => sleep(SECOND / 50).await,
            Some(Err(refused)) => panic!("{refused}"),
            Some(Ok(node)) => {
                node.crash().await;
                break;
            }
        }
    }
    assert!(ends_after > 10, "{ends_after}");
    assert_the_next_start_goes_on(&building, &claim).await;
    services.shutdown_background();
}
