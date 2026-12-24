//! From a file to a running node, and to its end.

use kelva_base::id::PointId;
use rustix::process::Signal;

use crate::site::{LONG, Site, id};

/// The smoke test: what a person does first with a new node.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_reads_a_point_commands_it_and_lets_go_of_it_when_it_is_stopped() {
    let site = Site::new().await;
    let mut node = site.start();
    node.turn_on_the_fan();
    assert!(site.fan_is_held().await);

    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    assert!(!site.fan_is_held().await);

    let parts = |words: &str, end: &str| -> Vec<String> {
        let lines = node.lines_with(words).into_iter();
        let part = |line: &str| line.split_once(words).unwrap().1.to_owned();
        let parts = lines.map(part);
        parts
            .filter_map(|part| Some(part.strip_suffix(end)?.to_owned()))
            .collect()
    };
    let started = [
        "store",
        "loader",
        "driver",
        "collection",
        "command authority",
        "event recorder",
        "state writer",
        "scan thread",
        "API",
    ];
    let changed = "INFO a part has changed part=";
    let to_running = " before=starting after=running cause=\"started\"";
    assert_eq!(parts(changed, to_running), started);
    let stopped = [
        "API",
        "scan thread",
        "state writer",
        "event recorder",
        "command authority",
        "driver",
        "collection",
        "loader",
        "journal",
        "store",
    ];
    assert_eq!(parts("INFO stopped part=", ""), stopped);
    for writer in [
        "log",
        "node_store_log",
        "node_store_checkpoint",
        "snapshots",
    ] {
        let lines = node.lines_with(&format!("INFO bytes written part=\"{writer}\" total=\""));
        assert_eq!(lines.len(), 2, "{writer}: {:#?}", node.log);
    }
    let last = node.log.last().unwrap();
    assert!(
        last.ends_with("INFO the node has stopped claims_left=0"),
        "{last}"
    );
    assert_eq!(node.complaints(), Vec::<&String>::new());
}

/// A program that starts a node learns from the log where its API is. It need not wait for anything after that line, and
/// two nodes never get in each other's way.
#[tokio::test(flavor = "multi_thread")]
async fn two_nodes_that_start_together_get_a_port_each_and_answer_as_soon_as_the_log_has_it() {
    let sites = [Site::new().await, Site::new().await];
    let mut nodes = sites.each_ref().map(Site::launch);
    let addresses = nodes.each_mut().map(|node| {
        node.until_line("the API listens");
        assert!(node.lines_with("the node runs").is_empty());
        let fan: PointId = id(1);
        let (status, point) = node.get(&format!("/api/v0/points/{fan}"));
        assert_eq!(status, 200, "{point}");
        node.api()
    });
    assert_ne!(addresses[0], addresses[1]);
    for (node, address) in nodes.iter_mut().zip(addresses) {
        assert!(address.ip().is_loopback() && address.port() != 0);
        node.until_line("the node runs");
        node.signal(Signal::TERM);
        assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
        assert_eq!(node.api(), address);
    }
}

/// Each line has a time, and the first one says which version runs from which file.
#[tokio::test(flavor = "multi_thread")]
async fn the_log_says_what_the_node_goes_by() {
    let site = Site::new().await;
    let mut node = site.launch();
    node.until_line("the node runs");
    let first = &node.log[0];
    assert!(
        first.contains("Z  INFO the node starts version="),
        "{first}"
    );
    for words in [env!("CARGO_PKG_VERSION"), "node.toml", "node.db", " boot="] {
        assert!(first.contains(words), "{words} is not in {first}");
    }
    assert_eq!(
        node.lines_with("a default applies").len(),
        6,
        "{:#?}",
        node.log
    );
    node.signal(Signal::INT);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    assert_eq!(node.lines_with("told to stop signal=\"SIGINT\"").len(), 1);
}

/// Each is killed as soon as it has its number, before it does anything with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_after_a_kill_has_a_number_of_its_own() {
    let site = Site::new().await;
    for number in 1..=3 {
        let mut node = site.launch();
        node.until_line(&format!("this start has its number start={number}"));
        node.signal(Signal::KILL);
        assert_eq!(node.end_within(LONG), None);
    }
    let node = site.start();
    let fan: PointId = id(1);
    let (status, point) = node.get(&format!("/api/v0/points/{fan}"));
    assert_eq!(status, 200, "{point}");
    assert_eq!(point["last_sample"]["start"], 4, "{point}");
}

/// The power fails, or somebody kills the process. The value stays on the equipment, and the next node finds it in its
/// ledger. Where the machine names its boots the claim goes on until its end or the next stop, and elsewhere it ends
/// at the start.
#[tokio::test(flavor = "multi_thread")]
async fn a_claim_that_a_killed_node_left_is_found_and_released_by_the_next_one() {
    let site = Site::new().await;
    let mut node = site.start();
    let claim = node.turn_on_the_fan();
    node.signal(Signal::KILL);
    assert_eq!(node.end_within(LONG), None);
    assert!(site.fan_is_held().await);

    let mut node = site.start();
    let found = node.lines_with("the ledger has a claim from before this start");
    assert!(found.len() == 1 && found[0].contains(&claim), "{found:?}");
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    assert!(!site.fan_is_held().await);
}
