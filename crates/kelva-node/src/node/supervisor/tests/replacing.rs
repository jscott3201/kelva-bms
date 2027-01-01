//! The loader of a whole node fails, and another one takes its place or it is parked. The test has the supervisor look, so
//! that it need not wait for the real second between two looks. One test has the orders alone, and makes the starts by
//! hand.

use kelva_base::supervision::Place;
use kelva_faults::recorder::{Monitor, Now};
use kelva_runtime::frame::{Answer, NotEvaluated, NotRunning};
use kelva_runtime::loader::OrderBook;
use tokio::select;
use tokio::time::sleep;

use super::hanging::{is_loading, start_with_the_loader_at, wait_until};
use super::*;
use crate::node::journal::Cause as StopCause;
use crate::node::snapshots::tests::{rows, until_the_rule_judges};
use crate::node::tests::building::{Api, ON, fan, left};
use crate::node::tests::recording::last;
use crate::node::{Node, StepEnd, Stopped};

const FAN: Simulated = Simulated::SupplyFanCommand;

impl Looker {
    /// What this service does, and how many threads of it hang.
    pub fn service(&self, part: Part) -> (ChildState, usize) {
        let children = lock(&self.children);
        let child = children.child(part);
        (
            child.state,
            child.served.as_ref().unwrap().hanging(&child.spec),
        )
    }

    /// Changes how `part` is supervised.
    pub fn change(&self, part: Part, change: impl FnOnce(&mut ChildSpec)) {
        change(&mut lock(&self.children).child_mut(part).unwrap().spec);
    }

    /// Has it look until `part` is in `state`.
    pub async fn until(&self, part: Part, state: ChildState) {
        until("the part comes to this", || {
            self.look_now();
            self.service(part).0 == state
        })
        .await;
    }

    /// The part panics, and a look finds that.
    pub async fn panics(&self, part: Part, then: ChildState) {
        let _panic = self.put_in(part, Fault::Panic);
        self.until(part, then).await;
    }

    /// The part hangs until what this gives is dropped, and is given up when its stall limit is over.
    pub async fn hangs(&self, part: Part, building: &Building, then: ChildState) -> Injected {
        let hangs = self.put_in(part, Fault::Block);
        until("the part hangs", || hangs.is_taken()).await;
        let no_command = building.commands.lock().await;
        self.gives_up(part, building);
        drop(no_command);
        assert_eq!(self.service(part).0, then);
        hangs
    }

    /// Has it look a second apart until `part`, which hangs, is over its stall limit.
    pub fn gives_up(&self, part: Part, building: &Building) {
        self.change(part, |spec| spec.stall_limit = specs::LOADER.stall_limit);
        // The first look can find a mark from before.
        let mut looks = 0;
        while self.service(part).0 == ChildState::Running {
            assert!(looks <= 30, "nobody sees that the {part} hangs");
            looks += 1;
            assert!(self.look_after(SECOND, &building.clock, &building.exits));
        }
        self.change(part, |spec| spec.stall_limit = Duration::MAX);
    }
}

/// A node in which no part is stalled: its clock goes on much faster than its threads.
pub async fn a_node() -> (Building, Running, Looker) {
    let (building, node) = Building::with_node().await;
    let supervisor = &node.node.parts.supervisor;
    supervisor.judge_only(&[]);
    let looker = supervisor.looker();
    (building, node, looker)
}

pub fn monitor(node: &Node) -> Monitor {
    node.parts.fault_events.as_ref().unwrap().monitor()
}

/// What the rule says in a frame that comes after this. The clock goes on so fast here that its frames have gaps.
pub async fn next_answer(monitor: &Monitor, building: &Building) -> Answer {
    let now = building.clock.clock().now().civil();
    let mut said = None;
    until("the rule has a frame", || {
        if let Now::Says {
            answer, read_at, ..
        } = monitor.status().now
        {
            said = (read_at > now).then_some(answer);
        }
        said.is_some()
    })
    .await;
    said.unwrap()
}

/// Waits until the rule runs: it has its engine, and each input has passed once. A hang moves the clock of the node on by
/// more than a reading is good for, so a rule whose first frame comes after one is warming until the device is read again.
async fn until_the_rule_runs(monitor: &Monitor) {
    until("the rule runs", || match monitor.status().now {
        Now::Says { answer, .. } => {
            !matches!(answer, Answer::NotEvaluated(NotEvaluated::NotRunning(_)))
        }
        Now::Unknown(_) => false,
    })
    .await;
}

/// The rule has a frame that comes after this, and has an engine in it.
pub async fn the_rule_goes_on(monitor: &Monitor, building: &Building) {
    let answer = next_answer(monitor, building).await;
    let does_not_run = matches!(answer, Answer::NotEvaluated(NotEvaluated::NotRunning(_)));
    assert!(!does_not_run, "{answer:?}");
}

/// Commands the fan every ten seconds, for fifteen seconds each time. The store can be too busy for a claim. Then the node is
/// right to refuse it and to say: ask again with the same key. This does so a second later, as a client does. Such a refusal
/// has one of two codes. Whatever else says the same, a defect of the node for one, fails the test.
pub async fn renew(api: Api, building: &Building) {
    /// A claim has five seconds left when it is renewed. After those the same request makes a new claim, and renews none. So
    /// a renewal that is refused this often, a second apart, is lost.
    const TOO_OFTEN: u32 = 4;
    let body = json!({
        "value": {"kind": "boolean", "boolean": true}, "level": "operator", "by": "Ada", "reason": "Filter change",
        "ends": {"after_ms": 15_000},
    });
    let mut before = Json::Null;
    for renewal in 0_u32.. {
        let key = format!("renewal-{renewal}");
        let under_way = building.commands.lock().await;
        let mut refused = 0;
        let claim = loop {
            let answer = api.command_with_key(&key, fan(), &body).await;
            let (status, answer) = answer.unwrap();
            let code = &answer["code"];
            let is_busy = code == "storage_failed" || code == "storage_not_known";
            if !is_busy || answer["ask_again_with"] != "same_key" {
                assert_eq!(status, 200, "{answer}");
                break answer;
            }
            refused += 1;
            assert!(refused < TOO_OFTEN, "the renewal is lost: {answer}");
            sleep(SECOND).await;
        };
        assert_ne!(claim["id"], before, "a new key got an earlier claim");
        before = claim["id"].clone();
        assert_eq!(building.slot(FAN).await, Some(ON));
        drop(under_way);
        sleep(10 * SECOND).await;
    }
}

/// The cause of each entry of a part.
pub fn causes(building: &Building) -> Vec<Json> {
    let changes = changes(building).into_iter();
    changes.map(|change| change["cause"].clone()).collect()
}

/// The stop has nothing to say of the loader.
fn is_in_order(stopped: &Stopped) {
    assert!(stopped.is_in_order(), "{:?}", stopped.steps);
    assert!(stopped.steps.contains(&(Part::Loader, StepEnd::InOrder)));
    assert_eq!(left(stopped), []);
}

#[tokio::test(start_paused = true)]
async fn a_loader_that_panics_is_replaced_three_times_and_parked_after_that_while_a_claim_is_renewed()
 {
    let (building, mut running, looker) = a_node().await;
    let monitor = monitor(&running.node);
    let fails = async {
        for seconds in [1, 2, 4] {
            looker.panics(Part::Loader, ChildState::BackingOff).await;
            let since = building.clock.clock().now().monotonic();
            looker.until(Part::Loader, ChildState::Running).await;
            let now = building.clock.clock().now().monotonic();
            let waited = now.checked_duration_since(since).unwrap();
            assert!(waited + SECOND / 2 >= seconds * SECOND, "{waited:?}");
            the_rule_goes_on(&monitor, &building).await;
        }
        looker.panics(Part::Loader, ChildState::Parked).await;
        the_rule_goes_on(&monitor, &building).await;
        sleep(60 * SECOND).await;
        the_rule_goes_on(&monitor, &building).await;
        assert_eq!(looker.service(Part::Loader), (ChildState::Parked, 0));
    };
    select! {
        biased;
        why = running.node.until_it_is_to_stop() => panic!("{why:?}"),
        () = renew(running.api, &building) => {}
        () = fails => {}
    }
    assert!(!building.exits.has_one());
    is_in_order(&running.node.stop().await);
    assert_eq!(building.slot(FAN).await, None);
    let claims = building.ledger();
    let is_renewed = claims.iter().any(|claim| claim == "over - - replaced");
    assert!(is_renewed, "{claims:?}");
    // None ran out before the next one was made.
    let taken: Vec<_> = claims
        .iter()
        .filter(|claim| *claim != "refused - - -")
        .collect();
    let mut but_the_last = taken.iter().rev().skip(1);
    assert!(
        but_the_last.all(|claim| *claim == "over - - replaced"),
        "{claims:?}"
    );
    // The clock goes on so fast that some of the starts have an entry of their own.
    let mut causes = causes(&building);
    causes.retain(|cause| !["started", "back_off_over"].map(Json::from).contains(cause));
    let ended = "ended_unasked";
    assert_eq!(causes, [ended, ended, ended, "too_many_failures"]);
    let last = last(&building);
    assert_eq!(
        (&last["cause"], &last["part"]),
        (&json!("asked"), &json!(null))
    );
}

#[tokio::test(start_paused = true)]
async fn a_loader_that_hangs_is_replaced_and_a_second_one_that_hangs_with_it_parks_it() {
    let (building, mut running, looker) = a_node().await;
    running.turn_on_the_fan().await;
    let monitor = monitor(&running.node);
    until_the_rule_runs(&monitor).await;
    let hang = async {
        let first = looker
            .hangs(Part::Loader, &building, ChildState::BackingOff)
            .await;
        assert_eq!(looker.service(Part::Loader).1, 1);
        looker.until(Part::Loader, ChildState::Running).await;
        the_rule_goes_on(&monitor, &building).await;
        let second = looker
            .hangs(Part::Loader, &building, ChildState::Parked)
            .await;
        assert_eq!(looker.service(Part::Loader).1, 2);
        the_rule_goes_on(&monitor, &building).await;
        [first, second]
    };
    let hang = select! {
        biased;
        why = running.node.until_it_is_to_stop() => panic!("{why:?}"),
        hang = hang => hang,
    };
    // They come back, and end. The part stays down all the same.
    drop(hang);
    until("both have ended", || {
        looker.look_now();
        looker.service(Part::Loader) == (ChildState::Parked, 0)
    })
    .await;
    is_in_order(&running.node.stop().await);
    let parked = changes(&building)
        .into_iter()
        .rfind(|it| it["after"] == "parked");
    assert_eq!(parked.unwrap()["cause"], "too_many_hang");
}

/// It has failed and waits for its next start, or is parked, or has just ended and no look has found that.
#[tokio::test(start_paused = true)]
async fn a_node_stops_in_order_while_its_loader_backs_off_or_is_parked_or_hangs() {
    let backs_off = async |looker: &Looker, _: &Building| {
        looker.panics(Part::Loader, ChildState::BackingOff).await;
        None
    };
    let is_parked = async |looker: &Looker, _: &Building| {
        looker.change(Part::Loader, |spec| {
            spec.restart_limit.as_mut().unwrap().restarts = 0
        });
        looker.panics(Part::Loader, ChildState::Parked).await;
        None
    };
    let hangs = async |looker: &Looker, building: &Building| {
        Some(
            looker
                .hangs(Part::Loader, building, ChildState::BackingOff)
                .await,
        )
    };
    let has_ended = async |looker: &Looker, _: &Building| {
        let panics = looker.put_in(Part::Loader, Fault::Panic);
        until("it panics", || panics.is_taken()).await;
        None
    };
    for at in 0..4 {
        let (building, running, looker) = a_node().await;
        running.turn_on_the_fan().await;
        // Nothing is started again before the stop.
        looker.change(Part::Loader, |spec| spec.back_off.first = 60 * SECOND);
        let _hangs = match at {
            0 => backs_off(&looker, &building).await,
            1 => is_parked(&looker, &building).await,
            2 => hangs(&looker, &building).await,
            _ => has_ended(&looker, &building).await,
        };
        is_in_order(&running.node.stop().await);
        assert_eq!(building.slot(FAN).await, None);
        let given_up = &last(&building)["given_up"];
        assert_eq!(given_up["loader"], false);
        let expected = [
            "ended_unasked",
            "too_many_failures",
            "silent",
            "ended_unasked",
        ];
        assert_eq!(causes(&building), [expected[at]]);
    }
}

/// It has nothing to do before the stop, and then it has the captures of the whole start. A node whose state writer is parked
/// loses them, and nothing else.
#[tokio::test(start_paused = true)]
async fn a_state_writer_that_fails_is_replaced_and_the_next_one_stores_at_the_stop() {
    for (restarts, then, stored) in [
        (3, ChildState::Running, &["1 AHU-0039"][..]),
        (0, ChildState::Parked, &[]),
    ] {
        let (building, mut running, looker) = a_node().await;
        running.turn_on_the_fan().await;
        let part = Part::StateWriter;
        let limit = |spec: &mut ChildSpec| spec.restart_limit.as_mut().unwrap().restarts = restarts;
        limit(&mut lock(&looker.children).child_mut(part).unwrap().spec);
        let _panics = looker.put_in(part, Fault::Panic);
        until("it panics, and another one comes or none", || {
            looker.look_now();
            // Its entry comes first: the state before it is that of the one that panics.
            !causes(&building).is_empty() && lock(&looker.children).child(part).state == then
        })
        .await;
        until_the_rule_judges(&building, &mut running).await;
        let log = Log::new();
        is_in_order(&running.node.stop().await);
        assert_eq!(rows(&building), stored);
        let lost = log.with("rules=1 cause=\"no state writer came to it\"");
        assert_eq!(lost.len(), usize::from(stored.is_empty()), "{lost:?}");
        assert_eq!(building.slot(FAN).await, None);
    }
}

/// It has no generation, so it goes to the store now and then to ask for one, and somebody has the lock. Each comes back when it
/// was given up, and the next one hangs there as well: five times in less than ten minutes. The restarts after that count for
/// nothing, and the one after the panic before them counts. So two more make three, and the failure after those parks it.
#[tokio::test(start_paused = true)]
async fn a_state_writer_that_hangs_at_the_store_again_and_again_is_not_parked_and_one_that_hangs_elsewhere_is()
 {
    const PART: Part = Part::StateWriter;
    let (building, running, looker) = a_node().await;
    let now = || building.clock.clock().now().monotonic();
    // Its clock goes on only until the next start is due. So it makes no difference how long the start waits for the store.
    let runs_again = || {
        let mut looks = 0;
        while looker.service(PART).0 == ChildState::BackingOff {
            assert!(looks <= 600, "its longest wait is a minute");
            looks += 1;
            assert!(looker.look_after(SECOND / 10, &building.clock, &building.exits));
        }
        wait_until("it runs again", || {
            looker.look_now();
            looker.service(PART).0 == ChildState::Running
        });
    };
    let has_ended = || {
        looker.look_now();
        looker.service(PART).1 == 0
    };
    let other = rusqlite::Connection::open(building.store()).unwrap();
    let no_more =
        "UPDATE base_writer SET generation = 9223372036854775807 WHERE part = 'state_writer'";
    assert_eq!(other.execute(no_more, []), Ok(1));
    looker.panics(PART, ChildState::BackingOff).await;
    runs_again();
    // Nothing here waits for the runtime, so the clock of the node stands still but for the looks.
    let began = now();
    for hang in 1..=5 {
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        let is_there = || looker.is_at_the_store(PART);
        wait_until("it waits for the lock", || {
            let was_there = is_there();
            // One try could be on its way out.
            thread::sleep(SECOND / 100);
            was_there && is_there()
        });
        looker.gives_up(PART, &building);
        assert_eq!(looker.service(PART), (ChildState::BackingOff, 1), "{hang}");
        other.execute_batch("ROLLBACK").unwrap();
        wait_until("it has ended", has_ended);
        runs_again();
    }
    for then in [
        ChildState::BackingOff,
        ChildState::BackingOff,
        ChildState::Parked,
    ] {
        let hangs = looker.put_in(PART, Fault::Block);
        wait_until("it hangs", || hangs.is_taken());
        looker.gives_up(PART, &building);
        assert_eq!(looker.service(PART), (then, 1));
        drop(hangs);
        wait_until("it has ended", has_ended);
        if then == ChildState::BackingOff {
            runs_again();
        }
    }
    // Else the restart after the panic would not have counted any more.
    assert!(now().checked_duration_since(began).unwrap() < 600 * SECOND);
    is_in_order(&running.node.stop().await);
    let parked = changes(&building)
        .into_iter()
        .filter(|it| it["after"] == "parked");
    let causes: Vec<_> = parked.map(|it| it["cause"].clone()).collect();
    assert_eq!(causes, ["too_many_failures"]);
}

/// Its helper hung before it did anything, was given up, and goes on when the next loader works. Were the turn taken in the
/// helper, this would end the turn of the good one, and mark the program that it is at.
#[test]
fn a_start_that_was_given_up_and_goes_on_late_ends_its_own_loader_and_not_the_one_that_works() {
    let mut book = OrderBook::default();
    let gives = |start: Start| {
        let loader = start(&Place::default()).unwrap();
        loader.begin();
        loader
    };
    let hangs = book.start(Heartbeat::default());
    book.give_up();
    let works = gives(book.start(Heartbeat::default()));
    let late = gives(hangs);
    wait_until("one of them ends", || late.has_ended() || works.has_ended());
    assert!(late.has_ended() && !works.has_ended());
}

/// The orders are the node's and not the loader's.
#[tokio::test(start_paused = true)]
async fn an_engine_that_is_ordered_when_the_loader_died_during_the_start_is_made_by_the_next_one() {
    let building = Building::new().await;
    let (parts, _, _ask) = start_with_the_loader_at(&building, Fault::Panic).await;
    parts.supervisor.judge_only(&[]);
    let looker = parts.supervisor.looker();
    until("it has its engine", || {
        looker.look_now();
        is_loading(&parts) == Some(false)
    })
    .await;
    assert_eq!(looker.service(Part::Loader), (ChildState::Running, 0));
    assert!(parts.stop(StopCause::Asked).await.is_in_order());
}

/// The order of the rule waits all the time. The one that was given up could do it, and leaves it to the next one.
#[tokio::test(start_paused = true)]
async fn a_loader_that_was_given_up_and_comes_back_makes_no_engine_and_ends() {
    const BACK_OFF: Duration = Duration::from_secs(3600);
    let building = Building::new().await;
    let (parts, hangs, _ask) = start_with_the_loader_at(&building, Fault::Block).await;
    until("the rule has run", || is_loading(&parts).is_some()).await;
    parts.supervisor.judge_only(&[Part::Loader]);
    let looker = parts.supervisor.looker();
    looker.change(Part::Loader, |spec| spec.back_off.first = BACK_OFF);
    looker.change(Part::Loader, |spec| spec.back_off.longest = BACK_OFF);
    while looker.service(Part::Loader).0 == ChildState::Running {
        assert!(looker.look_after(SECOND, &building.clock, &building.exits));
    }
    looker.change(Part::Loader, |spec| spec.stall_limit = Duration::MAX);
    assert_eq!(looker.service(Part::Loader), (ChildState::BackingOff, 1));
    drop(hangs);
    until("it has ended", || {
        looker.look_now();
        looker.service(Part::Loader).1 == 0
    })
    .await;
    let monitor = parts.fault_events.as_ref().unwrap().monitor();
    let loading = Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Loading));
    assert_eq!(next_answer(&monitor, &building).await, loading);

    building.clock.advance(BACK_OFF);
    looker.until(Part::Loader, ChildState::Running).await;
    until("it has its engine", || is_loading(&parts) == Some(false)).await;
    assert!(parts.stop(StopCause::Asked).await.is_in_order());
}
