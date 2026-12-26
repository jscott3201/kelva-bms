//! The core of the real process goes on whatever its services do: every worker of their runtime is blocked for good, or the
//! API is flooded.

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::Signal;
use tokio::time::sleep;

use crate::core_fault::{a_site_that, now};
use crate::recording::ask;
use crate::site::{LONG, Node, PAUSE, Site};

/// The heartbeat of their runtime, by the order in which the node makes them.
const SERVICES: u8 = 2;

const SECOND: Duration = Duration::from_secs(1);

/// Freezes the services, and sees that nobody serves the API. By then no worker of their runtime is left to answer.
fn freeze_the_services(site: &Site, node: &Node) {
    now(site);
    let api = node.api();
    let mut client = TcpStream::connect(api).unwrap();
    client.set_read_timeout(Some(2 * SECOND)).unwrap();
    let request = format!("GET /api/v0/points HTTP/1.1\r\nHost: {api}\r\n\r\n");
    client.write_all(request.as_bytes()).unwrap();
    let error = client.read(&mut [0]).unwrap_err();
    assert!(
        matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut),
        "{error}"
    );
}

/// How long after `began` the node lets go of the fan.
async fn until_the_fan_is_let_go(site: &Site, began: Instant) -> Duration {
    while site.fan_is_held().await {
        assert!(began.elapsed() < LONG, "the claim does not end");
        sleep(PAUSE).await;
    }
    began.elapsed()
}

/// The API is given up, and that is the only thing that is not in order.
fn it_stops_and_leaves_nothing(node: &mut Node) {
    node.signal(Signal::TERM);
    let asked = Instant::now();
    node.until_line("part=API before=running after=stopping");
    let heard = asked.elapsed();
    assert!(heard < 2 * SECOND, "{heard:?}");
    assert_eq!(node.end_within(LONG), Some(1), "{:#?}", node.log);
    let took = asked.elapsed();
    assert!(took < 20 * SECOND, "{took:?}");
    let given_up = node.lines_with("it did not stop in time, and is given up");
    assert!(
        given_up.len() == 1 && given_up[0].contains("part=API"),
        "{given_up:?}"
    );
    let last = node.log.last().unwrap();
    assert!(
        last.contains("was_asked=true parts_in_order=false claims_left=0"),
        "{last}"
    );
}

/// Nobody can ask for anything while that lasts. A person who looks at the log learns what to do.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_whose_services_are_frozen_ends_its_claim_on_time_and_says_once_that_a_restart_helps()
 {
    const LEASE: Duration = Duration::from_secs(20);
    let site = a_site_that(SERVICES, "freeze").await;
    let mut node = site.start();
    node.turn_on_the_fan_for(LEASE);
    let began = Instant::now();
    freeze_the_services(&site, &node);
    let frozen = Instant::now();
    let took = until_the_fan_is_let_go(&site, began).await;
    assert!(
        LEASE <= took + SECOND && took < LEASE + 5 * SECOND,
        "{took:?}"
    );

    let words = "the runtime of the services does nothing any more";
    let line = node.until_line(words);
    assert!(
        line.contains("ERROR") && line.contains("silent_s=30"),
        "{line}"
    );
    let took = frozen.elapsed();
    assert!((25 * SECOND..40 * SECOND).contains(&took), "{took:?}");
    // For three more looks.
    thread::sleep(3 * SECOND);
    assert!(!node.has_ended(), "{:#?}", node.log);
    it_stops_and_leaves_nothing(&mut node);
    assert_eq!(node.lines_with(words).len(), 1);
    // The rule has a frame every ten seconds at least, and two of them were before.
    let frames = ask(&site, "SELECT frame_number || '' FROM runtime_snapshot");
    let frames: Vec<u32> = frames.iter().map(|it| it.parse().unwrap()).collect();
    assert!(frames.len() == 1 && frames[0] >= 4, "{frames:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_signal_stops_a_node_whose_services_are_frozen_and_its_claim_is_released() {
    let site = a_site_that(SERVICES, "freeze").await;
    let mut node = site.start();
    node.turn_on_the_fan();
    freeze_the_services(&site, &node);
    assert!(site.fan_is_held().await);
    it_stops_and_leaves_nothing(&mut node);
    assert!(site.fans_slot_is_empty().await);
}

/// The flood lasts for longer than the core may be silent. It asks for a claim that is over too, which the API has to look
/// up in the store.
#[tokio::test(flavor = "multi_thread")]
async fn a_flood_of_reads_holds_up_neither_the_end_of_a_claim_nor_the_stop() {
    const LEASE: Duration = Duration::from_secs(12);
    let site = Site::new().await;
    let mut node = site.start();
    let over = node.turn_on_the_fan();
    assert_eq!(node.release(&over).0, 200);
    node.turn_on_the_fan_for(LEASE);
    let began = Instant::now();
    let (api, is_over) = (node.api(), Arc::new(AtomicBool::new(false)));
    let paths = [
        "points".to_owned(),
        "events".to_owned(),
        format!("claims/{over}"),
    ];
    let client = |number: usize| {
        let (path, is_over) = (&paths[number % paths.len()], Arc::clone(&is_over));
        let request =
            |headers| format!("GET /api/v0/{path} HTTP/1.1\r\nHost: {api}\r\n{headers}\r\n");
        // So many at once, and a connection for all of them.
        let requests = request("").repeat(49) + &request("Connection: close\r\n");
        thread::spawn(move || {
            let mut count = 0;
            while !is_over.load(Ordering::Relaxed) {
                let mut answers = Vec::new();
                // The node stops in the middle of it.
                let _ = TcpStream::connect(api).and_then(|mut client| {
                    client.set_read_timeout(Some(LONG))?;
                    client.write_all(requests.as_bytes())?;
                    client.read_to_end(&mut answers)
                });
                count += String::from_utf8_lossy(&answers)
                    .matches("HTTP/1.1 200")
                    .count();
            }
            count
        })
    };
    let clients: Vec<_> = (0..8).map(client).collect();
    let took = until_the_fan_is_let_go(&site, began).await;
    node.signal(Signal::TERM);
    let status = node.end_within(LONG);
    is_over.store(true, Ordering::Relaxed);
    let read: usize = clients.into_iter().map(|it| it.join().unwrap()).sum();
    assert!(took < LEASE + 5 * SECOND, "{took:?}");
    assert_eq!(status, Some(0), "{:#?}", node.log);
    assert!(read > 1000, "{read}");
}
