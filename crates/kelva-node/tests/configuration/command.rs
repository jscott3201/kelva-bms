//! `kelva-node` as a process: what it prints, how it ends, and that the check touches nothing.

use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, TcpListener, UdpSocket};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;

use crate::fixture::{Folder, good, line_of, set, set_in};
use crate::node_user;

/// Runs the node in the folder, as the node's user ([`node_user`]). Gives its exit code, and what it printed on stdout
/// and on stderr.
fn node(folder: &Folder, args: &[&OsStr]) -> (i32, String, String) {
    node_with(folder, args, &[])
}

/// The same, with these variables in its environment.
fn node_with(
    folder: &Folder,
    args: &[&OsStr],
    variables: &[(&str, &OsStr)],
) -> (i32, String, String) {
    if let Err(refused) = node_user::hand_over(&folder.0, folder.1) {
        panic!("{:?} is not handed over: {refused}", folder.0);
    }
    let mut command = Command::new(env!("CARGO_BIN_EXE_kelva-node"));
    let output = node_user::as_the_node_user(&mut command)
        .args(args)
        .envs(variables.iter().copied())
        .current_dir(&folder.0)
        .output()
        .unwrap();
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

/// The store of the file is in the folder, whatever this machine has at the path of [`good`].
fn check(folder: &Folder, text: &str) -> (i32, String, String) {
    fs::write(folder.at("node.toml"), in_folder(folder, text)).unwrap();
    node(folder, &["--check".as_ref(), "node.toml".as_ref()])
}

const STORE: &str = "/var/lib/kelva/node.db";

fn in_folder(folder: &Folder, text: &str) -> String {
    text.replace(STORE, folder.at("node.db").to_str().unwrap())
}

/// The files that are in the folder.
fn files(folder: &Folder) -> Vec<String> {
    let files = fs::read_dir(&folder.0).unwrap();
    let mut files: Vec<_> = files
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    files
}

#[test]
fn a_good_file_ends_with_0_and_shows_each_default_and_what_is_fixed() {
    let (folder, text) = (Folder::new(), good());
    let line = line_of(&text, "# of status");
    let expected = format!(
        "\"node.toml\" is accepted.\n\
         The level table is confirmed.\n\
         Defaults applied, because the file does not set them:\n  \
         line {line}, rule.inputs[1].device_fault = \"hold\"\n  \
         line {line}, rule.inputs[1].out_of_service = \"pass\"\n\
         Fixed in this build: the node asks for every point each 5 s, an answer may take 3 s, and the \
         rule runs each 5 s.\n\
         There is no store {:?} yet. The first start makes it and publishes the site:\n  \
         the first site revision, with 1 of device, 1 of fault_rule, 1 of network, 6 of point, 2 of rule_input, 1 of \
         setting\n",
        folder.at("node.db")
    );
    assert_eq!(check(&folder, &text), (0, expected, String::new()));
    assert_eq!(files(&folder), ["node.toml"]);
}

/// Whoever runs the check from a program has what it prints in a log.
#[test]
fn the_check_says_that_the_level_table_is_confirmed_and_not_by_whom() {
    let text = good();
    assert!(text.contains("confirmed_by = \"A. Person\""));
    let refused = set("[network]", "port", "port = 0");
    for (text, code) in [(text, 0), (refused, 1)] {
        let (ended, output, errors) = check(&Folder::new(), &text);
        assert_eq!(ended, code, "{errors}");
        assert!(
            !format!("{output}{errors}").contains("Person"),
            "{output}{errors}"
        );
        assert_eq!(
            output.contains("The level table is confirmed.\n"),
            code == 0
        );
    }
}

#[test]
fn a_table_that_nobody_confirmed_is_no_error_and_is_said_to_refuse_every_write() {
    let text = set("[level_table]", "confirmed_by", "");
    let text = set_in(&text, "[level_table]", "confirmed_at", "");
    let text = set_in(&text, "[level_table]", "confirmed", "confirmed = false");
    let (code, output, errors) = check(&Folder::new(), &text);
    assert_eq!((code, &*errors), (0, ""));
    let words = "NOT CONFIRMED. The node may start, and every write will be refused.";
    assert!(output.contains(words), "{output}");
}

/// A machine is often set to the zone of whoever set it up. The check prints the name of the zone alone, and nothing of the
/// zone data.
#[test]
fn the_check_lists_utc_for_a_site_that_names_no_time_zone_whatever_tz_says() {
    let folder = Folder::new();
    let text = set("[site]", "time_zone", "");
    fs::write(folder.at("node.toml"), in_folder(&folder, &text)).unwrap();
    let args = ["--check".as_ref(), "node.toml".as_ref()];
    let (code, output, errors) = node_with(&folder, &args, &[("TZ", "Asia/Tokyo".as_ref())]);
    assert_eq!((code, &*errors), (0, ""));
    let default = format!(
        "line {}, site.time_zone = \"Etc/UTC\"\n",
        line_of(&text, "[site]")
    );
    assert!(output.contains(&default), "{output}");
}

#[test]
fn a_refused_file_ends_with_1_and_every_finding_has_its_line_and_its_key() {
    let text = set("[network]", "port", "port = 0");
    let text = set_in(&text, "[api]", "address", "");
    let (port, api) = (line_of(&text, "port = 0"), line_of(&text, "[api]"));
    let expected = format!(
        "kelva-node: \"node.toml\" is refused.\n\
         line {port}, network.port: expected a whole number from 1 to 65535\n\
         line {api}, api.address: it is missing, and it has no default\n\
         2 findings\n\
         A check that needs a refused value has not run. Correct these and check again.\n"
    );
    assert_eq!(check(&Folder::new(), &text), (1, String::new(), expected));
}

/// The file has no mistake, so it is not "refused" as one with findings is.
#[test]
fn a_store_that_a_start_refuses_ends_the_check_with_1_and_the_advice_of_the_start() {
    let folder = Folder::new();
    let other = rusqlite::Connection::open(folder.at("node.db")).unwrap();
    other.execute_batch("CREATE TABLE recipe (x)").unwrap();
    drop(other);
    let before = fs::read(folder.at("node.db")).unwrap();
    let (code, output, errors) = check(&folder, &good());
    assert_eq!((code, &*output), (1, ""));
    let begins = "kelva-node: \"node.toml\" has no mistake, but a start with it would be refused.\n\
                  the store cannot be opened: ";
    assert!(errors.starts_with(begins), "{errors}");
    let advice = "Look first at `path` in `[store]` of the node file. ";
    assert!(errors.contains(advice), "{errors}");
    assert_eq!(fs::read(folder.at("node.db")).unwrap(), before);
    assert_eq!(files(&folder), ["node.db", "node.toml"]);
}

/// Another user could leave files beside the store that the node may not write to. Every machine has a file of root at this
/// path, and the check runs as somebody else.
#[test]
fn a_store_of_another_user_is_not_looked_into_and_no_file_is_left_beside_it() {
    let folder = Folder::new();
    let text = good().replace(STORE, "/etc/hosts");
    let text = set_in(&text, "[site]", "time_zone", "");
    let (code, output, errors) = check(&folder, &text);
    assert_eq!((code, &*errors), (0, ""));
    let begins = "\nThis check has not looked into the store \"/etc/hosts\": it belongs to user 0, and this is user ";
    assert!(output.contains(begins), "{output}");
    assert!(
        output.contains("; run the check as root. So it does not say"),
        "{output}"
    );
    let default = "site.time_zone = \"Etc/UTC\", unless the store has one\n";
    assert!(output.contains(default), "{output}");
    for end in ["-wal", "-shm", "-journal", ".lock"] {
        assert!(!Path::new(&format!("/etc/hosts{end}")).exists(), "{end}");
    }
}

/// None of them says that the start is refused, and none that it would change nothing.
#[test]
fn a_store_that_the_check_cannot_look_into_ends_it_with_0_and_the_reason() {
    let folder = Folder::new();
    for (closed, bytes) in [("closed.db", "text"), ("empty.db", "")] {
        fs::write(folder.at(closed), bytes).unwrap();
        let nobody = fs::Permissions::from_mode(0o000);
        fs::set_permissions(folder.at(closed), nobody).unwrap();
    }
    fs::create_dir(folder.at("folder.db")).unwrap();
    fs::create_dir(folder.at("closed")).unwrap();
    let nobody = fs::Permissions::from_mode(0o000);
    fs::set_permissions(folder.at("closed"), nobody).unwrap();
    symlink("log.db-wal", folder.at("log.db-wal")).unwrap();
    let not_looked = "This check has not looked into the store ";
    for (store, begins, why) in [
        ("closed.db", not_looked, "Permission denied"),
        ("empty.db", not_looked, "Permission denied"),
        ("folder.db", not_looked, "it is no file"),
        // Whether a store is there, or something in its log, nobody can say.
        ("closed/node.db", not_looked, "Permission denied"),
        ("log.db", not_looked, "symbolic links"),
        (
            "nowhere/node.db",
            "There is no store ",
            "no folder for it. A start does not make the folder",
        ),
        (
            "node.toml/node.db",
            "There is no store ",
            "no folder for it. A start does not make the folder",
        ),
    ] {
        let store = folder.at(store);
        let text = good().replace(STORE, store.to_str().unwrap());
        let (code, output, errors) = check(&folder, &text);
        assert_eq!((code, &*errors), (0, ""), "{store:?}");
        let last = output.lines().last().unwrap();
        assert!(last.starts_with(&format!("{begins}{store:?}")), "{output}");
        assert!(last.contains(why), "{output}");
        assert_eq!(
            files(&folder),
            [
                "closed",
                "closed.db",
                "empty.db",
                "folder.db",
                "log.db-wal",
                "node.toml"
            ]
        );
    }
}

#[test]
fn a_file_that_cannot_be_read_ends_with_2() {
    for path in [&b"none.toml"[..], b".", b"/dev/null", b"not\xFFutf8\n.toml"] {
        let args = ["--check".as_ref(), OsStr::from_bytes(path)];
        let (code, output, errors) = node(&Folder::new(), &args);
        assert_eq!((code, &*output), (2, ""));
        assert!(errors.starts_with("kelva-node: cannot read "), "{errors}");
        assert_eq!(errors.lines().count(), 1, "{errors}");
    }
}

#[test]
fn arguments_that_name_nothing_to_do_end_with_2_and_say_what_is_wrong() {
    let folder = Folder::new();
    fs::write(folder.at("node.toml"), good()).unwrap();
    for (args, expected) in [
        (&[][..], "`kelva-node --config <file>` runs a node"),
        (&["--check"], "`--check` needs the path"),
        (
            &["--check", "node.toml", "node.toml"],
            "`--check` takes one file",
        ),
        (&["--config"], "`--config` needs the path"),
        (
            &["--config", "node.toml", "node.toml"],
            "`--config` takes one file",
        ),
        (&["--config", "none.toml"], "cannot read \"none.toml\""),
        (&["node.toml"], "unknown arguments"),
        (&["--check=node.toml"], "unknown arguments"),
        (&["--version", "node.toml"], "unknown arguments"),
        (&["\u{1b}[2J"], "\\u{1b}[2J"),
    ] {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let (code, output, errors) = node(&folder, &args);
        assert_eq!((code, &*output), (2, ""));
        assert!(
            errors.contains(expected),
            "{expected:?} is not in: {errors}"
        );
    }
    assert_eq!(node(&folder, &[OsStr::from_bytes(b"\xFF")]).0, 2);
}

#[test]
fn help_and_version_print_on_stdout() {
    let version = format!("kelva-node {}\n", env!("CARGO_PKG_VERSION"));
    for arg in ["--version", "-V"] {
        let (code, output, _) = node(&Folder::new(), &[arg.as_ref()]);
        assert_eq!((code, output), (0, version.clone()));
    }
    for arg in ["--help", "-h"] {
        let (code, output, _) = node(&Folder::new(), &[arg.as_ref()]);
        assert_eq!(code, 0);
        assert!(output.contains("kelva-node --check <file>"), "{output}");
        assert!(output.contains("kelva-node --config <file>"), "{output}");
        assert!(
            output.contains("--check changes nothing that is stored"),
            "{output}"
        );
    }
}

/// The ports that the file names are sockets of this test, also that of the device. Nothing arrives at
/// any of them.
#[test]
fn the_check_makes_no_file_and_opens_no_port_and_sends_nothing_to_the_device() {
    let folder = Folder::new();
    let api = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let own = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let device = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let own_port = own.local_addr().unwrap().port();
    let text = good()
        .replace(
            "192.0.2.20:47808",
            &device.local_addr().unwrap().to_string(),
        )
        .replace("192.0.2.10", "127.0.0.1")
        .replace("192.0.2.255", "127.0.0.1")
        .replace("port = 47808", &format!("port = {own_port}"))
        .replace("127.0.0.1:8080", &api.local_addr().unwrap().to_string());
    let text = in_folder(&folder, &text);
    let (code, _, errors) = check(&folder, &text);
    assert_eq!((code, &*errors), (0, ""));

    assert_eq!(files(&folder), ["node.toml"]);
    assert_eq!(fs::read_to_string(folder.at("node.toml")).unwrap(), text);
    // The process has ended, so whatever it sent to this machine is here.
    for socket in [&own, &device] {
        socket.set_nonblocking(true).unwrap();
        let heard = socket.recv(&mut [0; 1500]);
        assert_eq!(heard.unwrap_err().kind(), ErrorKind::WouldBlock);
    }
    api.set_nonblocking(true).unwrap();
    assert_eq!(api.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
}
