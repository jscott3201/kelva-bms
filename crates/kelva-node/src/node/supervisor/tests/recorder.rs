//! The recorder of a whole node fails, and another one goes on with the events that wait, or the disk holds it up and it
//! stays. The test has the supervisor look, as in [`replacing`](super::replacing).

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;

use kelva_base::id::ServiceId;
use kelva_base::journal::Stamps;
use kelva_base::store::SERVICE_LIMIT;
use kelva_base::store::faults::{At, stand_in_computed};
use kelva_faults::recorder::{Backlog, Monitor, Now, Stopped as Lost, Unknown};
use kelva_points::table::Intake;
use kelva_runtime::instance::Instance;
use kelva_runtime::loader::OrderBook;
use kelva_runtime::losses::Losses;
use kelva_runtime::sink::{FrameSink, frame_queue};
use tokio::select;

use super::replacing::{a_node, monitor, renew, the_rule_goes_on};
use super::*;
use crate::node::parts::FaultRecorder;
use crate::node::supervisor::service::Service;
use crate::node::tests::building::{fan, left, setpoint};
use crate::node::tests::counting::ask;
use crate::node::{StepEnd, Stopped};

const RECORDER: Part = Part::Recorder;
const FAN: Simulated = Simulated::SupplyFanCommand;
const SETPOINT: Simulated = Simulated::SupplyAirTemperatureSetpoint;

/// Longer than a change of a service may take.
const TOO_LONG: Duration = SERVICE_LIMIT.saturating_add(Duration::from_millis(100));

/// Has whoever comes to `at` do this there. Gives how many have come there.
fn does(store: &Store, at: At, does: impl Fn() + Send + Sync + 'static) -> Arc<AtomicUsize> {
    let count = <Arc<AtomicUsize>>::default();
    let counted = Arc::clone(&count);
    store.put_in(at, move || {
        counted.fetch_add(1, Ordering::Relaxed);
        does();
    });
    count
}

/// The same for one that hangs there until what this gives is dropped.
pub fn hangs(store: &Store, at: At) -> (Sender<()>, Arc<AtomicUsize>) {
    let (lets_go, held) = channel::<()>();
    let held = Mutex::new(held);
    let count = does(store, at, move || {
        let _ = held.lock().unwrap().recv();
    });
    (lets_go, count)
}

pub async fn until_there_are(count: &AtomicUsize, expected: usize) {
    until("they have come there", || {
        count.load(Ordering::Relaxed) >= expected
    })
    .await;
}

/// Of each event in the store, in the order of the journal: its session, when it was due, and how many are missing before
/// it.
fn stored(building: &Building) -> Vec<[u64; 3]> {
    let events = "SELECT concat_ws(' ', body ->> 'session', body ->> 'due_ns', body ->> 'events_lost') \
                  FROM base_journal WHERE kind = 'faults.rule.answered' ORDER BY sequence";
    let events = ask(building, events).into_iter();
    let numbers = |event: String| event.split(' ').map(|it| it.parse().unwrap()).collect();
    events
        .map(numbers)
        .map(|it: Vec<_>| it.try_into().unwrap())
        .collect()
}

/// Waits until the recorder of this session has taken a frame and all that it has found is stored. Its first frame is an event.
/// One that fails before that leaves none of its session, and nobody stores what still waits when the last one fails.
async fn has_stored_an_event(session: u64, monitor: &Monitor) {
    until("the session has an event in the store", || {
        let status = monitor.status();
        let has_a_frame = matches!(status.now, Now::Says { .. });
        has_a_frame && status.session == Some(session) && status.events_waiting == 0
    })
    .await;
}

/// The store has events of the sessions from 1 to this one. Each is there once and in its order, and none is missing.
fn are_all_there(building: &Building, sessions: u64) {
    let stored = stored(building);
    assert!(
        stored.is_sorted_by(|one, next| one[..2] < next[..2]),
        "{stored:?}"
    );
    assert!(stored.iter().all(|event| event[2] == 0), "{stored:?}");
    let found: BTreeSet<_> = stored.iter().map(|event| event[0]).collect();
    assert_eq!(found, (1..=sessions).collect());
}

/// The sessions of the recorders that have said how things stood at their end.
fn said_at_the_end(building: &Building) -> Vec<String> {
    let ends =
        "SELECT body ->> 'session' || '' FROM base_journal WHERE kind = 'faults.rule.stopped'";
    ask(building, ends)
}

/// Every part has ended as it was asked to, and no claim is left. Gives which events are lost.
async fn ends_well(stopped: &Stopped, building: &Building) -> Lost {
    let steps = &stopped.steps;
    assert!(
        steps.iter().all(|(_, end)| *end == StepEnd::InOrder),
        "{steps:?}"
    );
    assert!(steps.iter().any(|(part, _)| *part == RECORDER));
    assert_eq!(left(stopped), []);
    assert_eq!(building.slot(FAN).await, None);
    stopped.events.unwrap()
}

/// Why the recorder failed or was parked, each time, as the journal has it. Those have their entry at once.
fn failures(building: &Building) -> Vec<Json> {
    let is_at_once = |change: &Json| {
        let ends = ["ended_unasked", "held_the_store"].map(Json::from);
        change["after"] == "parked" || ends.contains(&change["cause"])
    };
    let changes = changes(building).into_iter().filter(is_at_once);
    changes.map(|change| change["cause"].clone()).collect()
}

/// The claims need neither the recorder nor the store that it keeps.
#[tokio::test(start_paused = true)]
async fn a_recorder_whose_commit_hangs_is_replaced_and_the_next_one_stores_what_waits_when_the_store_is_free()
 {
    let (building, running, looker) = a_node().await;
    let store = running.node.parts.store.clone().unwrap();
    let monitor = monitor(&running.node);
    let ends = json!({"after_ms": 20_000});
    let is_on = json!({"kind": "boolean", "boolean": true});
    let (status, claim) = running.api.command_that_ends(fan(), is_on, ends).await;
    assert_eq!(status, 200, "{claim}");
    let (commit, commits) = hangs(&store, At::TheCommit);
    let (opening, openings) = hangs(&store, At::TheOpening);
    until_there_are(&commits, 1).await;
    looker.gives_up(RECORDER, &building);
    assert_eq!(looker.service(RECORDER), (ChildState::BackingOff, 1));
    assert_eq!(monitor.status().now, Now::Unknown(Unknown::Ended));
    building.until_slot(FAN, None).await;

    // The next one hangs at the store, for much longer than its stall limit. It is not given up, and there is no other.
    looker.until(RECORDER, ChildState::Starting).await;
    until_there_are(&openings, 1).await;
    let stalls_after = |limit| looker.change(RECORDER, |spec| spec.stall_limit = limit);
    stalls_after(specs::RECORDER.stall_limit);
    for _ in 0..100 {
        assert!(looker.look_after(SECOND, &building.clock, &building.exits));
    }
    stalls_after(Duration::MAX);
    assert_eq!(looker.service(RECORDER), (ChildState::Starting, 1));
    assert_eq!(openings.load(Ordering::Relaxed), 1);
    assert_eq!(monitor.status().now, Now::Unknown(Unknown::Ended));
    drop(opening);
    // It gets no generation, because the commit still has the store.
    looker.until(RECORDER, ChildState::Running).await;
    assert_eq!(monitor.status().session, None);
    drop(commit);
    until(
        "the next one stores, and the one that hung has ended",
        || {
            looker.look_now();
            let status = monitor.status();
            let stores = status.session == Some(2) && status.events_waiting == 0;
            stores && looker.service(RECORDER) == (ChildState::Running, 0)
        },
    )
    .await;
    the_rule_goes_on(&monitor, &building).await;
    assert_eq!(openings.load(Ordering::Relaxed), 1);
    let lost = ends_well(&running.node.stop().await, &building).await;
    assert_eq!(lost, Lost::default());
    are_all_there(&building, 2);
    assert_eq!(said_at_the_end(&building), ["2"]);
    assert_eq!(failures(&building), Vec::<Json>::new());
}

/// The thread of the supervisor does both, and a recorder that hangs may hold any lock.
#[tokio::test]
async fn the_next_recorder_is_started_and_given_up_while_somebody_holds_the_events() {
    let building = Building::new().await;
    let configuration = building.configuration();
    let configuration = configuration.site();
    let (rule, equipment) = (configuration.rule(), configuration.equipment());
    let clock = building.clock.clock();
    let points = configuration.points().iter().map(|it| it.point.clone());
    let intake = Intake::new(points, clock.clone(), 1).unwrap();
    let latest = intake.latest_values();
    let inputs = configuration.inputs().iter().cloned();
    let bound = rule.bind(inputs, &latest).unwrap();
    let (engines, losses) = (OrderBook::default(), Losses::new(clock.clone()));
    let now = clock.now();
    let mut instance = Instance::start_parked(bound, equipment, now, &engines, &losses);
    let first = instance.next_due().checked_duration_since(now.monotonic());
    building.clock.advance(first.unwrap());
    let frame = instance.step(|| untrusted().read(&clock), &latest);

    // Only the stamp of an event is read from this one, and whoever makes the event of a frame holds the lock.
    let stands = SimulatedClock::starting_at(UNIX_EPOCH);
    let stamps = Stamps::new(stands.clock(), untrusted(), boot("a-boot"), None).unwrap();
    let id = ServiceId::mint(UNIX_EPOCH, [7; 10]).unwrap();
    let (mut queue, frames) = frame_queue(NonZeroUsize::MIN);
    let events = Backlog::of(rule, equipment, stamps, id, frames, clock);
    queue.deliver(frame.unwrap());
    let (comes, there) = channel();
    let (lets_go, held) = channel::<()>();
    stands.after_reading(1, move || {
        comes.send(()).unwrap();
        let _ = held.recv();
    });
    let counted = events.clone();
    let holds = thread::spawn(move || counted.left());
    there.recv_timeout(10 * SECOND).unwrap();

    let store = Store::open(&building.store()).unwrap();
    let mut service = FaultRecorder { events, store };
    let (says, said) = channel();
    let supervises = thread::spawn(move || {
        let start = service.start(Heartbeat::default());
        service.give_up();
        says.send(()).unwrap();
        drop(start);
    });
    let is_free = said.recv_timeout(10 * SECOND).is_ok();
    drop(lets_go);
    supervises.join().unwrap();
    assert_eq!(holds.join().unwrap().unstored, 1);
    assert!(is_free, "it waits for the lock");
}

/// Each commit goes on once its recorder was given up, and the disk is quick until the next one hangs. All of it is within ten
/// minutes. From the fourth time on the journal has nothing more of it in that hour.
#[tokio::test(start_paused = true)]
async fn a_disk_that_hangs_again_and_again_has_the_recorder_replaced_and_never_parks_it() {
    let (building, running, looker) = a_node().await;
    let store = running.node.parts.store.clone().unwrap();
    let monitor = monitor(&running.node);
    let now = || building.clock.clock().now().monotonic();
    let since = |then| now().checked_duration_since(then).unwrap();
    let began = now();
    let mut times = Vec::new();
    for hang in 1..=5 {
        let (commit, commits) = hangs(&store, At::TheCommit);
        until_there_are(&commits, 1).await;
        looker.gives_up(RECORDER, &building);
        assert_eq!(looker.service(RECORDER), (ChildState::BackingOff, 1));
        store.put_in(At::TheCommit, || ());
        drop(commit);
        let given_up = now();
        times.push(given_up);
        looker.until(RECORDER, ChildState::Running).await;
        assert!(since(given_up) >= SECOND * (1 << (hang - 1)), "{hang}");
        until("it stores what waits", || {
            looker.look_now();
            let status = monitor.status();
            let stores = status.session == Some(hang + 1) && status.events_waiting == 0;
            stores && looker.service(RECORDER) == (ChildState::Running, 0)
        })
        .await;
    }
    assert!(since(began) < 600 * SECOND, "{:?}", since(began));
    the_rule_goes_on(&monitor, &building).await;
    let lost = ends_well(&running.node.stop().await, &building).await;
    assert_eq!(lost, Lost::default());
    are_all_there(&building, 6);
    assert_eq!(failures(&building), Vec::<Json>::new());
    let entries = "SELECT CAST(boot_ns AS TEXT) FROM base_journal \
                   WHERE kind = 'node.part.changed' AND body ->> 'part' = 'event_recorder'";
    let entries = ask(&building, entries);
    let fourth = times[3].since_origin().as_nanos();
    assert!(!entries.is_empty());
    assert!(
        entries
            .iter()
            .all(|at| at.parse::<u128>().unwrap() <= fourth),
        "{entries:?} {fourth}"
    );
}

/// Each has ended before the next one hangs. All of it is within ten minutes.
#[tokio::test(start_paused = true)]
async fn a_recorder_that_hangs_and_is_not_at_the_store_is_parked_by_its_fourth_failure() {
    let (building, running, looker) = a_node().await;
    let monitor = monitor(&running.node);
    for count in 1..=4 {
        until("it works", || monitor.status().session == Some(count)).await;
        let is_parked = count == 4;
        let then = if is_parked {
            ChildState::Parked
        } else {
            ChildState::BackingOff
        };
        drop(looker.hangs(RECORDER, &building, then).await);
        until("it has ended", || {
            looker.look_now();
            looker.service(RECORDER).1 == 0
        })
        .await;
        if !is_parked {
            looker.until(RECORDER, ChildState::Running).await;
        }
    }
    let _ = ends_well(&running.node.stop().await, &building).await;
    assert_eq!(failures(&building), ["too_many_failures"]);
}

/// Each one has a session of its own, and the API shows the one that runs.
#[tokio::test(start_paused = true)]
async fn a_recorder_that_panics_is_replaced_three_times_and_parked_after_that_while_a_claim_is_renewed()
 {
    let (building, mut running, looker) = a_node().await;
    let monitor = monitor(&running.node);
    let api = running.api;
    let rule = async || {
        let (status, events) = api.get("/api/v0/events").await;
        assert_eq!(status, 200, "{events}");
        events["rules"][0].clone()
    };
    let ended = json!({"is": "unknown", "because": {"code": "ended"}});
    let fails = async {
        for session in 1..=4 {
            the_rule_goes_on(&monitor, &building).await;
            has_stored_an_event(session, &monitor).await;
            let runs = rule().await;
            assert_eq!(
                (&runs["session"], &runs["now"]["is"]),
                (&json!(session), &json!("known"))
            );
            let is_parked = session == 4;
            let then = if is_parked {
                ChildState::Parked
            } else {
                ChildState::BackingOff
            };
            looker.panics(RECORDER, then).await;
            assert_eq!(rule().await["now"], ended);
            if !is_parked {
                looker.until(RECORDER, ChildState::Running).await;
            }
        }
    };
    select! {
        biased;
        why = running.node.until_it_is_to_stop() => panic!("{why:?}"),
        () = renew(api, &building) => {}
        () = fails => {}
    }
    let _ = ends_well(&running.node.stop().await, &building).await;
    are_all_there(&building, 4);
    assert_eq!(said_at_the_end(&building), Vec::<String>::new());
    let ended = "ended_unasked";
    let expected = [ended, ended, ended, "too_many_failures"];
    assert_eq!(failures(&building), expected);
}

/// One claim is renewed meanwhile, and another one ends at its time.
#[tokio::test(start_paused = true)]
async fn a_recorder_that_hangs_is_replaced_and_a_second_one_that_hangs_with_it_parks_it_and_the_claims_go_on()
 {
    let (building, mut running, looker) = a_node().await;
    let monitor = monitor(&running.node);
    // Before the claims, because the clock of the node goes on much faster than its threads while this waits.
    has_stored_an_event(1, &monitor).await;
    let api = running.api;
    let hang = async {
        let unit = json!({"code": "DEG_C", "scale": "absolute"});
        let value = json!({"kind": "number", "number": 21.5, "unit": unit});
        let ends = json!({"after_ms": 20_000});
        let (status, claim) = api.command_that_ends(setpoint(), value, ends).await;
        assert_eq!(status, 200, "{claim}");
        let first = looker
            .hangs(RECORDER, &building, ChildState::BackingOff)
            .await;
        building.until_slot(SETPOINT, None).await;
        looker.until(RECORDER, ChildState::Running).await;
        the_rule_goes_on(&monitor, &building).await;
        has_stored_an_event(2, &monitor).await;
        let second = looker.hangs(RECORDER, &building, ChildState::Parked).await;
        assert_eq!(looker.service(RECORDER).1, 2);
        [first, second]
    };
    let hang = select! {
        biased;
        why = running.node.until_it_is_to_stop() => panic!("{why:?}"),
        () = renew(api, &building) => unreachable!(),
        hang = hang => hang,
    };
    // They come back, and end. The part stays down all the same.
    drop(hang);
    until("both have ended", || {
        looker.look_now();
        looker.service(RECORDER) == (ChildState::Parked, 0)
    })
    .await;
    let _ = ends_well(&running.node.stop().await, &building).await;
    are_all_there(&building, 2);
    assert_eq!(failures(&building), ["too_many_hang"]);
}

/// The guard is told that its thread computed all the time. A thread that really does so gets less than half of the time on a
/// busy machine, which is rightly the disk's doing. That the guard reads what a thread computes, `kelva-base` tests.
#[tokio::test(start_paused = true)]
async fn a_recorder_that_computes_while_it_has_the_store_is_replaced_and_parked_by_the_second_time()
{
    let (building, running, looker) = a_node().await;
    let store = running.node.parts.store.clone().unwrap();
    let monitor = monitor(&running.node);
    does(&store, At::TheWork, || {
        thread::sleep(TOO_LONG);
        // More than any change can have had the store.
        stand_in_computed(3600 * SECOND);
    });
    for state in [
        ChildState::BackingOff,
        ChildState::Running,
        ChildState::Parked,
    ] {
        looker.until(RECORDER, state).await;
    }
    let waiting = monitor.status().events_waiting;
    let lost = ends_well(&running.node.stop().await, &building).await;
    assert!(
        waiting > 0 && lost.unstored >= waiting as u64,
        "{waiting} {lost:?}"
    );
    let expected = ["held_the_store", "held_the_store_twice"];
    assert_eq!(failures(&building), expected);
}

/// The store is free between two tries, and somebody else has it then.
#[tokio::test(start_paused = true)]
async fn a_disk_that_holds_up_five_changes_of_the_recorder_restarts_nothing_and_all_events_are_stored_afterwards()
 {
    let log = Log::new();
    let (building, mut running, looker) = a_node().await;
    let store = running.node.parts.store.clone().unwrap();
    let api = running.api;
    let tries = <Arc<Mutex<Vec<Instant>>>>::default();
    let seen = Arc::clone(&tries);
    does(&store, At::TheWork, move || {
        seen.lock().unwrap().push(Instant::now());
        thread::sleep(TOO_LONG);
    });
    let other = rusqlite::Connection::open(building.store()).unwrap();
    other.busy_timeout(Duration::ZERO).unwrap();
    let five = async {
        for count in 1..=5 {
            until("the disk holds up a change", || {
                looker.look_now();
                tries.lock().unwrap().len() == count
            })
            .await;
            until("it is ended", || {
                other.execute_batch("BEGIN IMMEDIATE; ROLLBACK").is_ok()
            })
            .await;
            if count == 3 {
                let is_on = json!({"kind": "boolean", "boolean": true});
                let (status, claim) = api.command(fan(), is_on).await;
                assert_eq!(status, 200, "{claim}");
            }
        }
    };
    select! {
        biased;
        why = running.node.until_it_is_to_stop() => panic!("{why:?}"),
        () = five => {}
    }
    // The pause after a try begins when it is ended.
    let tries = tries.lock().unwrap().clone();
    let apart = tries.windows(2).map(|it| it[1] - it[0]);
    let least = [1, 2, 4, 8].map(|pause| TOO_LONG + pause * SECOND);
    assert!(apart.zip(least).all(|(it, least)| it >= least), "{tries:?}");
    assert_eq!(looker.service(RECORDER), (ChildState::Running, 0));
    // The state of the storage has changed once, and not with each of them. The clock is so fast that the frames are silent
    // now and then, and that has lines too.
    let lines = log.with("fault rule");
    let mut storage: Vec<_> = lines
        .iter()
        .filter_map(|it| it.split("storage=").nth(1))
        .collect();
    storage
        .iter_mut()
        .for_each(|it| *it = it.split(' ').next().unwrap());
    storage.dedup();
    assert_eq!(storage, ["\"works\"", "\"fails\""]);
    store.put_in(At::TheWork, || ());
    let lost = ends_well(&running.node.stop().await, &building).await;
    assert_eq!(lost, Lost::default());
    are_all_there(&building, 1);
    assert_eq!(changes(&building), Vec::<Json>::new());
}

/// Nothing can be stored for a while, so an event waits when the recorder fails. The last one has just ended, and no look has
/// found that.
#[tokio::test(start_paused = true)]
async fn a_node_stops_while_its_recorder_backs_off_or_is_parked_or_hangs_and_counts_what_waits() {
    for at in 0..5 {
        let log = Log::new();
        let (building, running, looker) = a_node().await;
        running.turn_on_the_fan().await;
        let monitor = monitor(&running.node);
        looker.change(RECORDER, |spec| spec.back_off.first = 60 * SECOND);
        building.take_store_away();
        until("an event waits", || monitor.status().events_waiting > 0).await;
        let mut start_hangs = None;
        let hangs = match at {
            0 => {
                looker.panics(RECORDER, ChildState::BackingOff).await;
                None
            }
            1 => {
                looker.change(RECORDER, |spec| {
                    spec.restart_limit.as_mut().unwrap().restarts = 0
                });
                looker.panics(RECORDER, ChildState::Parked).await;
                None
            }
            2 => Some(
                looker
                    .hangs(RECORDER, &building, ChildState::BackingOff)
                    .await,
            ),
            3 => {
                looker.change(RECORDER, |spec| spec.back_off = specs::RECORDER.back_off);
                let store = running.node.parts.store.as_ref().unwrap();
                let (opening, openings) = hangs(store, At::TheOpening);
                looker.panics(RECORDER, ChildState::BackingOff).await;
                looker.until(RECORDER, ChildState::Starting).await;
                until_there_are(&openings, 1).await;
                start_hangs = Some(opening);
                None
            }
            _ => {
                let panics = looker.put_in(RECORDER, Fault::Panic);
                until("it panics", || panics.is_taken()).await;
                None
            }
        };
        building.bring_store_back();
        let waiting = monitor.status().events_waiting;
        let lost = ends_well(&running.node.stop().await, &building).await;
        assert!(lost.unstored >= waiting as u64, "{at}: {waiting} {lost:?}");
        assert_eq!(
            log.with("the store does not have every fault event").len(),
            1
        );
        drop((hangs, start_hangs));
    }
}
