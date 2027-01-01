//! What a kill of the test's own node waits for, and when it fails the test.

use std::sync::Mutex;
use std::sync::mpsc::channel;

use kelva_base::supervision::{Fence, Heartbeat};
use kelva_drivers::bacnet::start_on;

use super::*;

/// A test that went on would have the killed node beside the next one.
#[tokio::test(start_paused = true)]
#[should_panic(expected = "the store is still open after 10s. Handles and writers that have it: ")]
async fn a_kill_fails_the_test_when_something_keeps_the_store_of_the_node_open() {
    let (_building, node) = Building::with_node().await;
    let _keeps_it_open = node.commands.clone();
    node.crash().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[should_panic(expected = "the driver still runs after 10s")]
async fn a_kill_fails_the_test_when_the_driver_of_the_node_does_not_end() {
    let (building, mut node) = Building::with_node().await;
    // The thread is let go when this test is over, however it ends.
    let (_lets_go, held) = channel::<()>();
    let (begins, has_begun) = channel();
    let (held, link) = (Mutex::new(held), building.link.clone());
    let never_opens = move || {
        begins.send(()).unwrap();
        let _ = held.lock().unwrap().recv();
        Ok(link.node_port())
    };
    let (clock, heartbeat) = (building.clock.clock(), Heartbeat::default());
    let stuck = start_on(building.network(), clock, heartbeat, never_opens).unwrap();
    node.driver = Some(stuck.task);
    has_begun.recv().unwrap();
    node.crash().await;
}

/// Each start of the API has a task for the news of its streams, which asks the store.
#[tokio::test(start_paused = true)]
async fn a_node_whose_api_was_served_anew_lets_go_of_its_store_at_a_kill() {
    let (building, mut node) = Building::with_node().await;
    node.serve_with(Limits::default(), 30);
    let fence = Fence::default();
    node.serve_for(&fence);
    let claim = node.set("a", 21.0).await;
    node.crash().await;
    let mut node = building.start(settings()).await;
    assert_eq!(node.look_up(&claim).await["id"], claim["id"]);
}
