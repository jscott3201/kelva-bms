//! An API that never comes to an await again keeps a worker of the runtime. The next one runs beside it.
//!
//! The node has a runtime with several workers, and the test itself is in none.

use std::sync::mpsc::channel;

use serde_json::json;

use super::*;
use crate::node::supervisor::tests::blocked_workers::Site as Runtimes;
use crate::node::supervisor::tests::hanging::wait_until;

const LOST: &str =
    "ERROR a task that was given up does not end, and keeps a worker of the runtime part=API";
const FREE: &str =
    "INFO a task that was given up has ended, and its worker of the runtime is free again part=API";

struct Site {
    log: Log,
    runtimes: Runtimes,
    running: Running,
    looker: Looker,
}

impl Site {
    fn new(workers: usize) -> Self {
        let log = Log::new();
        let (runtimes, mut running) = Runtimes::new(workers);
        let parts = &mut running.node.parts;
        parts.supervisor.judge_only(&[]);
        runtimes.core.runtime.block_on(end_of_the_supervisor(parts));
        let looker = parts.supervisor.looker();
        Self {
            log,
            runtimes,
            running,
            looker,
        }
    }

    fn look_after(&self, time: Duration) -> ChildState {
        // The supervisor would wake its runtime like this.
        self.runtimes.services().runtime.spawn(async {});
        self.looker.look_here(time, &self.runtimes.building.clock);
        self.looker.service(API).0
    }

    /// The API blocks its worker until what this gives is dropped, and is given up for that. The next one runs.
    fn loses_a_worker(&self) -> Injected {
        let limit = |limit| self.looker.change(API, |spec| spec.stall_limit = limit);
        let blocks = self.looker.put_in(API, Fault::Block);
        // It marks when somebody connects, and would do so within a second else.
        let connects = self.running.api.is_open();
        assert!(self.runtimes.outside.block_on(connects));
        wait_until("it blocks its worker", || blocks.is_taken());
        limit(30 * SECOND);
        let given_up = (0..=31).any(|_| self.look_after(SECOND) == ChildState::BackingOff);
        assert!(given_up, "nobody sees that it hangs");
        limit(Duration::MAX);
        wait_until("the next one runs", || {
            self.look_after(SECOND / 10) == ChildState::Running
        });
        blocks
    }

    /// Somebody follows what changes, and has the begin of the answer.
    fn follows(&self) -> TcpStream {
        let api = self.running.api.0;
        let asks = async {
            let mut client = TcpStream::connect(api).await.unwrap();
            let request = format!("GET /api/v0/stream HTTP/1.1\r\nHost: {api}\r\n\r\n");
            client.write_all(request.as_bytes()).await.unwrap();
            let mut said = [0; 12];
            client.read_exact(&mut said).await.unwrap();
            assert_eq!(&said, b"HTTP/1.1 200");
            client
        };
        let asks = async { timeout(20 * SECOND, asks).await.unwrap() };
        self.runtimes.outside.block_on(asks)
    }

    /// Somebody turns the fan on through the API, for two minutes.
    fn renews(&self) {
        let is_on = json!({"kind": "boolean", "boolean": true});
        let ends = json!({"after_ms": 120_000});
        let answer = self.running.api.command_that_ends(fan(), is_on, ends);
        // A runtime whose timers stand still may never answer.
        let answer = async { timeout(20 * SECOND, answer).await.unwrap() };
        let (status, claim) = self.runtimes.outside.block_on(answer);
        assert_eq!(status, 200, "{claim}");
    }

    /// A request of an API that is over turns the fan off, when its thread comes free.
    fn is_refused(&self, late: &Commands) {
        let write = late.write(request("late", fan(), Value::Boolean(false)));
        let answer = self.runtimes.outside.block_on(write);
        assert!(is_over(&answer), "{answer:?}");
    }

    fn fan_is_on(&self) -> bool {
        let slot = self.runtimes.building.slot(FAN);
        self.runtimes.outside.block_on(slot) == Some(ON)
    }

    fn stops(self) {
        let stopped = self
            .runtimes
            .core
            .runtime
            .block_on(self.running.node.stop());
        assert!(stopped.is_in_order(), "{:?}", stopped.steps);
        assert_eq!(left(&stopped), []);
    }
}

/// One worker of four is left, and the claim would have run out without the APIs that came after.
#[test]
fn three_apis_that_keep_a_worker_each_are_replaced_while_a_claim_is_renewed_and_none_of_them_orders_anything()
 {
    let site = Site::new(4);
    site.renews();
    let mut lost = Vec::new();
    for count in 1..=3 {
        let late = site.running.handle_of_the_api();
        lost.push((site.loses_a_worker(), late));
        assert!(site.fan_is_on());
        site.renews();
        for _ in 0..20 {
            site.look_after(SECOND);
        }
        assert_eq!(site.log.with("a worker of the runtime"), vec![LOST; count]);
        assert_eq!(site.looker.service(API), (ChildState::Running, 0));
    }
    for (count, (blocks, late)) in (1..).zip(lost) {
        drop(blocks);
        wait_until("its worker is free", || {
            site.look_after(Duration::ZERO);
            site.log.with(FREE).len() == count
        });
        site.is_refused(&late);
    }
    assert!(site.looker.is_rid_of_all(API));
    assert!(site.fan_is_on());
    site.stops();
}

/// The loop that began them hangs, so it can end none of them. A stream would go on for good.
#[test]
fn a_stream_and_an_idle_connection_of_an_api_that_blocks_its_worker_end_and_the_next_one_answers_their_clients()
 {
    let site = Site::new(2);
    let connects = TcpStream::connect(site.running.api.0);
    let idle = site.runtimes.outside.block_on(connects).unwrap();
    // The API takes them in their order, so it has the idle one when it answers this one.
    let follower = site.follows();
    let blocks = site.loses_a_worker();
    for (mut client, has_heard) in [(idle, false), (follower, true)] {
        let mut said = String::new();
        // One that asks nothing would end by itself ten seconds after its begin.
        let ends = async { timeout(5 * SECOND, client.read_to_string(&mut said)).await };
        assert!(site.runtimes.outside.block_on(ends).is_ok());
        assert_eq!(!said.is_empty(), has_heard);
        // This node does not stop.
        assert!(!said.contains("closing"), "{said}");
    }
    drop(site.follows());
    site.renews();
    assert!(!site.looker.is_rid_of_all(API));
    drop(blocks);
    wait_until("it has ended", || {
        site.look_after(Duration::ZERO);
        site.looker.is_rid_of_all(API)
    });
    site.stops();
}

/// It is given up after thirty seconds, and comes back ten later.
#[test]
fn an_api_that_blocks_its_worker_for_forty_seconds_leaves_nothing_behind() {
    let site = Site::new(2);
    let blocks = site.loses_a_worker();
    site.look_after(9 * SECOND);
    assert!(!site.looker.is_rid_of_all(API));
    drop(blocks);
    wait_until("it has ended", || {
        site.look_after(Duration::ZERO);
        site.looker.is_rid_of_all(API)
    });
    assert_eq!(site.log.with("worker"), [""; 0]);
    assert_eq!(site.looker.service(API), (ChildState::Running, 0));
    site.renews();
    site.stops();
}

/// The stop of the node waits twelve seconds for its end, and drops that then. An abort does not reach the task, which would
/// close the fence itself otherwise.
#[test]
fn an_api_that_blocks_its_worker_when_the_stop_gives_it_up_orders_nothing_from_then_on() {
    let site = Site::new(2);
    let mut service = site.looker.api(ApiService::clone);
    service.fence = Arc::default();
    let state = service.open().unwrap();
    let (is_there, begins) = channel();
    let (goes_on, blocks) = channel::<()>();
    let run = service.run(state, Heartbeat::default(), move |_| {
        is_there.send(()).unwrap();
        blocks.recv().unwrap_err();
    });
    let run = Box::new(run.unwrap());
    let late = service.another_handle();
    run.begin();
    begins.recv_timeout(20 * SECOND).unwrap();
    let is_free = Arc::downgrade(&service.port.handles);
    let others = is_free.strong_count() - 1;
    drop(run.stop());
    site.is_refused(&late);
    drop(goes_on);
    wait_until("its worker is free", || is_free.strong_count() == others);
    site.is_refused(&late);
    drop(service);
    site.stops();
}
