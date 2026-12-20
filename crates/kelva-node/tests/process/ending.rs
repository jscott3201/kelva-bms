//! An end that is not in order.

use std::time::Duration;

use rustix::process::Signal;

use crate::site::{LONG, Site};

/// The first signal waits for a device that does not answer. The second one does not, and the ledger has the claim.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_signal_ends_the_node_at_once() {
    let site = Site::new().await;
    let mut node = site.start();
    node.turn_on_the_fan();
    site.device.stop_answering();
    node.signal(Signal::TERM);
    node.until_line("stopped part=event recorder");
    node.signal(Signal::INT);
    // The release of the claim would go on for longer than this.
    let code = node.end_within(Duration::from_secs(2));
    assert_eq!(code, Some(1), "{:#?}", node.log);
    let told = node.lines_with("told to stop a second time");
    assert!(told.len() == 1 && told[0].contains("SIGINT"), "{told:?}");
    assert!(node.lines_with("the node has stopped").is_empty());

    site.device.resume_answering();
    assert!(site.fan_is_held().await);
    let mut node = site.start();
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    assert!(!site.fan_is_held().await);
}

/// Somebody killed the node before, and its value is on the fan. The store is busy while the next node starts, so the
/// signal comes before that one has read its ledger. It must not say that nothing is left.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_is_stopped_before_it_read_its_ledger_does_not_end_with_0() {
    let site = Site::after_a_kill().await;
    let other = rusqlite::Connection::open(site.store()).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let mut node = site.launch();
    node.until_line("the node starts");
    node.signal(Signal::TERM);
    node.until_line("told to stop");
    other.execute_batch("ROLLBACK").unwrap();
    assert_eq!(node.end_within(LONG), Some(1), "{:#?}", node.log);
    let last = node.log.last().unwrap();
    let words = "ERROR the node has stopped before it read its ledger was_asked=true parts_in_order=true \
                 claims_left=\"not known\"";
    assert!(last.ends_with(words), "{last}");
    assert!(site.fan_is_held().await);

    let mut node = site.start();
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    assert!(!site.fan_is_held().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_leaves_a_value_on_the_equipment_does_not_end_with_0() {
    let site = Site::after_a_kill().await;
    let store = rusqlite::Connection::open(site.store()).unwrap();
    let spoil = "PRAGMA ignore_check_constraints = ON; UPDATE points_claim SET value = 'nonsense'";
    store.execute_batch(spoil).unwrap();
    drop(store);
    let mut node = site.start();
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(1), "{:#?}", node.log);
    let last = node.log.last().unwrap();
    let words = "ERROR the node has stopped, and not as it should was_asked=true parts_in_order=true \
                 claims_left=1 unrecorded=0";
    assert!(last.ends_with(words), "{last}");
    assert!(site.fan_is_held().await);
}
