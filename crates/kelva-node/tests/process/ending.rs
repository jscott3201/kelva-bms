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
