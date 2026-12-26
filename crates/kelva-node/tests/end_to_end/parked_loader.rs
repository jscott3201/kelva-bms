//! The loader of the real process panics until it is parked, and the node goes on without it.

use rustix::process::Signal;

use crate::core_fault::now;
use crate::recording::journal;
use crate::site::{LONG, Site};

/// The heartbeats of the loader: the first one after those of the two runtimes, and one for each
/// start after the eight of the parts.
const LOADERS: &str = "3,11,12,13";

/// The waits between its starts are the real ones, seven seconds in all.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_whose_loader_is_parked_answers_and_holds_its_claim_and_stops_with_0_and_releases_it()
 {
    let mut site = Site::new().await;
    let file = site.folder.join("fail");
    site.fault = Some(format!("{LOADERS} panic {}", file.display()));
    let mut node = site.start();
    node.turn_on_the_fan();
    for _ in 0..3 {
        now(&site);
        node.until_line("part=loader before=starting after=running");
    }
    now(&site);
    let parked = node.until_line("a part is parked and stays down");
    assert!(parked.contains("ERROR"), "{parked}");
    assert!(parked.contains("part=loader before=running after=parked cause=\"too_many_failures\""));

    let (status, events) = node.get("/api/v0/events");
    assert_eq!(status, 200, "{events}");
    let now = events["rules"][0]["now"].to_string();
    assert!(!now.contains("loading") && !now.contains("parked"), "{now}");
    assert!(site.fan_is_held().await);
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    assert!(site.fans_slot_is_empty().await);
    let entries = journal(&site);
    let of_the_loader = entries.iter().filter(|it| it.contains("node.part.changed"));
    let ended = "1 node.part.changed ended_unasked";
    let expected = [ended, ended, ended, "1 node.part.changed too_many_failures"];
    assert!(of_the_loader.eq(expected), "{entries:?}");
}
