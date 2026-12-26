//! What the service manager hears of a node, over looks that the test makes on a clock of its own. It listens on a real socket.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};

use proptest::collection::vec;
use proptest::prelude::*;

use super::ending::by_hand;
use super::*;
use crate::node::service_manager::tests::{PING, PING_OF_A_STOP, QUESTION, READY, STEP, STOPPING};
use crate::node::start::site::or_stop;
use crate::node::start::{LONGEST_STEP, on_disk};
use crate::node::tests::building::Listener;

/// A supervisor whose looks the test makes, and the service manager that it tells. It has one core part.
struct Life {
    supervisor: Supervisor,
    looks: Looks,
    ask: watch::Sender<bool>,
    clock: SimulatedClock,
    driver: Heartbeat,
    /// What the runtimes answer in each look.
    answers: Answers,
    listener: Listener,
    /// Each look that the thread is asked for.
    looks_now: mpsc::Receiver<()>,
    /// The thread is at the exit of the process, and that hangs.
    is_at_the_exit: bool,
    _folder: Folder,
}

impl Life {
    /// The start of a node.
    fn new() -> Self {
        let folder = Folder::new();
        let listener = Listener::in_folder(&folder);
        let (watched, driver) = Watched::with_driver();
        let (mut children, clock) = (watched.children, watched.clock);
        children.is_starting = true;
        let exits = Exits::default();
        let (now, looks_now) = channel();
        let supervisor = Supervisor {
            reporter: Reporter::to(listener.manager()),
            now,
            ..by_hand(children, &exits)
        };
        let (ask, asked) = watch::channel(false);
        let looks = Looks {
            children: Arc::clone(&supervisor.children),
            asked,
            exit: exits.door(),
            reporter: supervisor.reporter.clone(),
        };
        Self {
            supervisor,
            looks,
            ask,
            clock,
            driver,
            answers: Answers::default(),
            listener,
            looks_now,
            is_at_the_exit: false,
            _folder: folder,
        }
    }

    /// One that serves, and has said so.
    fn serving() -> Self {
        let mut life = Self::new();
        life.supervisor.is_up();
        assert_eq!(life.look(), [READY]);
        life
    }

    /// Makes the look that the thread makes `time` after the last one, unless that is at the exit.
    fn look_unheard(&mut self, time: Duration) {
        self.clock.advance(time);
        let now = self.clock.clock().now().monotonic();
        let look = AssertUnwindSafe(|| self.looks.once(now, self.answers));
        self.is_at_the_exit = self.is_at_the_exit || catch_unwind(look).is_err();
    }

    /// The same, and gives what the service manager gets from it.
    fn look_after(&mut self, time: Duration) -> Vec<String> {
        self.look_unheard(time);
        self.listener.take()
    }

    /// The same a second after the last look, with a driver that goes on.
    fn look(&mut self) -> Vec<String> {
        self.driver.mark();
        self.look_after(SECOND)
    }

    /// The start comes to a step with this limit.
    fn begins_a_step(&self, limit: Duration) -> Vec<String> {
        self.supervisor.begins_a_step(limit);
        self.listener.take()
    }
}

/// Each look has a ping, and they come once a second. That is as often as systemd is to have one twice.
#[test]
fn a_node_that_does_well_says_once_that_it_is_ready_and_pings_in_every_second_of_ten_minutes() {
    let mut life = Life::new();
    for _ in 0..30 {
        assert_eq!(life.look(), [""; 0], "no step has begun");
    }
    life.supervisor.is_up();
    assert_eq!(life.look(), [READY]);
    for second in 0..600 {
        assert_eq!(life.look(), [PING], "{second}");
    }
}

/// The exit hangs, or the process would be gone.
#[test]
fn a_core_part_that_is_silent_ends_the_pings_in_the_look_that_finds_it() {
    let mut life = Life::serving();
    for silent in 1..specs::DRIVER.stall_limit.as_secs() {
        assert_eq!(life.look_after(SECOND), [PING], "{silent}");
    }
    for _ in 0..100 {
        assert_eq!(life.look_after(SECOND), [""; 0]);
        assert!(life.is_at_the_exit);
    }
}

/// A core part can fail while others still start, and the exit can hang then.
#[test]
fn a_start_whose_core_part_has_failed_gets_no_more_time() {
    let mut life = Life::new();
    assert_eq!(life.begins_a_step(LONGEST_STEP), [STEP]);
    lock(&life.supervisor.children).failed = Some(Part::Driver);
    assert_eq!(life.look(), [""; 0]);
    assert_eq!(life.begins_a_step(LONGEST_STEP), [""; 0]);
}

/// Whatever has become of it, and however long that lasts.
#[test]
fn no_state_of_a_service_ends_the_pings() {
    let services = [
        (Part::Recorder, specs::RECORDER),
        (Part::Loader, specs::LOADER),
        (Part::StateWriter, specs::STATE_WRITER),
        (Part::Api, specs::API),
    ];
    let longer_than_its_limit = 0..specs::API.stall_limit.as_secs() + 10;
    let mut life = Life::serving();
    let _silent = services.map(|(part, spec)| {
        let silent = life.supervisor.watch(part, spec);
        life.supervisor.runs(part);
        silent
    });
    for _ in longer_than_its_limit.clone() {
        assert_eq!(life.look(), [PING]);
    }
    let is_stalled = lock(&life.supervisor.children).child(Part::Api).state == ChildState::Stalled;
    assert!(is_stalled);
    // The runtime of the services does nothing from here on.
    life.answers.services = Some(Answer::Nothing);
    for state in [
        ChildState::Starting,
        ChildState::BackingOff,
        ChildState::Parked,
    ] {
        for child in &mut lock(&life.supervisor.children).list[1..] {
            child.state = state;
        }
        for _ in longer_than_its_limit.clone() {
            assert_eq!(life.look(), [PING], "{state}");
        }
    }
}

/// The driver is silent all the time, and so is the exit at the end. Without the pings systemd would cut off the releases.
#[test]
fn a_stop_with_a_silent_part_pings_and_asks_for_time_in_every_look_until_its_limit_and_then_no_more()
 {
    let mut life = Life::serving();
    life.ask.send_replace(true);
    assert_eq!(life.look_after(SECOND), [STOPPING]);
    for second in 1..specs::whole_stop().as_secs() {
        assert_eq!(life.look_after(SECOND), [PING_OF_A_STOP], "{second}");
    }
    for _ in 0..100 {
        assert_eq!(life.look_after(SECOND), [""; 0]);
        assert!(life.is_at_the_exit);
    }
}

/// A node that nobody has started like that does what it always did.
#[test]
fn the_look_that_tells_of_a_stop_is_asked_for_when_the_stop_begins_and_only_when_somebody_listens()
{
    for listens in [true, false] {
        let mut life = Life::serving();
        life.supervisor.reporter.take_if(|_| !listens);
        assert!(life.supervisor.begins_to_stop());
        assert_eq!(life.looks_now.try_recv().is_ok(), listens);
    }
}

#[test]
fn nothing_is_sent_after_the_last_step_of_a_stop_also_when_a_look_has_decided_to_before_it() {
    let mut life = Life::serving();
    assert!(life.supervisor.begins_to_stop());
    assert_eq!(life.look(), [STOPPING]);
    let decided = lock(&life.supervisor.children).stage();
    assert!(life.supervisor.has_stopped());
    life.supervisor.reporter.as_ref().unwrap().look(decided);
    for _ in 0..100 {
        assert_eq!(life.look(), [""; 0]);
    }
}

/// The socket is full, or it is gone and comes back as another one. The node is told to stop meanwhile, or not. The one that
/// looks is the one that ends the process, so it may wait for nobody.
#[test]
fn what_is_due_arrives_once_there_is_room_and_a_ping_that_was_lost_is_not_sent_again() {
    let starts = || {
        let life = Life::new();
        life.supervisor.is_up();
        life
    };
    let no_ready = [STOPPING, PING_OF_A_STOP];
    for is_full in [true, false] {
        for (mut life, is_asked, expected) in [
            (starts(), false, [READY, PING]),
            (starts(), true, no_ready),
            (Life::serving(), false, [PING, PING]),
            (Life::serving(), true, no_ready),
        ] {
            let (log, began) = (Log::new(), Instant::now());
            match is_full {
                true => life.listener.fill(),
                false => life.listener.goes(),
            }
            for look in 0..50 {
                life.ask.send_replace(is_asked && look >= 5);
                life.driver.mark();
                life.look_unheard(SECOND);
            }
            assert!(began.elapsed() < 10 * SECOND, "it waits for the socket");
            match is_full {
                true => assert_eq!(life.listener.take(), [""; 0]),
                false => life.listener.comes(),
            }
            assert_eq!([life.look(), life.look()].concat(), expected);
            let lines = log.with("service manager");
            let [lost, back] = &*lines else {
                panic!("{lines:?}");
            };
            assert!(lost.starts_with("WARN a message to the service manager does not get through"));
            assert!(back.starts_with("INFO the messages to the service manager get through again"));
        }
    }
}

/// The steps before it have a longer limit than a question.
#[test]
fn the_request_of_the_step_that_runs_arrives_once_there_is_room_and_once_only() {
    let mut life = Life::new();
    life.listener.fill();
    life.supervisor.begins_a_step(LONGEST_STEP);
    life.supervisor.begins_a_step(10 * SECOND);
    assert_eq!(life.look(), [""; 0], "that makes room");
    assert_eq!(life.look(), [QUESTION]);
    for _ in 0..30 {
        assert_eq!(life.look(), [""; 0], "the step hangs");
    }
    assert_eq!(life.begins_a_step(LONGEST_STEP), [STEP]);
}

/// The request waits for the lock of a look here, so work that did not wait for the request would begin before it.
#[test]
fn the_work_of_a_step_and_of_a_question_begins_when_its_request_is_there() {
    for (is_a_question, request) in [(false, STEP), (true, QUESTION)] {
        let life = Life::new();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let has_begun = Arc::new(AtomicBool::new(false));
        let looks = lock(&life.supervisor.children);
        thread::scope(|scope| {
            let step = scope.spawn(|| {
                let (supervisor, begins) = (&life.supervisor, Arc::clone(&has_begun));
                let work = move || begins.store(true, Ordering::SeqCst);
                runtime.block_on(async {
                    if is_a_question {
                        let asked = &life.looks.asked;
                        or_stop(supervisor, asked, async { work() }).await
                    } else {
                        on_disk(supervisor, Part::Store, work).await
                    }
                })
            });
            thread::sleep(SECOND / 5);
            assert!(!has_begun.load(Ordering::SeqCst), "{request}");
            assert_eq!(life.listener.take(), [""; 0]);
            drop(looks);
            step.join().unwrap().unwrap();
        });
        assert!(has_begun.load(Ordering::SeqCst));
        assert_eq!(life.listener.take(), [request]);
    }
}

#[derive(Clone, Copy, Debug)]
enum Event {
    /// A look, so many seconds after the last one.
    Look(u32),
    /// The start comes to a step with a limit of so many seconds.
    StepBegins(u64),
    EveryPartIsUp,
    StopIsAskedFor,
    StopBegins,
    CorePartEnds,
    LastStepIsThrough,
    SocketGoes,
    SocketComes,
}

fn event() -> impl Strategy<Value = Event> {
    prop_oneof![
        12 => prop_oneof![8 => Just(1), 1 => 2..100_u32].prop_map(Event::Look),
        4 => (10..=20_u64).prop_map(Event::StepBegins),
        1 => Just(Event::EveryPartIsUp),
        1 => Just(Event::StopIsAskedFor),
        1 => Just(Event::StopBegins),
        1 => Just(Event::CorePartEnds),
        1 => Just(Event::LastStepIsThrough),
        2 => Just(Event::SocketGoes),
        3 => Just(Event::SocketComes),
    ]
}

/// What is so by the events until now, and what the service manager has heard.
#[derive(Default)]
struct Facts {
    is_up: bool,
    is_asked: bool,
    has_failed: bool,
    /// A look has seen the request, or the node has begun by itself.
    stops: bool,
    is_over: bool,
    is_deaf: bool,
    /// The limit of the last step, until its request has arrived.
    due: Option<u64>,
    has_ready: bool,
    has_stopping: bool,
}

impl Facts {
    /// Takes the event, and gives what the service manager has to get from it.
    fn after(&mut self, event: Event) -> Option<String> {
        let is_look = matches!(event, Event::Look(_));
        match event {
            Event::Look(_) => {
                self.stops |= self.is_asked;
                self.is_over |= self.has_failed && !self.stops;
            }
            Event::StepBegins(limit) if !self.is_up && !self.stops && !self.is_over => {
                self.due = Some(limit);
            }
            Event::StepBegins(_) => return None,
            Event::EveryPartIsUp => self.is_up = true,
            Event::StopIsAskedFor => self.is_asked = true,
            Event::StopBegins => self.stops = true,
            Event::CorePartEnds => self.has_failed = true,
            Event::LastStepIsThrough => self.is_over = true,
            Event::SocketGoes => self.is_deaf = true,
            Event::SocketComes => self.is_deaf = false,
        }
        let is_sent = is_look || matches!(event, Event::StepBegins(_));
        if self.is_over || self.is_deaf || !is_sent {
            return None;
        }
        let text = if self.stops {
            let is_first = !std::mem::replace(&mut self.has_stopping, true);
            if is_first { STOPPING } else { PING_OF_A_STOP }
        } else if self.is_up {
            let is_first = !std::mem::replace(&mut self.has_ready, true);
            if is_first { READY } else { PING }
        } else {
            let limit = self.due.take()?;
            return Some(format!("EXTEND_TIMEOUT_USEC={}000000", limit + 5));
        };
        Some(text.to_owned())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, failure_persistence: None, ..ProptestConfig::default() })]

    /// The second half holds the messages against what must never happen, whatever the first one makes of the events.
    #[test]
    fn in_any_order_of_events_nothing_is_missing_and_nothing_goes_out_that_may_not(events in vec(event(), 1..60)) {
        let (mut life, mut facts, mut heard) = (Life::new(), Facts::default(), Vec::new());
        for (at, event) in events.into_iter().enumerate() {
            let said = match event {
                Event::Look(seconds) => {
                    life.driver.mark();
                    life.look_after(seconds * SECOND)
                }
                Event::StepBegins(limit) => life.begins_a_step(Duration::from_secs(limit)),
                Event::EveryPartIsUp => { life.supervisor.is_up(); Vec::new() }
                Event::StopBegins => { let _ = life.supervisor.begins_to_stop(); Vec::new() }
                Event::LastStepIsThrough => { let _ = life.supervisor.has_stopped(); Vec::new() }
                Event::CorePartEnds => { lock(&life.supervisor.children).failed = Some(Part::Driver); Vec::new() }
                Event::SocketGoes if !facts.is_deaf => { life.listener.goes(); Vec::new() }
                Event::SocketComes if facts.is_deaf => { life.listener.comes(); Vec::new() }
                Event::StopIsAskedFor => { life.ask.send_replace(true); Vec::new() }
                Event::SocketGoes | Event::SocketComes => Vec::new(),
            };
            let expected: Vec<_> = facts.after(event).into_iter().collect();
            prop_assert_eq!(&said, &expected, "{} {:?}", at, event);
            heard.extend(said);
        }
        let has = |text: &String, words: &str| text.contains(words);
        let ready = heard.iter().position(|text| text == READY);
        let stops = heard.iter().position(|text| has(text, "STOPPING=1"));
        prop_assert!(ready.is_none_or(|ready| !heard[ready + 1..].contains(&heard[ready])));
        prop_assert!(ready.is_none() || stops.is_none() || ready < stops);
        for (at, text) in heard.iter().enumerate() {
            let (is_told, stops) = (ready.is_some_and(|ready| ready < at), stops.is_some_and(|stops| stops <= at));
            prop_assert!(!has(text, PING) || is_told || stops, "a ping before READY=1");
            prop_assert!(!has(text, "EXTEND") || has(text, PING) == stops && (stops || !is_told));
            prop_assert!(!stops || has(text, PING) && has(text, "EXTEND"));
        }
    }
}
