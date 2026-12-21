//! The node and root. Started as root, the node refuses. A test that runs as root starts every other node as nobody,
//! and the tests here hold the harness to that ([`node_user`]).

use std::fs::{self, Permissions};
use std::io::{self, ErrorKind, Write};
use std::net::{Ipv4Addr, UdpSocket};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;

use crate::node_user::{self, NOBODY};
use crate::site::{LONG, Node, Site};

/// Root may do anything on the machine, and the node needs none of it, so it refuses before it reads its file. The
/// file is good, and its device is a socket of this test. This is the one test that starts the node as root, so it
/// runs only when the test is root. Otherwise it says that it did not run.
#[tokio::test(flavor = "multi_thread")]
async fn started_as_root_the_node_ends_with_1_and_opens_no_store() {
    if !node_user::is_root() {
        // Straight to stderr, past the capture of the test harness, so that `cargo test` shows it as well.
        let words = "not run: this test is not root, and only root can start the node as root (docs/testing.md)";
        writeln!(io::stderr(), "{words}").unwrap();
        return;
    }
    let site = Site::new().await;
    let device = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let simulated = site.device.udp_address().unwrap().to_string();
    let file = site.file();
    assert!(file.contains(&simulated), "{file}");
    let file = file.replace(&simulated, &device.local_addr().unwrap().to_string());
    fs::write(site.folder.join("node.toml"), file).unwrap();

    let mut node = Node::spawn(&mut site.command(), site.api);
    assert_eq!(node.end_within(LONG), Some(1), "{:#?}", node.log);
    let words = "kelva-node: it does not run as root; start it as a user of its own";
    assert_eq!(node.log, [words]);
    let files = fs::read_dir(&site.folder).unwrap();
    let files: Vec<_> = files.map(|entry| entry.unwrap().file_name()).collect();
    assert_eq!(files, ["node.toml"]);
    // The process has ended, so whatever it sent to the device is here.
    device.set_nonblocking(true).unwrap();
    let heard = device.recv(&mut [0; 1500]);
    assert_eq!(heard.unwrap_err().kind(), ErrorKind::WouldBlock);
}

/// What `id` says with `flag`, started by `command`.
fn identity(command: &mut Command, flag: &str) -> String {
    let output = command.arg(flag).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// `id -G` names the group and every supplementary group. A root test keeps none of its own groups for the node.
#[test]
fn a_root_test_starts_the_node_as_nobody_with_no_other_group_and_any_other_test_as_itself() {
    let of_node = |flag| identity(node_user::as_the_node_user(&mut Command::new("id")), flag);
    let of_test = |flag| identity(&mut Command::new("id"), flag);
    let expected = if node_user::is_root() {
        [NOBODY.to_string(), NOBODY.to_string(), NOBODY.to_string()]
    } else {
        [of_test("-u"), of_test("-g"), of_test("-G")]
    };
    let found = [of_node("-u"), of_node("-g"), of_node("-G")];
    assert_eq!(found, expected);
    assert_ne!(found[0], "0");
}

/// As root, the folder is one that only root may enter. A test that is not root may not become another user at all.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_cannot_be_started_as_another_user_is_said_in_one_line() {
    let site = Site::new().await;
    fs::set_permissions(&site.folder, Permissions::from_mode(0o700)).unwrap();
    let own = rustix::process::getuid().as_raw();
    let other = if own == NOBODY { NOBODY - 1 } else { NOBODY };
    let said = node_user::cannot_start(other, &site.folder).unwrap();
    assert_eq!(said.lines().count(), 1, "{said}");
    let node = env!("CARGO_BIN_EXE_kelva-node");
    let words = format!(
        "the node {node:?} cannot be started as user {other} in {:?} (",
        site.folder
    );
    assert!(said.starts_with(&words), "{said}");
    assert!(
        said.ends_with("run the gate as a user that is not root"),
        "{said}"
    );
}

/// The folder holds what the test wrote and a link to the folder of another site. Only what is in the folder itself
/// changes hands, and only when the test is root.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_is_handed_over_with_what_is_in_it_and_never_what_a_link_leads_to() {
    let (site, other) = (Site::new().await, Site::new().await);
    let file = site.folder.join("node.toml");
    fs::write(&file, site.file()).unwrap();
    let link = site.folder.join("elsewhere");
    symlink(&other.folder, &link).unwrap();
    node_user::hand_over(&site.folder);
    let owner = |path: &Path| fs::symlink_metadata(path).unwrap().uid();
    let test = rustix::process::geteuid().as_raw();
    let node = if node_user::is_root() { NOBODY } else { test };
    for path in [&site.folder, &file, &link] {
        assert_eq!(owner(path), node, "{path:?}");
    }
    assert_eq!(owner(&other.folder), test);
}
