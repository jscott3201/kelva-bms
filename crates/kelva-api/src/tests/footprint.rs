//! What the API says of the memory that it takes.

use std::future::pending;
use std::time::Duration;

use kelva_base::supervision::Heartbeat;
use kelva_points::table::Reading;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::net::TcpListener;
use tokio::time::{Instant, sleep};

use super::support::*;
use crate::serve;

/// What every open connection counts for, before it has sent anything.
const CONNECTION: u64 = 24 * 1024;

/// Waits until no task can go on, and gives what the API takes then. A task that waits for a thread of
/// `spawn_blocking`, as a stream does for the first reading of the event log, has had its answer by then: the
/// paused clock does not run on by itself while such a thread works, so the sleep cannot end before.
async fn bytes(site: &Site) -> u64 {
    sleep(Duration::from_millis(1)).await;
    site.footprint.bytes()
}

/// Sends a request on a connection whose buffer is shorter than any answer.
async fn ask(api: &mut Api, path: &str) -> DuplexStream {
    let mut connection = api.connect(64);
    let request = get(path);
    let mut left = request.as_bytes();
    while !left.is_empty() {
        let count = connection.write(left).await.unwrap();
        left = &left[count..];
    }
    connection
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_api_counts_its_points_and_rules_and_two_beside_each_other_have_one_count_until_they_are_gone()
 {
    let takes = |site: &Site| {
        let api = Api::new(site);
        let takes = site.footprint.bytes();
        api.kill_the_desk();
        takes
    };
    let mut points = records();
    let few = takes(&Site::of(points.clone()));
    points.pop();
    let fewer = takes(&Site::of(points));
    let reading = size_of::<Reading>() as u64;
    // With one rule.
    assert_eq!(
        [few, fewer],
        [7, 6].map(|points| (20 + 2) * 1024 + points * reading)
    );

    let site = Site::new();
    let mut serving = Vec::new();
    for count in 1..3 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let api = serve(listener, site.state(), Heartbeat::default(), pending());
        serving.push(tokio::spawn(api));
        let stream = tokio::net::TcpStream::connect(address).await.unwrap();
        let mut stream = Follower::new(stream, &address.to_string(), None).await;
        stream.expect("snapshot").await;
        drop(stream);
        // The connection ends a moment after its client.
        wait_until(|| site.footprint.bytes() == count * few);
    }
    // They are given up.
    serving.iter().for_each(|api| api.abort());
    wait_until(|| site.footprint.bytes() == 0);
}

#[tokio::test(start_paused = true)]
async fn a_connection_counts_while_it_is_open_and_no_longer_however_it_ends() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let idle = bytes(&site).await;
    for path in ["/api/v0/points", "/api/v0/stream", "/api/v0/tests/panic"] {
        let clients = [api.connect(64), ask(&mut api, path).await];
        assert!(bytes(&site).await > idle + 2 * CONNECTION, "{path}");
        drop(clients);
        api.until_all_connections_ended().await;
        assert_eq!(bytes(&site).await, idle, "{path}");
    }
    // One is aborted in the middle of its answer, and the other before its task has begun.
    let _asks = ask(&mut api, "/api/v0/points").await;
    let one = bytes(&site).await;
    assert!(one > idle + CONNECTION);
    let _silent = api.connect(64);
    assert_eq!(site.footprint.bytes(), one + CONNECTION);
    api.cut().await;
    assert_eq!(bytes(&site).await, idle);
    let _silent = api.connect(64);
    assert_eq!(bytes(&site).await, idle + CONNECTION);
    let closed = Instant::now();
    site.fence.close();
    api.until_all_connections_ended().await;
    // The paused clock runs on by itself to the limit for a silent connection, which would end it as well.
    let took = closed.elapsed();
    assert!(took < Duration::from_secs(1), "{took:?}");
    assert_eq!(bytes(&site).await, idle);
}

#[tokio::test(start_paused = true)]
async fn an_answer_counts_with_its_length_until_the_caller_has_all_of_it_and_is_the_same_as_ever() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let idle = bytes(&site).await;
    let mut client = ask(&mut api, "/api/v0/points").await;
    let waits = bytes(&site).await - idle - CONNECTION;
    let mut answer = Vec::new();
    client.read_to_end(&mut answer).await.unwrap();
    let answer = Answer::parse(&answer);
    assert_eq!(answer.body.len() as u64, waits);
    // It says how long it is, so it is not sent in chunks.
    let length = answer.header("content-length").unwrap();
    assert_eq!(length, waits.to_string());
    assert_eq!(answer.json()["points"].as_array().unwrap().len(), 7);
    assert_eq!(bytes(&site).await, idle);

    // The router puts the length into its answers. This one comes from before it.
    let refused = "GET /api/v0/points HTTP/1.1\r\nHost: elsewhere\r\n\r\n";
    let refused = api.send(refused).await;
    assert_eq!(refused.code(), "foreign_host");
    let length = refused.header("content-length").unwrap();
    assert_eq!(length, refused.body.len().to_string());
}

#[tokio::test(start_paused = true)]
async fn a_message_of_a_stream_counts_until_the_connection_has_taken_it() {
    let site = Site::new();
    let api = Api::new(&site);
    let idle = bytes(&site).await;
    let mut stream = Tap::open(&api, None).await;
    let waits = bytes(&site).await - idle;
    let snapshot = stream.words.recv().await.unwrap();
    assert_eq!(snapshot.len() as u64, waits);
    assert_eq!(bytes(&site).await, idle + waits);
    drop(snapshot);
    assert_eq!(bytes(&site).await, idle);
    // And when the stream ends before anybody has taken it.
    let stream = Tap::open(&api, None).await;
    assert_eq!(bytes(&site).await, idle + waits);
    drop(stream);
    assert_eq!(bytes(&site).await, idle);
}

/// The buffer of the connection has grown with the snapshot, and stays as it is.
#[tokio::test(start_paused = true)]
async fn a_stream_counts_with_its_longest_message_until_it_ends() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let idle = bytes(&site).await;
    let mut stream = Follower::open(&mut api, None).await;
    stream.expect("snapshot").await;
    let snapshot = stream.raw.len() as u64;
    for _ in 0..3 {
        assert_eq!(bytes(&site).await, idle + CONNECTION + snapshot);
        stream.expect("heartbeat").await;
    }
    drop(stream);
    api.until_all_connections_ended().await;
    assert_eq!(bytes(&site).await, idle);
}
