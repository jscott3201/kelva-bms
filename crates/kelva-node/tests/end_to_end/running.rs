//! From a file to a running node, and to its end.

use kelva_base::id::PointId;
use rustix::process::Signal;

use crate::recording::revisions_and_open_drafts;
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

/// It prints the numbers of a real process, for the record of whoever changes them. So the log of each run on CI also has what
/// the disk of that machine says of its wear.
#[tokio::test(flavor = "multi_thread")]
async fn the_log_says_what_memory_the_process_and_each_part_of_it_take_or_why_nobody_knows() {
    let site = Site::new().await;
    let mut node = site.start();
    node.turn_on_the_fan();
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    // At the start and at the end of the stop.
    let both = |words: &str| -> [String; 2] {
        let said = node.lines_with(words).into_iter().map(|line| {
            println!("{line}");
            let (_, said) = line.split_once(words).unwrap();
            said.trim_end_matches('"').to_owned()
        });
        said.collect::<Vec<_>>().try_into().unwrap()
    };
    let estimated = |said: &String| -> u64 {
        let number = said.strip_suffix(" estimated").unwrap();
        number.parse().unwrap()
    };
    let parts = ["engines", "point_table", "driver", "log_queue", "api"];
    let parts = parts.map(|part| both(&format!("INFO memory used part=\"{part}\" bytes=\"")));
    assert_eq!(node.lines_with("memory used").len(), 2 * parts.len());
    let parts = parts.each_ref().map(|both| both.each_ref().map(estimated));
    // The API begins in the moment of the first look, so it may have nothing yet.
    assert!(parts[..4].iter().all(|[start, _]| *start > 0), "{parts:?}");
    let totals = both("INFO memory of the process total=\"");
    let lefts = both("INFO memory that no part explains not_accounted=\"");
    for (at, (total, left)) in totals.iter().zip(&lefts).enumerate() {
        if cfg!(target_os = "linux") {
            let sum: u64 = parts.iter().map(|part| part[at]).sum();
            let total = estimated(total);
            println!("the parts take {sum} of {total} bytes");
            assert_eq!(estimated(left) + sum, total);
            // No node runs in less, and a wrong unit shows.
            assert!((4 << 20..4 << 30).contains(&total), "{total}");
        } else {
            assert_eq!([total, left], ["unknown not_on_this_system"; 2]);
        }
    }
    let flash = node.lines_with("part=\"flash\"");
    println!("{flash:#?}");
    assert_eq!(flash.len(), 2);
    for line in flash {
        let is_linux = !line.contains("reason=\"not_on_this_system\"");
        assert_eq!(is_linux, cfg!(target_os = "linux"), "{line}");
        assert!(
            !line.contains("\"not_read\"") && !line.contains("no_answer"),
            "{line}"
        );
    }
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

/// Each line has a time, and the first one says which version runs from which file. The file names no time zone. That of the
/// site is said once, and never as a default: it can be another one by now than that of a file without the key.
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
        5,
        "{:#?}",
        node.log
    );
    // This start can still be refused when it says so, and then nothing is released.
    let of_other_systems = "INFO this system does not name its boots, so a node that runs releases the claims from before its start";
    let boots = node.lines_with("name its boots");
    assert_eq!(boots.len(), usize::from(!cfg!(target_os = "linux")));
    assert!(
        boots.iter().all(|line| line.ends_with(of_other_systems)),
        "{boots:?}"
    );
    assert_eq!(node.lines_with("Etc/UTC").len(), 1, "{:#?}", node.log);
    let zone = node.lines_with("the site has its time zone");
    assert!(
        zone.len() == 1 && zone[0].contains(" zone=Etc/UTC "),
        "{zone:?}"
    );
    let revision = node.lines_with("this site revision is in force revision=1 ");
    assert_eq!(revision.len(), 1, "{:#?}", node.log);
    // Nobody is told that the store runs before the node has a site to run by.
    let at = |words: &str| {
        node.log
            .iter()
            .position(|line| line.contains(words))
            .unwrap()
    };
    assert!(at("this site revision is in force") < at("part=store before=starting after=running"));
    node.signal(Signal::INT);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    assert_eq!(node.lines_with("told to stop signal=\"SIGINT\"").len(), 1);
}

/// Each is killed as soon as it has its number, before it does anything with it. So it has published nothing, or nobody knows
/// how far it came.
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
    assert_eq!(revisions_and_open_drafts(&site), ["1 0"]);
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
