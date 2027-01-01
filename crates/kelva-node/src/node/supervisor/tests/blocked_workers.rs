//! A node of which a runtime has workers that are blocked.
//!
//! The device, whoever asks the API and the clock have a runtime of their own, and the test itself is in none. The core and
//! the services of the node have one runtime here, unless the test says that they have [two](Site::with_two).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::ThreadId;

use kelva_base::id::PointId;
use kelva_points::command::{AskedEnd, Outcome, Refusal, WriteRequest};
use kelva_points::sample::Value;
use tokio::runtime::{Builder, Runtime};
use tokio::select;
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};

use super::hanging::wait_until;
use super::wake::Wake;
use super::*;
use crate::node::Node;
use crate::node::service_manager::tests::{PING, PING_OF_A_STOP};
use crate::node::tests::building::{Api, Listener, ON, Running, fan, setpoint};
use crate::node::tests::failing::{CORE, assert_the_next_start_goes_on};
use crate::node::tests::releasing::request;

const FAN: Simulated = Simulated::SupplyFanCommand;

/// A runtime with so many workers.
pub struct Workers {
    pub runtime: Runtime,
    count: usize,
}

/// A node, and what is around it.
pub struct Site {
    pub outside: Runtime,
    pub building: Building,
    /// Where the task of the node runs, with its core.
    pub core: Workers,
    /// Where its services run, when that is another one.
    services: Option<Workers>,
    /// The service manager that has started it.
    pub listener: Listener,
}

impl Site {
    /// A node on one runtime.
    pub fn new(workers: usize) -> (Self, Running) {
        Self::of(Workers::new(workers), None)
    }

    /// A node with a runtime of so many workers for its core, and one for its services.
    pub fn with_two(core: usize, services: usize) -> (Self, Running) {
        Self::of(Workers::new(core), Some(Workers::new(services)))
    }

    fn of(core: Workers, services: Option<Workers>) -> (Self, Running) {
        let outside = Workers::new(2).runtime;
        let mut building = outside.block_on(Building::new());
        building.services = { services.as_ref() }.map(|it| it.runtime.handle().clone());
        let listener = Listener::in_folder(&building.folder);
        building.manager = listener.manager();
        let running = core.runtime.block_on(building.start("first"));
        // On Linux ten messages fill it, and a start has more.
        listener.take();
        let site = Self {
            outside,
            building,
            core,
            services,
            listener,
        };
        (site, running)
    }

    fn has_one_runtime(&self) -> bool {
        self.services.is_none()
    }

    /// How many such messages the service manager has got since this was asked last.
    pub fn heard(&self, message: &str) -> usize {
        let messages = self.listener.take().into_iter();
        messages.filter(|it| it == message).count()
    }

    /// The node is to end its process, and that hangs. Then nothing is sent any more, however long that lasts.
    fn assert_that_no_ping_follows_the_exit(&self) {
        assert!(self.building.exits.has_one());
        self.listener.take();
        thread::sleep(5 * SECOND / 2);
        assert_eq!(self.listener.take(), [""; 0]);
    }

    /// The runtime of its services.
    pub fn services(&self) -> &Workers {
        self.services.as_ref().unwrap_or(&self.core)
    }
}

impl Workers {
    pub fn new(count: usize) -> Self {
        let mut runtime = Builder::new_multi_thread();
        let runtime = runtime.worker_threads(count).enable_all().build();
        Self {
            runtime: runtime.unwrap(),
            count,
        }
    }

    /// Blocks each worker of which `is_blocked` says so, until what this gives is dropped. It is asked once for each.
    fn block_where(
        &self,
        is_blocked: impl Fn(ThreadId) -> bool + Send + Sync + 'static,
    ) -> Vec<Sender<()>> {
        let workers = self.count;
        let shared = Arc::new((AtomicUsize::new(0), is_blocked));
        let hold = |_| {
            let (lets_go, held) = channel::<()>();
            let shared = Arc::clone(&shared);
            self.runtime.spawn(async move {
                let (arrived, is_blocked) = &*shared;
                arrived.fetch_add(1, Ordering::SeqCst);
                // So that no worker gets two of them.
                while arrived.load(Ordering::SeqCst) < workers {
                    thread::sleep(SECOND / 10_000);
                }
                if is_blocked(thread::current().id()) {
                    let _ = held.recv();
                }
            });
            lets_go
        };
        let holds = (0..workers).map(hold).collect();
        wait_until("every worker has one of them", || {
            self.runtime.spawn(async {});
            shared.0.load(Ordering::SeqCst) == workers
        });
        holds
    }

    pub fn block_all(&self) -> Vec<Sender<()>> {
        self.block_where(|_| true)
    }

    pub fn threads(&self) -> Vec<ThreadId> {
        let (tell, told) = channel();
        let _none = self.block_where(move |worker| {
            tell.send(worker).unwrap();
            false
        });
        told.iter().take(self.count).collect()
    }

    /// Blocks this worker right after a timer has woken it, until what this gives is dropped. It drives the timers of its
    /// runtime then, and the others are asleep and do not know that nobody does any more.
    pub fn block(&self, worker: ThreadId) -> Sender<()> {
        for _ in 0..100 {
            // It alone can take the timers over.
            let others = self.block_where(move |this| this != worker);
            let (lets_go, held) = channel::<()>();
            let (tell, told) = channel();
            self.runtime.spawn(async move {
                sleep(SECOND / 20).await;
                let is_this_one = thread::current().id() == worker;
                tell.send(is_this_one).unwrap();
                if is_this_one {
                    let _ = held.recv();
                }
            });
            thread::sleep(SECOND / 50);
            drop(others);
            if told.recv().unwrap() {
                return lets_go;
            }
        }
        panic!("no timer wakes this worker");
    }
}

/// Has the task of the node run on `core` until `meanwhile` is through. That ends the test when the node is to stop.
pub fn while_it_runs(core: &Workers, node: &mut Node, meanwhile: impl FnOnce()) {
    let (tell, told) = oneshot::channel::<()>();
    thread::scope(|scope| {
        let runs = scope.spawn(|| {
            core.runtime.block_on(async {
                select! {
                    why = node.until_it_is_to_stop() => panic!("{why:?}, and the node can go on"),
                    _ = told => {}
                }
            });
        });
        meanwhile();
        drop(tell);
        runs.join().unwrap();
    });
}

/// Commands a point over the API until the claim is in force. The store of a node on a busy disk can be too slow for a claim.
/// Then the node is right to refuse it, or to say that nobody knows yet, and to say: ask again with the same key.
fn command(outside: &Runtime, api: Api, point: PointId, value: &Json, ends: &Json) {
    // Each value here is commanded once: three numbers, and the one of the fan that is none.
    let key = value["number"].to_string();
    let body = json!({
        "value": value, "level": "operator", "by": "Ada", "reason": "Filter change", "ends": ends,
    });
    let in_force = async {
        loop {
            let (status, answer) = api.command_with_key(&key, point, &body).await.unwrap();
            if answer["ask_again_with"] != "same_key" {
                break assert_eq!(status, 200, "{answer}");
            }
            sleep(SECOND).await;
        }
    };
    // A runtime whose timers stand still may never answer.
    outside.block_on(async { timeout(30 * SECOND, in_force).await.unwrap() });
}

/// The worker is blocked for longer than a core part may be silent. Meanwhile one claim is renewed, and the other one
/// runs out.
fn lose_a_worker(
    (site, mut running): (Site, Running),
    of: impl Fn(&Site) -> &Workers,
    which: usize,
) {
    const LEASE: Duration = Duration::from_secs(11);
    const LATE: Duration = Duration::from_secs(5);
    let (building, outside, workers) = (&site.building, &site.outside, of(&site));
    let worker = workers.threads()[which];
    let set = |degrees: f64| {
        let unit = json!({"code": "DEG_C", "scale": "absolute"});
        let value = json!({"kind": "number", "number": degrees, "unit": unit});
        command(outside, running.api, setpoint(), &value, &Json::Null);
    };
    set(20.0);
    let ends = json!({"after_ms": 11_000});
    let is_on = json!({"kind": "boolean", "boolean": true});
    // The node goes by this clock, which falls behind on a busy machine.
    let now = || building.clock.clock().now().monotonic();
    let asked = now();
    command(outside, running.api, fan(), &is_on, &ends);
    let answered = now();

    let blocked = workers.block(worker);
    while_it_runs(&site.core, &mut running.node, || {
        thread::scope(|scope| {
            // It is watched by itself, so that a renewal which takes long does not count as a release that is late.
            let released = scope.spawn(|| {
                while outside.block_on(building.slot(FAN)) == Some(ON) {
                    assert!(now() < answered.saturating_add(LEASE + LATE), "it goes on");
                    thread::sleep(SECOND / 100);
                }
                now()
            });
            for degrees in [21.0, 22.0] {
                set(degrees);
                thread::sleep(3 * SECOND);
            }
            assert!(released.join().unwrap() >= asked.saturating_add(LEASE));
        });
        // The timers went on, and so did every mark.
        assert!(!building.exits.has_one());
    });
    drop(blocked);
    let stopped = site.core.runtime.block_on(running.node.stop());
    assert!(stopped.is_in_order(), "{:?}", stopped.steps);
}

/// Without a wake-up from outside every timer of its runtime would stand still. The process would end for it when that is the
/// one of the core.
#[test]
fn a_claim_is_renewed_and_another_one_is_released_in_time_whichever_worker_of_either_runtime_is_blocked()
 {
    thread::scope(|scope| {
        for (workers, which) in [(2, 0), (2, 1), (4, 0), (4, 1), (4, 2), (4, 3)] {
            scope.spawn(move || lose_a_worker(Site::new(workers), Site::services, which));
        }
        for which in [0, 1] {
            scope.spawn(move || lose_a_worker(Site::with_two(2, 2), |site| &site.core, which));
            scope.spawn(move || lose_a_worker(Site::with_two(2, 2), Site::services, which));
        }
    });
}

/// As a schedule will renew one. The orders of the API wake the core from another runtime, and here nobody gives any.
fn renew_on_the_core_itself(which: usize) {
    const LEASE: Duration = Duration::from_secs(8);
    // What a store on a busy disk comes to. The answers of the API say to ask again after them.
    const IS_TOO_SLOW: [Refusal; 2] = [Refusal::StorageFailed, Refusal::StorageNotKnown];
    let (site, mut running) = Site::with_two(2, 2);
    let worker = site.core.threads()[which];
    let commands = &running.node.parts.authority.as_ref().unwrap().commands;
    let commands = commands.clone();
    let (tell, told) = channel();
    site.core.runtime.spawn(async move {
        for degrees in [20.0, 21.0, 22.0, 23.0, 24.0] {
            let outcome = loop {
                let renewal = commands.write(WriteRequest {
                    end: AskedEnd::After(LEASE),
                    ..request(&degrees.to_string(), setpoint(), Value::Number(degrees))
                });
                match renewal.await.outcome {
                    Outcome::Unknown => {}
                    Outcome::Refused(why) if IS_TOO_SLOW.contains(&why.rule) => {}
                    outcome => break outcome,
                }
                sleep(SECOND).await;
            };
            let _ = tell.send(outcome);
            sleep(3 * SECOND).await;
        }
    });
    let is_renewed = || assert_eq!(told.recv_timeout(LEASE), Ok(Outcome::Applied));
    is_renewed();
    let blocked = site.core.block(worker);
    while_it_runs(&site.core, &mut running.node, || {
        for _ in 0..4 {
            is_renewed();
        }
        assert!(!site.building.exits.has_one());
    });
    drop(blocked);
    let stopped = site.core.runtime.block_on(running.node.stop());
    assert!(stopped.is_in_order(), "{:?}", stopped.steps);
}

/// Only the wake-up from outside keeps the timers of the core going then.
#[test]
fn the_core_renews_a_claim_while_one_of_its_workers_is_blocked_and_nobody_asks_anything() {
    thread::scope(|scope| {
        for which in [0, 1] {
            scope.spawn(move || renew_on_the_core_itself(which));
        }
    });
}

/// Nobody is left who could do anything for the core but the thread of the supervisor.
fn block_the_core((site, running): (Site, Running)) {
    let (building, claim) = (
        &site.building,
        site.outside.block_on(running.turn_on_the_fan()),
    );
    let looker = running.node.parts.supervisor.looker();
    let blocked = site.core.block_all();
    // A look that is asked for has the answers of the one before it.
    wait_until("the core is known to be silent", || {
        lock(&looker.children).answers.core == Some(Answer::Nothing)
    });
    let (mut looks, mut pings) = (0, 0);
    while looker.look_after(SECOND, &building.clock, &building.exits) {
        looks += 1;
        assert!(looks <= 15, "the process goes on");
        pings += site.heard(PING);
    }
    pings += site.heard(PING);
    // The first one may have had that the node is ready.
    assert!(pings + 1 >= looks, "{pings} {looks}");
    site.assert_that_no_ping_follows_the_exit();
    let exits = building.exits.take();
    // Each of them was silent first by chance.
    let is_of_the_core = match *exits {
        [CoreFault::Silent(part)] => CORE.contains(&part),
        [CoreFault::CoreRuntime] => true,
        _ => false,
    };
    assert!(is_of_the_core, "{exits:?}");
    drop((blocked, looker));
    building.exits.let_go();
    site.core.runtime.block_on(async {
        running.crash().await;
        assert_the_next_start_goes_on(building, &claim).await;
    });
}

#[test]
fn a_node_whose_core_has_no_worker_left_ends_the_process_and_the_next_start_has_its_claims() {
    block_the_core(Site::new(2));
    block_the_core(Site::with_two(2, 2));
}

/// The API is a task there, so it can do nothing either. It is stalled neither then nor as soon as the runtime goes on.
fn block_the_services((site, running): (Site, Running)) {
    let building = &site.building;
    let supervisor = &running.node.parts.supervisor;
    supervisor.judge_only(&[Part::Api]);
    let looker = supervisor.looker();
    let answers = |services| {
        let of_another = if site.has_one_runtime() {
            services
        } else {
            Answer::InTime
        };
        let expected = Answers {
            core: Some(of_another),
            services: Some(services),
        };
        wait_until("a look has asked the runtimes", || {
            lock(&looker.children).answers == expected
        });
    };
    let runs_after_a_look = || {
        assert!(looker.look_after(SECOND, &building.clock, &building.exits));
        lock(&looker.children).child(Part::Api).state == ChildState::Running
    };
    answers(Answer::InTime);
    let blocked = site.services().block_all();
    answers(Answer::Nothing);
    site.listener.take();
    let mut pings = 0;
    for look in 0..100 {
        assert!(runs_after_a_look(), "{look}");
        pings += site.heard(PING);
    }
    // That of the last look can come a moment later.
    assert!(pings >= 99, "{pings}");
    drop(blocked);
    answers(Answer::InTime);
    assert!(runs_after_a_look());
    let stopped = site.core.runtime.block_on(running.node.stop());
    assert!(stopped.is_in_order(), "{:?}", stopped.steps);
}

#[test]
fn a_service_on_a_runtime_whose_every_worker_is_blocked_is_not_stalled() {
    block_the_services(Site::new(2));
    block_the_services(Site::with_two(2, 2));
}

/// The last fault of the kit. Each part has a node of its own.
#[test]
fn a_core_part_that_blocks_its_thread_ends_the_process_and_the_next_start_has_its_claims() {
    thread::scope(|scope| {
        for part in CORE {
            scope.spawn(move || {
                let (site, running) = Site::new(2);
                let (building, claim) = (
                    &site.building,
                    site.outside.block_on(running.turn_on_the_fan()),
                );
                let supervisor = &running.node.parts.supervisor;
                supervisor.judge_only(&[part]);
                let looker = supervisor.looker();
                let blocks = supervisor.put_in(part, Fault::Block);
                wait_until("the part blocks its thread", || blocks.is_taken());
                let mut looks = 0;
                while looker.look_after(SECOND, &building.clock, &building.exits) {
                    looks += 1;
                    assert!(looks <= 15, "the process goes on without the {part}");
                }
                site.assert_that_no_ping_follows_the_exit();
                assert_eq!(building.exits.take(), [CoreFault::Silent(part)]);
                drop((blocks, looker));
                building.exits.let_go();
                site.core.runtime.block_on(async {
                    running.crash().await;
                    assert_the_next_start_goes_on(building, &claim).await;
                });
            });
        }
    });
}

/// No timer goes on, so no step is given up. The clock of the supervisor does go on.
#[test]
fn a_stop_that_never_ends_is_ended_at_its_limit_and_the_claims_are_kept() {
    let (site, running) = Site::new(2);
    let building = &site.building;
    site.outside.block_on(running.turn_on_the_fan());
    let Running { mut node, ask, .. } = running;
    let looker = node.parts.supervisor.looker();
    let blocked = site.core.block_all();
    thread::scope(|scope| {
        let stops = scope.spawn(|| {
            site.core.runtime.block_on(async {
                assert_eq!(node.until_it_is_to_stop().await, Why::Asked);
                node.stop().await
            })
        });
        ask.send_replace(true);
        wait_until("the stop has begun", || {
            lock(&looker.children).stopping == Some(Part::Api)
        });
        // A look counts the time since the one before it, so the first of all counts none. Whether the supervisor has made
        // that one by itself by now depends on how long the node took to come this far. After this one it has, either way.
        let moment = Duration::from_nanos(1);
        assert!(looker.look_after(moment, &building.clock, &building.exits));
        let whole = specs::whole_stop().as_secs();
        let (mut looks, mut pings) = (0, 0);
        // The thread lets go of its lock before it tells of the end, so this goes by what the look decided.
        while !lock(&looker.children).is_ending {
            assert!(looks < whole, "nobody ends the stop");
            looker.look_after(SECOND, &building.clock, &building.exits);
            looks += 1;
            pings += site.heard(PING_OF_A_STOP);
        }
        wait_until("the process is ended", || building.exits.has_one());
        pings += site.heard(PING_OF_A_STOP);
        // The first look can have announced the stop, and the last one has nothing.
        assert!(pings as u64 + 2 >= looks, "{pings} {looks}");
        site.assert_that_no_ping_follows_the_exit();
        // A look counts for a second at most, so the stop takes one for each of its seconds. The thread also looks by itself,
        // when this one has not asked for a second of real time, and those looks count as well.
        let looked = looker.seconds_of_the_stop();
        assert!(looked >= whole, "{looks} {looked}");
        let expected = CoreFault::StopTooLong(Some(Part::Api));
        assert_eq!(building.exits.take(), [expected]);
        assert_eq!(building.ledger(), ["applied - - -"]);
        assert_eq!(site.outside.block_on(building.slot(FAN)), Some(ON));

        // A stop that comes to its end after all does not end the process a second time.
        drop(blocked);
        let stopped = stops.join().unwrap();
        assert!(!stopped.supervisor.as_ref().unwrap().has_stopped());
    });
}

/// The runtime goes before the supervisor at the end of a process. Whoever sends a task into it then gets no panic, and
/// the task does not run.
#[test]
fn a_wake_up_runs_while_a_worker_is_free_and_is_dropped_by_a_runtime_that_is_gone() {
    let runtime = Runtime::new().unwrap();
    let mut wake = Wake::of(runtime.handle().clone());
    assert_eq!(wake.answer(), Answer::InTime, "none was sent");
    wake.send();
    wait_until("it has run", || wake.answer() == Answer::InTime);

    let one = Builder::new_multi_thread()
        .worker_threads(1)
        .build()
        .unwrap();
    let mut held_up = Wake::of(one.handle().clone());
    let lets_go = block_the_one_of(&one);
    for _ in 0..2 {
        held_up.send();
    }
    assert_eq!(held_up.answer(), Answer::Nothing);
    drop(lets_go);
    wait_until("both have run", || held_up.answer() == Answer::InTime);

    runtime.shutdown_background();
    wake.send();
    assert_eq!(wake.answer(), Answer::Nothing);
}

/// A worker that is blocked until what this gives is dropped.
fn block_the_one_of(runtime: &Runtime) -> Sender<()> {
    let (lets_go, held) = channel::<()>();
    let (tell, told) = channel();
    runtime.spawn(async move {
        tell.send(()).unwrap();
        let _ = held.recv();
    });
    told.recv().unwrap();
    lets_go
}

#[test]
fn a_runtime_that_has_run_an_older_wake_up_only_is_late_and_not_silent() {
    let one = Workers::new(1).runtime;
    let mut wake = Wake::of(one.handle().clone());
    let ran = |wake: &Wake| wake.ran.count.load(Ordering::Relaxed);
    wake.send();
    wait_until("the first one has run", || ran(&wake) == 1);
    let blocked = block_the_one_of(&one);
    wake.send();
    assert_eq!(wake.answer(), Answer::Late);
    wake.send();
    assert_eq!(wake.answer(), Answer::Nothing);
    drop(blocked);
    wait_until("all have run", || ran(&wake) == 3);
    assert_eq!(wake.answer(), Answer::InTime);
}

/// It may do nothing for days before a person starts the node again.
#[test]
fn no_more_than_thirty_wake_ups_wait_in_a_runtime_that_does_nothing_and_each_look_sends_one_again_after_that()
 {
    let one = Workers::new(1).runtime;
    let mut wake = Wake::of(one.handle().clone());
    for time in 1..=2 {
        let blocked = block_the_one_of(&one);
        for _ in 0..100 {
            wake.send();
        }
        assert_eq!(one.metrics().global_queue_depth(), 30, "{time}");
        assert_eq!(wake.answer(), Answer::Nothing, "{time}");
        drop(blocked);
        wait_until("they have run", || wake.answer() == Answer::InTime);
    }
}
