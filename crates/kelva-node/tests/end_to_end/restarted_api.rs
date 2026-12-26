//! The API of the real process panics, and another one takes its place on the same port.

use rustix::process::Signal;

use crate::core_fault::now;
use crate::recording::journal;
use crate::site::{LONG, Site};

/// The heartbeats of the API: the last one of those of the two runtimes and the eight parts, and that of its next start.
const APIS: &str = "10,11";

#[tokio::test(flavor = "multi_thread")]
async fn an_api_that_dies_is_back_on_its_port_and_the_node_holds_its_claim_and_stops_with_0() {
    let mut site = Site::new().await;
    let file = site.folder.join("fail");
    site.fault = Some(format!("{APIS} panic {}", file.display()));
    let mut node = site.start();
    let claim = node.turn_on_the_fan();
    let address = node.api();
    for _ in 0..2 {
        now(&site);
        let line = node.until_line("the API takes connections again");
        let is_kept = format!("address={address} bound_anew=false");
        assert!(line.contains("INFO") && line.ends_with(&is_kept), "{line}");
        let (status, held) = node.get(&format!("/api/v0/claims/{claim}"));
        assert_eq!((status, &held["state"]["is"]), (200, &"applied".into()));
        assert!(site.fan_is_held().await);
    }
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    assert!(site.fans_slot_is_empty().await);
    let entries = journal(&site);
    let of_the_api = entries.iter().filter(|it| it.contains("node.part.changed"));
    assert!(
        of_the_api.eq(["1 node.part.changed ended_unasked"; 2]),
        "{entries:?}"
    );
}
