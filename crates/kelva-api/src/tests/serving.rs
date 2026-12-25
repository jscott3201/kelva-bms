//! The API on a real port, from its start to its end.

use std::net::SocketAddr;
use std::time::Duration;

use kelva_base::supervision::{Heartbeat, Pulse};
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
use serde_json::json;
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::support::*;
use crate::limits::Limits;
use crate::serve;
use crate::serve::{ServeError, Server};

/// The API on a port of its own.
pub struct Node {
    pub address: SocketAddr,
    /// What a supervisor sees of it.
    pub pulse: Pulse,
    stop: oneshot::Sender<()>,
    served: JoinHandle<Result<(), ServeError>>,
}

impl Node {
    async fn start(site: &Site) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, stopped) = oneshot::channel();
        let heartbeat = Heartbeat::default();
        let pulse = heartbeat.pulse();
        let serving = serve(listener, site.state(), heartbeat, async {
            let _ = stopped.await;
        });
        Self {
            address,
            pulse,
            stop,
            served: tokio::spawn(serving),
        }
    }

    pub async fn start_with(site: &Site, limits: Limits) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, stopped) = oneshot::channel();
        let server = Server::new(listener, site.state(), limits, &operations()).unwrap();
        let heartbeat = Heartbeat::default();
        let pulse = heartbeat.pulse();
        let serving = server.run(heartbeat, async {
            let _ = stopped.await;
        });
        Self {
            address,
            pulse,
            stop,
            served: tokio::spawn(serving),
        }
    }

    pub async fn get(&self, path: &str) -> Answer {
        let connection = TcpStream::connect(self.address).await.unwrap();
        let host = self.address;
        let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n");
        exchange(connection, request.as_bytes()).await
    }

    pub async fn follow(&self) -> Follower<TcpStream> {
        let connection = TcpStream::connect(self.address).await.unwrap();
        Follower::new(connection, &self.address.to_string(), None).await
    }

    /// Stops it and waits for the end.
    pub async fn stop(self) {
        self.stop.send(()).unwrap();
        self.served.await.unwrap().unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn it_answers_until_it_is_told_to_stop_and_then_the_port_is_free() {
    let site = Site::new();
    let node = Node::start(&site).await;
    let address = node.address;
    assert_eq!(node.get("/api/v0/points").await.status, 200);
    let mut follower = node.follow().await;
    follower.expect("snapshot").await;
    // This one never says a word.
    let mut silent = TcpStream::connect(address).await.unwrap();

    node.stop().await;
    assert_eq!(
        follower.expect("closing").await,
        json!({"code": "stopping"})
    );
    assert_eq!(follower.next().await, None);
    let mut rest = Vec::new();
    let _ = silent.read_to_end(&mut rest).await;
    assert!(rest.is_empty());
    assert!(TcpStream::connect(address).await.is_err());
    // Nothing of it holds on to the parts of the node.
    let again = TcpListener::bind(address).await.unwrap();
    drop(again);
}

#[tokio::test]
async fn it_answers_on_the_loopback_address_of_ipv6_too() {
    let Ok(listener) = TcpListener::bind("[::1]:0").await else {
        // This machine has no IPv6.
        return;
    };
    let site = Site::new();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel::<()>();
    let serving = serve(listener, site.state(), Heartbeat::default(), async {
        let _ = stopped.await;
    });
    let served = tokio::spawn(serving);
    let connection = TcpStream::connect(address).await.unwrap();
    let request = format!("GET /api/v0/points HTTP/1.1\r\nHost: {address}\r\n\r\n");
    assert_eq!(exchange(connection, request.as_bytes()).await.status, 200);
    stop.send(()).unwrap();
    served.await.unwrap().unwrap();
}

#[tokio::test]
async fn one_that_is_stopped_before_it_begins_ends_at_once() {
    let site = Site::new();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let served = serve(
        listener,
        site.state(),
        Heartbeat::default(),
        std::future::ready(()),
    )
    .await;
    assert!(served.is_ok());
}

#[tokio::test]
async fn one_that_is_dropped_leaves_nothing_behind() {
    let site = Site::new();
    let node = Node::start(&site).await;
    let mut follower = node.follow().await;
    follower.expect("snapshot").await;
    node.served.abort();
    let _ = node.served.await;
    while follower.next().await.is_some() {}
    assert!(TcpStream::connect(node.address).await.is_err());
}

#[tokio::test]
async fn a_thousand_connections_that_say_nothing_keep_nobody_out() {
    const SILENT: u64 = 1000;
    // The ends of both sides are in this process.
    let before = getrlimit(Resource::Nofile);
    let wanted = SILENT + 500;
    if before.current.is_some_and(|current| current < wanted) {
        let raised = Rlimit {
            current: Some(wanted),
            maximum: before.maximum,
        };
        setrlimit(Resource::Nofile, raised).unwrap();
    }
    let site = Site::new();
    let node = Node::start(&site).await;
    let mut follower = node.follow().await;
    follower.expect("snapshot").await;

    let mut silent = Vec::new();
    for number in 1..=SILENT {
        silent.push(TcpStream::connect(node.address).await.unwrap());
        if number % 100 == 0 {
            assert_eq!(node.get("/api/v0/points").await.status, 200, "{number}");
        }
    }
    // Each one that was too many was closed, the oldest first, and none of those that asked for something.
    let mut closed = 0;
    for connection in &mut silent {
        let mut byte = [0];
        let read = tokio::time::timeout(Duration::from_millis(20), connection.read(&mut byte));
        if read.await.is_err() {
            break;
        }
        closed += 1;
    }
    let most = Limits::default().connections;
    assert!(closed >= silent.len() - most, "{closed}");
    site.take(STATUS, kelva_points::sample::Value::Boolean(true));
    follower.expect("changes").await;
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn when_every_connection_is_in_use_the_next_one_is_told() {
    let site = Site::new();
    let limits = Limits {
        connections: 2,
        ..Limits::default()
    };
    let node = Node::start_with(&site, limits).await;
    let mut open = Vec::new();
    for _ in 0..2 {
        let mut follower = node.follow().await;
        follower.expect("snapshot").await;
        open.push(follower);
    }
    // It reads the reason without asking anything: a request that nobody reads could cut the answer off.
    let mut connection = TcpStream::connect(node.address).await.unwrap();
    let mut bytes = Vec::new();
    connection.read_to_end(&mut bytes).await.unwrap();
    let answer = Answer::parse(&bytes);
    assert_eq!(
        (answer.status, &*answer.code()),
        (503, "too_many_connections")
    );
    assert_eq!(answer.header("retry-after"), Some("1"));
    super::document::check("get", "/api/v0/points", &answer);
    drop(open);
    node.stop().await;
}

#[tokio::test]
async fn when_nobody_reads_the_points_any_more_serving_ends_with_an_error() {
    let site = Site::new();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    // No clock ticks every 0 seconds, so what reads the points panics at its start.
    let limits = Limits {
        tick: Duration::ZERO,
        ..Limits::default()
    };
    let server = Server::new(listener, site.state(), limits, &operations()).unwrap();
    let served = server
        .run(Heartbeat::default(), std::future::pending())
        .await;
    assert!(matches!(served, Err(ServeError::ReaderDied)), "{served:?}");
}

#[tokio::test]
async fn a_disk_that_hangs_holds_the_stop_up_for_a_while_and_not_for_good() {
    let site = Site::new();
    let stop_time = Duration::from_millis(50);
    let limits = Limits {
        stop_time,
        ..Limits::default()
    };
    for is_ledger in [false, true] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = Server::new(listener, site.state(), limits, &operations()).unwrap();
        let app = &server.parts.app;
        let (_events, _claims) = if is_ledger {
            (None, Some(app.changes.hang().await))
        } else {
            (Some(app.events.hang().await), None)
        };
        let began = std::time::Instant::now();
        server
            .run(Heartbeat::default(), std::future::ready(()))
            .await
            .unwrap();
        // A question to a store may still hold its file, so the node waits for it before it goes on to close.
        assert!(began.elapsed() >= stop_time, "{is_ledger}");
    }
}
