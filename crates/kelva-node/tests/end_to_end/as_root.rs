//! The node and root. Started as root, the node refuses. A test that runs as root starts every other node as nobody,
//! and the tests here hold the harness to that ([`node_user`]).

use std::fs::{self, Permissions};
use std::io::{self, ErrorKind, Write};
use std::net::{Ipv4Addr, UdpSocket};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::Path;
use std::process::{Command, Stdio};

use crate::node_user::{self, NOBODY, Refused};
use crate::site::{LONG, Site};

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

    let mut node = site.spawn_as_the_test_user(&mut site.command());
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

/// The words after `name:` on a line of a `/proc/<pid>/status` file.
fn field<'a>(status: &'a str, name: &str) -> Vec<&'a str> {
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'));
    let line = line.unwrap_or_else(|| panic!("no {name} in {status}"));
    line.split_whitespace().collect()
}

/// `id -G` names the group and every supplementary group. A root test keeps none of its own groups for the node, and
/// any other test starts it as itself.
///
/// As root on Linux the test also reads the state of a child from outside it, while it runs: real, effective, saved and
/// file system ids, groups, capabilities, and the descriptors it holds, which are its standard input, output and error
/// alone. The child is `sleep`, started the way a node is.
#[test]
fn a_root_test_starts_the_node_as_nobody_with_no_group_capability_or_inherited_descriptor() {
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
    if !(node_user::is_root() && cfg!(target_os = "linux")) {
        return;
    }

    let mut sleep = Command::new("sleep");
    let sleep = sleep.arg("30").stdin(Stdio::null()).stdout(Stdio::null());
    let mut child = node_user::as_the_node_user(sleep.stderr(Stdio::piped()))
        .spawn()
        .unwrap();
    let proc = Path::new("/proc").join(child.id().to_string());
    let status = fs::read_to_string(proc.join("status"));
    let held = fs::read_dir(proc.join("fd")).map(|held| held.collect::<Vec<_>>());
    child.kill().unwrap();
    child.wait().unwrap();

    let status = status.unwrap();
    let nobody = NOBODY.to_string();
    assert_eq!(field(&status, "Uid"), [&*nobody; 4], "{status}");
    assert_eq!(field(&status, "Gid"), [&*nobody; 4], "{status}");
    assert_eq!(field(&status, "Groups"), Vec::<&str>::new(), "{status}");
    for capabilities in ["CapPrm", "CapEff", "CapAmb"] {
        let none = ["0000000000000000"];
        assert_eq!(field(&status, capabilities), none, "{status}");
    }
    let held = held
        .unwrap()
        .into_iter()
        .map(|entry| entry.unwrap().file_name());
    let mut held: Vec<_> = held.map(|name| name.into_string().unwrap()).collect();
    held.sort();
    assert_eq!(held, ["0", "1", "2"]);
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

/// Who owns what is at `path` itself, a link included.
fn owner(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().uid()
}

/// The user of this test.
fn this_test() -> u32 {
    rustix::process::geteuid().as_raw()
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
    node_user::hand_over(&site.folder, site.made).unwrap();
    let node = if node_user::is_root() {
        NOBODY
    } else {
        this_test()
    };
    for path in [&site.folder, &file, &link] {
        assert_eq!(owner(path), node, "{path:?}");
    }
    assert_eq!(owner(&other.folder), this_test());
}

/// Once a folder is nobody's, any program of that user may move it and put something else at its name. Nothing but
/// the folder the test made, directly in the temporary folder, is handed over, and nothing else changes hands.
#[tokio::test(flavor = "multi_thread")]
async fn a_hand_over_takes_only_the_folder_the_test_made_directly_in_the_temporary_folder() {
    let (site, other) = (Site::new().await, Site::new().await);
    let temporary = std::env::temp_dir();
    let (above, deeper) = (temporary.join(".."), site.folder.join("deeper"));
    let outside: [&Path; 4] = [Path::new("/"), &temporary, &above, &deeper];
    for outside in outside {
        let refused = node_user::hand_over(outside, site.made);
        assert!(
            matches!(refused, Err(Refused::Outside)),
            "{outside:?}: {refused:?}"
        );
    }
    let refused = node_user::hand_over(&site.folder, other.made);
    assert!(
        matches!(refused, Err(Refused::NotTheOneMade)),
        "{refused:?}"
    );

    let moved = site.folder.with_extension("moved");
    fs::rename(&site.folder, &moved).unwrap();
    let in_its_place: [&dyn Fn(&Path); 3] = [
        &|at| symlink(&other.folder, at).unwrap(),
        &|at| fs::write(at, "").unwrap(),
        &|_| {},
    ];
    for put in in_its_place {
        put(&site.folder);
        let refused = node_user::hand_over(&site.folder, site.made);
        let _ = fs::remove_file(&site.folder);
        assert!(
            matches!(refused, Err(Refused::NotTheOneMade)),
            "{refused:?}"
        );
    }
    fs::rename(&moved, &site.folder).unwrap();
    for path in [&site.folder, &other.folder] {
        assert_eq!(owner(path), this_test(), "{path:?}");
    }
    assert!(node_user::hand_over(&site.folder, site.made).is_ok());
}

/// A second name of a file outside the folder would give that file to nobody. It is refused, and the file keeps its
/// owner.
#[tokio::test(flavor = "multi_thread")]
async fn a_hand_over_refuses_an_entry_that_has_another_name() {
    let (site, other) = (Site::new().await, Site::new().await);
    let outside = other.folder.join("outside");
    fs::write(&outside, "").unwrap();
    fs::hard_link(&outside, site.folder.join("inside")).unwrap();
    let refused = node_user::hand_over(&site.folder, site.made);
    let named = matches!(&refused, Err(Refused::Linked(name)) if name.to_str() == Some("inside"));
    assert!(named, "{refused:?}");
    assert_eq!(owner(&outside), this_test());
}
