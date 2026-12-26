//! A part that the node cannot go on without fails in the real process. The part takes the fault where it marks its
//! heartbeat ([`FROM_OUTSIDE`](kelva_base::supervision::faults::FROM_OUTSIDE)), and the test says when.

use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::Signal;

use crate::recording::journal;
use crate::site::{LONG, Node, PAUSE, Site};

/// What the node says when it ends itself for a part.
const ENDS_NOW: &str = "the node cannot go on without a part that failed";

/// Two parts. The fault finds them by the order in which the node starts its parts.
const COMMANDS: Fails = Fails(5, "command authority");
const COLLECTION: Fails = Fails(6, "collection");

/// The number of the heartbeat of a part, and the name of that part in the log.
#[derive(Clone, Copy)]
struct Fails(u8, &'static str);

impl Fails {
    /// A site whose nodes have the fault in this part, once [`now`] says so.
    async fn at_a_site(self, fault: &str) -> Site {
        a_site_that(self.0, fault).await
    }
}

/// A site whose nodes have the fault at the heartbeat with this number, once [`now`] says so.
pub async fn a_site_that(heartbeat: u8, fault: &str) -> Site {
    let mut site = Site::new().await;
    let file = site.folder.join("fail");
    site.fault = Some(format!("{heartbeat} {fault} {}", file.display()));
    site
}

/// Makes the part fail, and waits until it has.
pub fn now(site: &Site) {
    let file = site.folder.join("fail");
    fs::write(&file, "").unwrap();
    let began = Instant::now();
    while file.exists() {
        assert!(
            began.elapsed() < LONG,
            "the part does not come to the fault"
        );
        thread::sleep(PAUSE);
    }
}

/// The node has ended itself, and says why in one line. Gives that line.
fn ended_itself<'a>(node: &'a Node, part: &str) -> &'a str {
    let told = node.lines_with(ENDS_NOW);
    let [line] = *told else {
        panic!("{:#?}", node.log);
    };
    assert!(line.contains("ERROR"), "{line}");
    assert!(line.contains(&format!("part={part} ")), "{line}");
    assert!(node.lines_with("the node has stopped").is_empty());
    assert!(
        node.lines_with("part=command authority before=running after=stopping")
            .is_empty()
    );
    line
}

/// The next node finds the claim in the ledger, and its stop releases it. It goes on with the claim where the system
/// names its boots, and elsewhere it releases the claim at once.
async fn the_next_start_has_the_claim(site: &Site, claim: &str) {
    assert!(site.fan_is_held().await);
    let mut node = site.start();
    let found = node.lines_with("the ledger has a claim from before this start");
    assert!(found.len() == 1 && found[0].contains(claim), "{found:?}");
    if cfg!(target_os = "linux") {
        assert!(site.fan_is_held().await);
    }
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    assert!(site.fans_slot_is_empty().await);
    let starts = journal(site);
    let without_notice = r#"2 node.process.started {"ended":"without_notice"}"#;
    assert!(
        starts.iter().any(|entry| entry == without_notice),
        "{starts:?}"
    );
}

/// It is silent for ten seconds first, and the last lines have one.
#[tokio::test(flavor = "multi_thread")]
async fn a_command_authority_that_hangs_ends_the_node_with_3_and_the_next_start_has_its_claims() {
    let site = COMMANDS.at_a_site("block").await;
    let mut node = site.start();
    let claim = node.turn_on_the_fan();
    now(&site);
    let began = Instant::now();
    assert_eq!(node.end_within(LONG), Some(3), "{:#?}", node.log);
    let took = began.elapsed().as_secs();
    assert!((8..=15).contains(&took), "{took}");
    let line = ended_itself(&node, COMMANDS.1);
    assert!(line.contains("cause=\"silent\""), "{line}");
    the_next_start_has_the_claim(&site, &claim).await;
}

/// The part takes every other worker of its runtime with it, in the middle of its work. Whichever of the two is silent for
/// ten seconds first, the line names the runtime.
#[tokio::test(flavor = "multi_thread")]
async fn a_core_runtime_that_freezes_ends_the_node_with_3_and_the_line_says_that_it_was_the_runtime()
 {
    for part in [COMMANDS, COLLECTION] {
        let site = part.at_a_site("freeze").await;
        let mut node = site.start();
        let claim = node.turn_on_the_fan();
        // The part is silent before the last worker is blocked, and marks at least every two seconds before that.
        let began = Instant::now();
        now(&site);
        assert_eq!(node.end_within(LONG), Some(3), "{:#?}", node.log);
        let took = began.elapsed().as_secs();
        assert!((8..=17).contains(&took), "{took}");
        let told = node.lines_with(ENDS_NOW);
        let [line] = *told else {
            panic!("{:#?}", node.log);
        };
        let is_named = line.contains("part=core_runtime ")
            || line.contains("cause=\"silent\" also_silent=\"core_runtime\" ");
        assert!(is_named, "{line}");
        let answers = "core_runtime_answers=false service_runtime_answers=true";
        assert!(line.contains(answers), "{line}");
        the_next_start_has_the_claim(&site, &claim).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_part_that_panics_ends_the_node_with_3_at_once_and_the_next_start_has_its_claims() {
    for part in [COMMANDS, COLLECTION] {
        let site = part.at_a_site("panic").await;
        let mut node = site.start();
        let claim = node.turn_on_the_fan();
        now(&site);
        let began = Instant::now();
        assert_eq!(node.end_within(LONG), Some(3), "{:#?}", node.log);
        // Ten seconds would be a silence.
        assert!(began.elapsed() < Duration::from_secs(8));
        ended_itself(&node, part.1);
        the_next_start_has_the_claim(&site, &claim).await;
    }
}

/// The part fails at its first mark, before the node runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_part_that_panics_during_the_start_ends_the_node_with_3() {
    let site = COMMANDS.at_a_site("panic").await;
    fs::write(site.folder.join("fail"), "").unwrap();
    let mut node = site.launch();
    assert_eq!(node.end_within(LONG), Some(3), "{:#?}", node.log);
    ended_itself(&node, COMMANDS.1);
}

/// Nobody reads the log, and the node ends all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_part_that_hangs_ends_the_node_with_3_while_the_log_takes_no_line() {
    let site = COLLECTION.at_a_site("block").await;
    let (mut node, stuck) = site.launch_with_a_log_that_gets_stuck();
    node.turn_on_the_fan();
    now(&site);
    assert_eq!(node.end_within(LONG), Some(3));
    assert!(stuck.has_stayed_full());
    assert!(site.fan_is_held().await);
}

/// The stop goes on without the part, and releases what the node holds.
#[tokio::test(flavor = "multi_thread")]
async fn a_signal_before_the_hang_shows_stops_the_node_with_1_and_releases_its_claims() {
    let site = COLLECTION.at_a_site("block").await;
    let mut node = site.start();
    node.turn_on_the_fan();
    now(&site);
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(1), "{:#?}", node.log);
    assert!(node.lines_with(ENDS_NOW).is_empty(), "{:#?}", node.log);
    let given_up = node.lines_with("it did not stop in time, and is given up part=collection");
    assert_eq!(given_up.len(), 1, "{:#?}", node.log);
    let last = node.log.last().unwrap();
    assert!(
        last.contains("was_asked=true parts_in_order=false claims_left=0"),
        "{last}"
    );
    assert!(site.fans_slot_is_empty().await);
}

/// The stop waits for the releases, and nobody makes them. That may take three minutes.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_signal_ends_a_node_at_once_whose_stop_hangs() {
    let site = COMMANDS.at_a_site("block").await;
    let mut node = site.start();
    let claim = node.turn_on_the_fan();
    now(&site);
    node.signal(Signal::TERM);
    node.until_line("part=command authority before=running after=stopping");
    let began = Instant::now();
    // Longer than the part may be silent, and longer than two signals count as one.
    thread::sleep(Duration::from_secs(13));
    assert!(!node.has_ended(), "{:#?}", node.log);
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(1), "{:#?}", node.log);
    assert!(began.elapsed() < Duration::from_secs(20));
    assert_eq!(node.lines_with("told to stop a second time").len(), 1);
    assert!(node.lines_with(ENDS_NOW).is_empty(), "{:#?}", node.log);
    the_next_start_has_the_claim(&site, &claim).await;
}
