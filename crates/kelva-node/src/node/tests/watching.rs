//! When a node that runs is to stop.

use tokio::time::timeout;

use super::building::{Building, SECOND};

#[tokio::test(start_paused = true)]
async fn a_node_runs_until_somebody_asks_it_to_stop() {
    let (_building, mut node) = Building::with_node().await;
    let running = timeout(600 * SECOND, node.node.until_it_is_to_stop()).await;
    assert!(running.is_err(), "it is to stop, and nobody asked");
    node.ask.send_replace(true);
    let asked = timeout(SECOND, node.node.until_it_is_to_stop()).await;
    assert!(asked.is_ok());
    let _ = node.node.stop().await;
}

/// Nobody could stop it any more, and a node that cannot be stopped would keep its claims.
#[tokio::test(start_paused = true)]
async fn a_node_is_to_stop_when_whoever_could_ask_for_it_is_gone() {
    let (_building, mut node) = Building::with_node().await;
    drop(node.ask);
    let asked = timeout(SECOND, node.node.until_it_is_to_stop()).await;
    assert!(asked.is_ok());
    let _ = node.node.stop().await;
}
