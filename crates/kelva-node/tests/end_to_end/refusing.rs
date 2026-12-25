//! What a node does not start with. It says why and ends with 1, and nothing of it has touched the device.

use std::fs;
use std::net::TcpListener;
use std::process::Command;

use rustix::process::Signal;

use crate::site::{API, LONG, Node, Site};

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
    let mut check = site.spawn(check.arg("--check").arg(file));
    assert_eq!(check.end_within(LONG), Some(1));
    assert_eq!(node.log, check.log);
    assert!(node.log[0].contains("is refused"), "{:#?}", node.log);
    assert!(!site.store().exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_port_that_another_program_has_is_named_and_nothing_starts() {
    let site = Site::new().await;
    let other = TcpListener::bind(API).unwrap();
    let taken = other.local_addr().unwrap().to_string();
    let mut node = site.launch_from(&site.file().replace(API, &taken));
    let refused = refusal(&mut node);
    let words = format!("it cannot take the port of its API, {taken}");
    assert!(refused.contains(&words), "{refused}");
    assert!(node.lines_with("after=running").is_empty());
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
    // Whoever has only written a wrong path must not put a store over that file.
    let looks_first = ". Look first at `path` in `[store]` of the node file. ";
    assert!(refused.contains(looks_first), "{refused}");
    assert!(!refused.contains("a copy of the store"), "{refused}");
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

/// No file can grow.
#[tokio::test(flavor = "multi_thread")]
async fn a_full_disk_at_the_start_is_said_and_nothing_starts() {
    let site = Site::new().await;
    fs::write(site.folder.join("node.toml"), site.file()).unwrap();
    let mut command = site.command_on_a_full_disk(0);
    let mut node = site.spawn(&mut command);
    let refused = refusal(&mut node);
    assert!(refused.contains("the store cannot be opened"), "{refused}");
    assert!(node.lines_with("a part has changed part=driver").is_empty());
}

/// The disk has no room for the change that counts the start, and that shows only when it is written at the end. The
/// log of the store is longer than any file may grow here, and the test has it open, so that nobody empties it.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_of_which_nobody_knows_whether_it_is_counted_does_not_run() {
    let site = Site::new().await;
    let mut node = site.start();
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);

    let open = rusqlite::Connection::open(site.store()).unwrap();
    open.execute_batch(
        "PRAGMA wal_autocheckpoint = 0;
         CREATE TABLE long (words TEXT);
         INSERT INTO long VALUES (hex(randomblob(200000)));
         DROP TABLE long;",
    )
    .unwrap();
    let mut command = site.command_on_a_full_disk(128);
    let mut node = site.spawn(&mut command);
    let refused = refusal(&mut node);
    let words = "this start cannot be counted: nobody knows whether it is stored";
    assert!(refused.contains(words), "{refused}");
    assert!(node.lines_with("this start has its number").is_empty());
    assert!(node.lines_with("after=running").is_empty());

    // The disk has room again, and the next start goes on from what is there.
    drop(open);
    let mut node = site.launch();
    node.until_line("this start has its number start=2");
}
