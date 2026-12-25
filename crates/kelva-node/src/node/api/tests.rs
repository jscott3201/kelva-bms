//! The API of a whole node fails, and another one takes its place.
//!
//! Only the test has the supervisor look here. So it says when a failure is found, and the log of the test has every line.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::fs;
use std::io::ErrorKind;
use std::net;
use std::panic::panic_any;
use std::process::Command;
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::MonotonicTime;
use kelva_base::id::ClaimId;
use kelva_base::store::faults::At;
use kelva_base::supervision::ChildState;
use kelva_base::supervision::faults::{Fault, Injected};
use kelva_bench_device::Point as Simulated;
use kelva_points::command::{Answer, AskedEnd, Outcome, Refusal, WriteRequest};
use kelva_points::sample::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::select;
use tokio::time::{pause, resume, sleep, timeout};

use super::*;
use crate::node::StepEnd;
use crate::node::supervisor::Running as _;
use crate::node::supervisor::tests::recorder::{hangs, until_there_are};
use crate::node::supervisor::tests::{Looker, end_of_the_supervisor};
use crate::node::tests::building::{Building, Log, ON, Running, SECOND, fan, left, until};
use crate::node::tests::releasing::request;

mod lost_workers;
mod orders;

const API: Part = Part::Api;
const FAN: Simulated = Simulated::SupplyFanCommand;
const AGAIN: &str = "the API takes connections again";

impl ApiService {
    /// One more handle of the API that runs. A task of a test that holds it is a request that hangs on a thread of its own:
    /// neither the end of that API nor an abort reaches it.
    pub fn another_handle(&self) -> Commands {
        self.commands.for_part(self.fence.pass()).unwrap()
    }

    /// The next end of an API counts as one of its socket.
    fn socket_fails(&self) {
        self.port.has_failed.store(true, Ordering::Release);
    }
}

/// A node whose parts only the test looks at.
struct Site {
    log: Log,
    building: Building,
    running: Running,
    looker: Looker,
}

impl Site {
    async fn new() -> Self {
        Self::of(Building::new().await).await
    }

    async fn of(building: Building) -> Self {
        let log = Log::new();
        let mut running = building.start("first").await;
        let parts = &mut running.node.parts;
        // The clock of the node goes on much faster than its threads.
        parts.supervisor.judge_only(&[]);
        end_of_the_supervisor(parts).await;
        let looker = parts.supervisor.looker();
        Self {
            log,
            building,
            running,
            looker,
        }
    }

    fn now(&self) -> MonotonicTime {
        self.building.clock.clock().now().monotonic()
    }

    /// A look, so much after the one before. Gives what the API does then.
    fn look_after(&self, time: Duration) -> ChildState {
        self.looker.look_here(time, &self.building.clock);
        self.looker.service(API).0
    }

    async fn until(&self, state: ChildState) {
        until("the API comes to this", || {
            self.look_after(Duration::ZERO) == state
        })
        .await;
    }

    /// The API panics, and no look has found that yet.
    async fn dies(&self) {
        let panics = self.looker.put_in(API, Fault::Panic);
        until("it is gone", || self.looker.has_ended(API)).await;
        assert!(panics.is_taken());
    }

    /// The same, and a look finds it.
    async fn fails(&self) {
        self.dies().await;
        assert_eq!(self.look_after(Duration::ZERO), ChildState::BackingOff);
    }

    /// The API ends because the socket failed, and the next one is there.
    async fn socket_fails(&self) {
        self.looker.api(ApiService::socket_fails);
        self.fails().await;
        self.comes_back().await;
    }

    /// The next one is there, and somebody has asked it something. Gives how long the wait before its start was.
    async fn comes_back(&self) -> Duration {
        let since = self.now();
        while self.look_after(Duration::ZERO) == ChildState::BackingOff {
            sleep(SECOND / 10).await;
        }
        let waited = self.now().checked_duration_since(since).unwrap();
        self.until(ChildState::Running).await;
        assert!(self.answers().await);
        waited
    }

    async fn answers(&self) -> bool {
        let path = format!("/api/v0/points/{}", fan());
        let answer = timeout(5 * SECOND, self.running.api.get(&path)).await;
        answer.is_ok_and(|(status, _)| status == 200)
    }

    /// The API hangs until what this gives is dropped, or until it is aborted twelve seconds after a look has given it up.
    async fn hangs(&self) -> Injected {
        let hangs = self.looker.put_in(API, Fault::Stall);
        until("it hangs", || hangs.is_taken()).await;
        self.looker
            .change(API, |spec| spec.stall_limit = 30 * SECOND);
        let given_up = (0..=31).any(|_| self.look_after(SECOND) == ChildState::BackingOff);
        assert!(given_up, "nobody sees that it hangs");
        self.looker
            .change(API, |spec| spec.stall_limit = Duration::MAX);
        hangs
    }

    /// The next start begins, and the disk holds it up.
    async fn is_held_up(&self) {
        self.look_after(SECOND);
        until("it is at the store", || self.looker.is_at_the_store(API)).await;
        // It has a step or two to go there.
        thread::sleep(SECOND / 10);
    }

    /// The lines on the APIs after the first one: whether the port was bound for each.
    fn bound_anew(&self) -> Vec<bool> {
        let address = self.running.api.0;
        let lines = self.log.with(AGAIN).into_iter();
        let start = format!("INFO {AGAIN} address={address} bound_anew=");
        lines
            .map(|line| line.strip_prefix(&start).unwrap().parse().unwrap())
            .collect()
    }

    /// Stops the node, whose parts all end as they were asked to and leave no claim.
    async fn stops(self) -> Building {
        let stopped = self.running.node.stop().await;
        assert!(stopped.is_in_order(), "{:?}", stopped.steps);
        assert!(stopped.steps.contains(&(API, StepEnd::InOrder)));
        assert_eq!(left(&stopped), []);
        assert_eq!(self.building.slot(FAN).await, None);
        assert!(!self.running.api.is_open().await);
        self.building
    }
}

/// Whether the command path refused the write because the API that asked for it is over.
fn is_over(answer: &Answer) -> bool {
    matches!(&answer.outcome, Outcome::Refused(why) if why.rule == Refusal::PartEnded)
}

/// Holds the fan by claims of fifteen seconds, and renews them every five. The node does that itself, because no API is there
/// for a part of the time. The clock can be faster than the answer of the device, and the next try is a second later then.
async fn hold_the_fan(site: &Site) {
    for number in 0.. {
        let request = WriteRequest {
            end: AskedEnd::After(15 * SECOND),
            ..request(&format!("fan-{number}"), fan(), Value::Boolean(true))
        };
        let authority = site.running.node.parts.authority.as_ref().unwrap();
        let answer = authority.commands.write(request).await;
        let is_applied = answer.outcome == Outcome::Applied;
        for _ in 0..if is_applied { 5 } else { 1 } {
            assert_eq!(site.building.slot(FAN).await, Some(ON));
            sleep(SECOND).await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_api_that_fails_ten_times_in_ten_minutes_is_back_within_a_minute_each_time_while_a_claim_is_renewed()
 {
    let site = Site::new().await;
    let began = site.now();
    let fails = async {
        for seconds in [1, 2, 4, 8, 16, 32, 60, 60, 60, 60] {
            site.fails().await;
            let waited = site.comes_back().await;
            let wait = seconds * SECOND;
            assert!(wait <= waited && waited < wait + SECOND, "{waited:?}");
        }
    };
    select! {
        biased;
        () = hold_the_fan(&site) => {}
        () = fails => {}
    }
    let took = site.now().checked_duration_since(began).unwrap();
    assert!(took < 600 * SECOND, "{took:?}");
    let line = "ERROR a part fails more often than a service may, and is started again all the same part=API \
                restarts=3 window_s=600";
    assert_eq!(site.log.with("more often"), [line]);
    assert_eq!(site.bound_anew(), [false; 10]);
    assert_eq!(site.log.with("the API listens").len(), 1);
    site.stops().await;
}

/// A stream that was open ends, so that its client asks again.
#[tokio::test(start_paused = true)]
async fn who_connects_while_no_api_runs_is_answered_by_the_next_one_and_no_other_program_gets_the_port()
 {
    let site = Site::new().await;
    let api = site.running.api;
    let mut stream = TcpStream::connect(api.0).await.unwrap();
    let follow = format!("GET /api/v0/stream HTTP/1.1\r\nHost: {}\r\n\r\n", api.0);
    stream.write_all(follow.as_bytes()).await.unwrap();
    let mut said = [0; 12];
    stream.read_exact(&mut said).await.unwrap();
    assert_eq!(&said, b"HTTP/1.1 200");

    site.fails().await;
    let ends = timeout(SECOND, stream.read_to_end(&mut Vec::new())).await;
    assert!(ends.is_ok());
    let path = format!("/api/v0/points/{}", fan());
    let asked = tokio::spawn(async move { api.get(&path).await });
    sleep(SECOND / 2).await;
    assert!(!asked.is_finished());
    let taken = net::TcpListener::bind(api.0).unwrap_err();
    assert_eq!(taken.kind(), ErrorKind::AddrInUse);
    site.comes_back().await;
    assert_eq!(asked.await.unwrap().0, 200);
    site.stops().await;
}

/// The file leaves the port to the operating system, so a new one would be another. The API that was given up has a handle
/// for as long as it hangs, and the port is not free before that.
#[tokio::test(start_paused = true)]
async fn a_socket_that_failed_is_bound_anew_on_its_address_when_no_api_that_was_given_up_has_it() {
    let site = Site::new().await;
    let hangs = site.hangs().await;
    site.comes_back().await;
    // Nobody could bind it here, whoever closes the handles that he has.
    let taken = net::TcpListener::bind(site.running.api.0).unwrap_err();
    assert_eq!(taken.kind(), ErrorKind::AddrInUse);
    site.socket_fails().await;
    assert_eq!(site.bound_anew(), [false, false]);
    drop(hangs);
    until("it has ended", || {
        site.look_after(Duration::ZERO);
        site.looker.is_rid_of_all(API)
    })
    .await;
    // The one that has the failed socket ends for another reason. The next one has a new socket, and the one after that
    // has the same.
    for _ in 0..2 {
        site.fails().await;
        site.comes_back().await;
    }
    assert_eq!(site.bound_anew(), [false, false, true, false]);
    site.stops().await;
}

/// Another program has the port as soon as the node has let go of it. The node tries again, and has it in the end.
#[tokio::test(start_paused = true)]
async fn a_port_that_somebody_else_took_is_bound_when_it_is_free_again() {
    let site = Site::new().await;
    site.looker.api(ApiService::socket_fails);
    site.fails().await;
    let address = site.running.api.0;
    // The next start closes it, and somebody is faster than its bind.
    let kept = site
        .looker
        .api(|api| api.port.socket.lock().unwrap().take());
    drop(kept);
    let other = net::TcpListener::bind(address).unwrap();
    until("the start fails", || {
        site.look_after(SECOND / 10);
        !site.log.with("a part was not started").is_empty()
    })
    .await;
    let why =
        "ERROR a part was not started part=API cause=\"the port of the API cannot be listened on: ";
    assert!(site.log.with("not started")[0].starts_with(why));
    drop(other);
    site.comes_back().await;
    assert_eq!(site.bound_anew(), [true]);
    site.stops().await;
}

/// Only Linux can take a socket out of its listening from outside. The API tries for half a minute, and then says why it ends.
#[cfg(target_os = "linux")]
#[tokio::test(start_paused = true)]
async fn an_api_whose_socket_fails_for_half_a_minute_ends_and_the_next_one_has_a_new_socket() {
    let site = Site::new().await;
    let socket = site.looker.api(|api| {
        let socket = api.port.socket.lock().unwrap();
        socket.as_ref().unwrap().try_clone().unwrap()
    });
    let socket = net::TcpStream::from(std::os::fd::OwnedFd::from(socket));
    socket.shutdown(net::Shutdown::Both).unwrap();
    drop(socket);
    until("it ends", || site.looker.has_ended(API)).await;
    let says = site.log.with("ERROR the API cannot go on");
    let words = "error=the listener of the API failed: ";
    assert!(says.len() == 1 && says[0].contains(words), "{says:?}");
    site.comes_back().await;
    assert_eq!(site.bound_anew(), [true]);
    site.stops().await;
}

#[tokio::test(start_paused = true)]
async fn an_api_cannot_start_while_the_file_of_the_store_is_gone_and_is_there_when_that_is_back() {
    let site = Site::new().await;
    site.building.take_store_away();
    site.fails().await;
    let failed = || site.log.with("ERROR a part was not started part=API").len();
    until("two starts have failed", || {
        site.look_after(SECOND / 10);
        failed() == 2
    })
    .await;
    assert!(!site.answers().await);
    site.building.bring_store_back();
    site.comes_back().await;
    site.stops().await;
}

/// The disk answers neither who reads nor who opens the store: the file is a pipe here, which nobody writes to. Each API
/// that serves could leave one more question there.
#[tokio::test(start_paused = true)]
async fn a_question_and_the_next_start_wait_for_a_disk_that_hangs_and_an_hour_adds_no_other_one() {
    let site = Site::new().await;
    site.running.turn_on_the_fan().await;
    let store = site.running.node.parts.store.clone().unwrap();
    let (disk, questions) = hangs(&store, At::TheReading);
    let api = site.running.api;
    // Nobody made this claim, so only the store can tell.
    let claim = ClaimId::mint(UNIX_EPOCH, [9; 10]).unwrap();
    let ask = move || {
        tokio::spawn(async move {
            let question = format!("GET /api/v0/claims/{claim} HTTP/1.1");
            api.ask(&question, "").await
        })
    };
    // A paused clock stands still for as long as such a thread runs.
    resume();
    let asked = ask();
    until_there_are(&questions, 1).await;
    site.building.take_store_away();
    let pipe = site.building.store();
    let made = Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    site.fails().await;
    assert!(asked.await.unwrap().is_err());
    site.is_held_up().await;
    let limit = |limit| site.looker.change(API, |spec| spec.stall_limit = limit);
    limit(30 * SECOND);
    let mut later = Vec::new();
    for _ in 0..60 {
        later.push(ask());
        for _ in 0..60 {
            assert_eq!(site.look_after(SECOND), ChildState::Starting);
        }
        sleep(SECOND / 100).await;
    }
    limit(Duration::MAX);
    let begun = "a part has changed part=API before=backing_off after=starting";
    assert_eq!(site.log.with(begun).len(), 1);
    assert_eq!(site.looker.service(API), (ChildState::Starting, 0));
    let held_up = "WARN the store holds up the start of a part, and no other start begins before it is free part=API";
    assert_eq!(site.log.with("holds up the start"), [held_up]);
    assert_eq!(questions.load(Ordering::Relaxed), 1);

    // The disk answers, and what it says to the start is of no use.
    store.put_in(At::TheReading, || ());
    drop(disk);
    pause();
    drop(fs::OpenOptions::new().write(true).open(&pipe).unwrap());
    site.until(ChildState::BackingOff).await;
    fs::remove_file(&pipe).unwrap();
    site.building.bring_store_back();
    site.comes_back().await;
    for asked in later {
        assert_eq!(asked.await.unwrap().unwrap().0, 404);
    }
    site.stops().await;
}

/// Whoever starts the node waits for the line, and would ask for an API that never comes. The address of this one belongs to
/// the API that runs, and its own socket has failed.
#[tokio::test(start_paused = true)]
async fn no_line_says_that_the_api_listens_when_it_cannot_be_made() {
    let site = Site::new().await;
    let service = ApiService {
        port: Arc::new(Port {
            address: site.running.api.0,
            socket: Mutex::default(),
            has_failed: AtomicBool::new(true),
            handles: Arc::default(),
        }),
        ..site.looker.api(ApiService::clone)
    };
    let state = service.open().unwrap();
    let socket = bind(SocketAddr::from(([127, 0, 0, 1], 0))).unwrap();
    let made = service.first(socket, state, Heartbeat::default());
    assert_eq!(made.err().unwrap().kind(), ErrorKind::AddrInUse);
    // The one that runs has its own.
    assert_eq!(site.log.with("the API listens").len(), 1);
    drop(service);
    site.stops().await;
}

/// The supervisor and the stop look at a task that has ended, and neither may be harmed by what is left of its panic.
#[tokio::test(start_paused = true)]
async fn what_a_panic_of_an_api_carried_is_gone_with_it_also_when_that_panics_again() {
    struct Carried;
    impl Drop for Carried {
        fn drop(&mut self) {
            panic!("again");
        }
    }

    let site = Site::new().await;
    let service = site.looker.api(ApiService::clone);
    let state = service.open().unwrap();
    let run = service.run(state, Heartbeat::default(), |_| panic_any(Carried));
    let run = Box::new(run.unwrap());
    run.begin();
    until("it has ended", || run.has_ended()).await;
    run.stop().await.unwrap_err();
    drop(service);
    site.stops().await;
}

/// It waits for its next start, or that one is at a disk that hangs, or it has ended and no look has found that.
#[tokio::test(start_paused = true)]
async fn a_node_stops_in_order_and_releases_its_claims_while_no_api_runs() {
    for at in 0..3 {
        let site = Site::new().await;
        site.running.turn_on_the_fan().await;
        let store = site.building.store();
        match at {
            0 => site.fails().await,
            1 => {
                site.fails().await;
                // The ledger has its files open, so only a start is held up. It finds the pipe and no store.
                let (aside, pipe) = (store.with_extension("aside"), &store);
                fs::rename(&store, &aside).unwrap();
                assert!(Command::new("mkfifo").arg(pipe).status().unwrap().success());
                site.is_held_up().await;
                fs::rename(&aside, &store).unwrap();
            }
            _ => site.dies().await,
        }
        let stopped = site.running.node.stop().await;
        assert!(stopped.is_in_order(), "{at}: {:?}", stopped.steps);
        assert_eq!(left(&stopped), []);
        assert_eq!(site.building.slot(FAN).await, None);
        // The helper that hangs has the socket still, and never answers anybody.
        assert_eq!(site.running.api.is_open().await, at == 1);
    }
}
