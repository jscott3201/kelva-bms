//! `kelva-node --check` beside the store of a node, as a process of its own.
//!
//! It runs as the user of the test. When that is root, the store belongs to somebody else, and what the check leaves there
//! has to be the node's all the same.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::os::unix::fs::MetadataExt;
use std::process::Command;

use rustix::process::Signal;

use crate::site::{LONG, Site};

/// What the check says of the file of the site after this edit, and that it ends with 0.
fn check(site: &Site, old: &str, new: &str) -> String {
    let (file, at) = (site.file(), site.folder.join("changed.toml"));
    assert_eq!(file.matches(old).count(), 1, "{old}");
    fs::write(&at, file.replace(old, new)).unwrap();
    let mut check = Command::new(env!("CARGO_BIN_EXE_kelva-node"));
    let output = check.arg("--check").arg(&at).output().unwrap();
    fs::remove_file(at).unwrap();
    let (says, errors) = (output.stdout, String::from_utf8(output.stderr).unwrap());
    assert_eq!((output.status.code(), &*errors), (Some(0), ""));
    String::from_utf8(says).unwrap()
}

/// Each file in the folder of the site: who owns it, and what is in it.
fn files(site: &Site) -> BTreeMap<String, (u32, Vec<u8>)> {
    let files = fs::read_dir(&site.folder).unwrap().map(|file| {
        let file = file.unwrap();
        let owner = file.metadata().unwrap().uid();
        let name = file.file_name().into_string().unwrap();
        (name, (owner, fs::read(file.path()).unwrap()))
    });
    files.collect()
}

const NAME: &str = "Supply fan status";
const CHANGES: &str =
    "A start would change this of the site, which is at revision 1:\n  changed point ";
const NOTHING: &str = "A start would change nothing of the site. Its revision 1 says the same.\n";

/// The lock of the store belongs to the node that runs. A person asks before the restart, so this is how it is mostly used.
#[tokio::test(flavor = "multi_thread")]
async fn beside_a_running_node_the_check_answers_and_the_node_goes_on() {
    let site = Site::new().await;
    let mut node = site.start();
    node.turn_on_the_fan();
    let names = || files(&site).into_keys().collect::<Vec<_>>();
    let before = names();
    let says = check(&site, NAME, "Proof of the fan");
    assert!(says.contains(CHANGES), "{says}");
    assert!(!says.contains("Proof"), "{says}");
    assert!(check(&site, NAME, NAME).contains(NOTHING));
    assert_eq!(names(), before);

    assert_eq!(node.get("/api/v0/points").0, 200);
    assert!(site.fan_is_held().await);
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    assert!(site.fans_slot_is_empty().await);
    assert!(node.lines_with("ERROR").is_empty(), "{:#?}", node.log);
}

/// SQLite takes a log beside an empty file for one that belongs to nothing, and deletes it as soon as somebody reads the file.
/// Here the log has the whole store. The node that runs has it open, and goes on with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_log_beside_a_store_that_is_empty_or_gone_is_still_there_after_the_check() {
    // One byte, as `echo` leaves it, is nothing for SQLite.
    let cases = [Some(""), Some("\n"), None].map(|it| [(it, true), (it, false)]);
    for (left_in_it, is_running) in cases.into_iter().flatten() {
        let is_there = left_in_it.is_some();
        let case = format!("there {left_in_it:?}, running {is_running}");
        let site = Site::new().await;
        let mut node = site.start();
        // Its last new connection has read then. One that opens just as the file is emptied would still take the log away.
        node.until_line("part=\"starts\"");
        if !is_running {
            node.signal(Signal::KILL);
            assert_eq!(node.end_within(LONG), None);
        }
        match left_in_it {
            Some(text) => fs::write(site.store(), text).unwrap(),
            None => fs::remove_file(site.store()).unwrap(),
        }
        let before = files(&site);
        let log = &before["node.db-wal"].1;
        let says = check(&site, NAME, "Proof of the fan");
        let last = says.lines().last().unwrap();
        let begins = match is_there {
            true => format!(
                "The store {:?} is empty, but the log beside it has ",
                site.store()
            ),
            false => format!(
                "The store {:?} is not there, but the log beside it has ",
                site.store()
            ),
        };
        assert!(last.starts_with(&begins), "{case}: {says}");
        assert!(last.contains(" Do not start the node. "), "{case}: {says}");
        let mut after = files(&site);
        if is_running {
            // It stores more meanwhile, and only behind what there is.
            assert!(after["node.db-wal"].1.starts_with(log), "{case}");
            assert_eq!(after.contains_key("node.db"), is_there, "{case}");
        } else {
            assert!(
                last.contains(&format!(" has {} bytes: ", log.len())),
                "{says}"
            );
            after.retain(|name, _| before.contains_key(name));
            assert!(after == before, "{case}: {:?}", after.keys());
        }
        if is_there && is_running {
            node.turn_on_the_fan();
            node.signal(Signal::TERM);
            assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
            assert!(check(&site, NAME, "Proof of the fan").contains(CHANGES));
        }
    }
}

/// Since the restart the log has only what was stored after it. The guide sends a person on to the next step then.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_has_started_again_cannot_write_an_empty_store_back_and_the_check_says_the_same_as_before()
 {
    let site = Site::after_a_kill().await;
    for is_again in [false, true] {
        let mut node = site.start();
        if is_again {
            node.turn_on_the_fan();
            node.until_line("part=\"starts\"");
            let store = OpenOptions::new().write(true).open(site.store());
            store.unwrap().set_len(0).unwrap();
        }
        node.signal(Signal::TERM);
        assert_eq!(node.end_within(LONG), Some(i32::from(is_again)));
        assert!(site.fans_slot_is_empty().await);
    }
    let before = files(&site);
    let says = check(&site, NAME, "Proof of the fan");
    let begins = format!("The store {:?} is empty, but the log ", site.store());
    assert!(says.lines().last().unwrap().starts_with(&begins), "{says}");
    assert!(files(&site) == before);
}

/// The file names no zone any more, and the site keeps the one that it has. A person who reads "UTC" would expect that the start
/// changes it.
#[tokio::test(flavor = "multi_thread")]
async fn utc_is_shown_as_the_default_only_for_a_site_that_has_no_other_zone() {
    let site = Site::new().await;
    let default = "site.time_zone = \"Etc/UTC\"\n";
    for zone in ["", "[site]\ntime_zone = \"America/Chicago\"\n"] {
        let mut node = site.launch_from(&(zone.to_owned() + &site.file()));
        node.until_line("the node runs");
        node.signal(Signal::TERM);
        assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
        let says = check(&site, NAME, NAME);
        assert_eq!(says.contains(default), zone.is_empty(), "{says}");
        assert!(says.contains("A start would change nothing "), "{says}");
    }
}

/// A killed node has left its last changes in the write-ahead log, and a stopped one has left none. The next node has to be
/// able to write to every file that the check has made.
#[tokio::test(flavor = "multi_thread")]
async fn beside_a_node_that_has_ended_the_check_leaves_what_is_stored_and_the_next_one_starts() {
    let site = Site::after_a_kill().await;
    for is_stopped in [false, true] {
        if is_stopped {
            let mut node = site.start();
            node.signal(Signal::TERM);
            assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
            assert!(site.fans_slot_is_empty().await);
        }
        let before = files(&site);
        let log = before.get("node.db-wal").map_or(0, |log| log.1.len());
        assert_eq!(log == 0, is_stopped);
        assert!(check(&site, NAME, "Proof of the fan").contains(CHANGES));
        let mut after = files(&site);
        let owner = before["node.db"].0;
        assert!(after.values().all(|file| file.0 == owner));
        // The index of the log has nothing that is stored, and an empty log neither.
        let is_nothing = |name: &str, bytes: &[u8]| {
            name == "node.db-shm" || (name == "node.db-wal" && bytes.is_empty())
        };
        after.retain(|name, file| !is_nothing(name, &file.1));
        let mut before = before;
        before.retain(|name, file| !is_nothing(name, &file.1));
        assert!(after == before, "{:?}", after.keys());
    }
    let mut node = site.start();
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
}
