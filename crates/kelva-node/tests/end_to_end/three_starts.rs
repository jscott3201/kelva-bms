//! What a person sees who starts the real process, stops it, starts it, loses it to a kill and starts it again. It has a
//! service manager that listens, and its store is read [from outside](crate::outside_checker) at the end.

use std::os::unix::net::UnixDatagram;
use std::thread;
use std::time::Instant;

use crate::going_on::{stop, until_the_rule_has_run};
use crate::outside_checker::{body, check};
use crate::recording::{journal, kill};
use crate::service_manager::{PING, READY, listen};
use crate::site::{LONG, Node, PAUSE, Site};

/// Waits until the API says this of the claim.
fn until_the_claim(node: &Node, claim: &str, state: &str) {
    let end = Instant::now() + LONG;
    loop {
        let (status, now) = node.get(&format!("/api/v0/claims/{claim}"));
        assert_eq!(status, 200, "{now}");
        if now["state"]["is"] == state {
            return;
        }
        assert!(Instant::now() < end, "it is not {state}: {now}");
        thread::sleep(PAUSE);
    }
}

/// The rule has left its state at the stop, and the start after the kill does not take it: another node has run since. Where
/// the machine names its boots the claim of the killed node goes on, and elsewhere the next start releases it.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_after_a_stop_and_a_kill_has_the_claim_of_the_killed_node_and_not_the_state_of_the_stopped_one()
 {
    let site = Site::new().await;
    let path = site.folder.join("notify");
    let heard = listen(UnixDatagram::bind(&path).unwrap());
    let start = || {
        let mut command = site.command();
        command.env("NOTIFY_SOCKET", &path);
        let node = site.start_by(command);
        for wanted in [READY, PING] {
            while heard.recv_timeout(LONG).unwrap().1 != wanted {}
        }
        node
    };

    let node = start();
    let released = node.turn_on_the_fan_once("one");
    assert_eq!(until_the_rule_has_run(&node, 1), "no_snapshot");
    stop(node);
    assert!(site.fans_slot_is_empty().await);

    let mut node = start();
    until_the_claim(&node, &released, "over");
    let left = node.turn_on_the_fan_once("two");
    let became = until_the_rule_has_run(&node, 2);
    assert_ne!(became, "no_snapshot");
    kill(&mut node);
    assert!(site.fan_is_held().await);

    let node = start();
    let found = node.lines_with("the ledger has a claim from before this start");
    assert!(found.len() == 1 && found[0].contains(&left), "{found:?}");
    if cfg!(target_os = "linux") {
        until_the_claim(&node, &left, "applied");
        assert!(site.fan_is_held().await);
    } else {
        until_the_claim(&node, &left, "over");
        assert!(site.fans_slot_is_empty().await);
    }
    assert_eq!(until_the_rule_has_run(&node, 3), "not_the_last_stop");
    stop(node);
    assert!(site.fans_slot_is_empty().await);

    let entries = check(&site.store());
    let last = entries.last().unwrap();
    assert_eq!((&*last.kind, last.start), ("node.process.stopped", Some(3)));
    assert_eq!(body(last)["claims_left"], 0);
    let mut stops = entries.iter().filter(|entry| entry.kind == last.kind);
    let first_stop = stops.next().unwrap().sequence;
    let after_it = format!(r#"2 node.process.started {{"ended":"stopped","entry":{first_stop}}}"#);
    let expected = [
        r#"1 node.process.started {"ended":"first_start"}"#,
        "1 node.process.stopped asked",
        &after_it,
        r#"3 node.process.started {"ended":"without_notice"}"#,
        "3 node.process.stopped asked",
    ];
    assert_eq!(journal(&site), expected);
}
