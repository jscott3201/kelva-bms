//! What a node does not start with. It says why and ends with 1, and nothing of it has touched the device.

use std::fs;
use std::net::TcpListener;
use std::process::Command;

use rustix::process::Signal;

use crate::site::{LONG, Node, Site};

/// The last line before the end, when the node did not start.
fn refusal(node: &mut Node) -> String {
    assert_eq!(node.end_within(LONG), Some(1), "{:#?}", node.log);
    let refused = node.lines_with("ERROR the node does not start");
    assert_eq!(refused.len(), 1, "{:#?}", node.log);
    refused[0].to_owned()
}

/// There is one check, and the same file is refused by `--check`.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_fails_the_check_starts_nothing() {
    let site = Site::new().await;
    let bad = site.file().replace("operator = 8", "operator = 7");
    let mut node = site.launch_from(&bad);
    assert_eq!(node.end_within(LONG), Some(1), "{:#?}", node.log);
    let file = site.folder.join("node.toml");
    let mut check = Command::new(env!("CARGO_BIN_EXE_kelva-node"));
    let mut check = Node::spawn(check.arg("--check").arg(file), site.api);
    assert_eq!(check.end_within(LONG), Some(1));
    assert_eq!(node.log, check.log);
    assert!(node.log[0].contains("is refused"), "{:#?}", node.log);
    assert!(!site.store().exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_port_that_another_program_has_is_named_and_nothing_starts() {
    let site = Site::new().await;
    let _other = TcpListener::bind(site.api).unwrap();
    let mut node = site.launch();
    let refused = refusal(&mut node);
    let words = format!("it cannot take the port of its API, {}", site.api);
    assert!(refused.contains(&words), "{refused}");
    assert!(node.lines_with("started part=").is_empty());
    assert!(!site.store().exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_store_of_another_program_is_named_and_left_as_it_is() {
    let site = Site::new().await;
    let other = rusqlite::Connection::open(site.store()).unwrap();
    other
        .execute_batch("CREATE TABLE recipe (name TEXT)")
        .unwrap();
    drop(other);
    let before = fs::read(site.store()).unwrap();
    let mut node = site.launch();
    let refused = refusal(&mut node);
    assert!(refused.contains("the store cannot be opened"), "{refused}");
    assert_eq!(fs::read(site.store()).unwrap(), before);
}

/// The second node has ports of its own, so only the store is the same. The first one is not disturbed.
#[tokio::test(flavor = "multi_thread")]
async fn a_store_that_another_node_has_open_is_refused() {
    let site = Site::new().await;
    let mut first = site.start();
    first.turn_on_the_fan();
    let other = Site::new().await;
    let file = other.file();
    let store = |site: &Site| site.store().to_str().unwrap().to_owned();
    let mut second = other.launch_from(&file.replace(&store(&other), &store(&site)));
    let refused = refusal(&mut second);
    assert!(
        refused.contains("another node has the store open"),
        "{refused}"
    );
    assert!(site.fan_is_held().await);
    first.signal(Signal::TERM);
    assert_eq!(first.end_within(LONG), Some(0), "{:#?}", first.log);
    assert!(!site.fan_is_held().await);
}

/// No file can grow, which is what a full disk does. The shell lets the node see the error instead of ending it.
#[tokio::test(flavor = "multi_thread")]
async fn a_full_disk_at_the_start_is_said_and_nothing_starts() {
    let site = Site::new().await;
    let file = site.folder.join("node.toml");
    fs::write(&file, site.file()).unwrap();
    let mut command = Command::new("/bin/sh");
    let full = "trap '' XFSZ; ulimit -f 0; exec \"$0\" --config \"$1\"";
    let command = command.args(["-c", full, env!("CARGO_BIN_EXE_kelva-node")]);
    let mut node = Node::spawn(command.arg(&file), site.api);
    let refused = refusal(&mut node);
    assert!(refused.contains("the store cannot be opened"), "{refused}");
    assert!(node.lines_with("started part=driver").is_empty());
}
