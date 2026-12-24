//! `kelva-node` as a process: what it prints, how it ends, and that the check touches nothing.

use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, TcpListener, UdpSocket};
use std::os::unix::ffi::OsStrExt;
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

fn check(folder: &Folder, text: &str) -> (i32, String, String) {
    fs::write(folder.at("node.toml"), text).unwrap();
    node(folder, &["--check".as_ref(), "node.toml".as_ref()])
}

#[test]
fn a_good_file_ends_with_0_and_shows_each_default_and_what_is_fixed() {
    let text = good();
    let line = line_of(&text, "# of status");
    let expected = format!(
        "\"node.toml\" is accepted.\n\
         The level table is confirmed.\n\
         Defaults applied, because the file does not set them:\n  \
         line {line}, rule.inputs[1].device_fault = \"hold\"\n  \
         line {line}, rule.inputs[1].out_of_service = \"pass\"\n\
         Fixed in this build: the node asks for every point each 5 s, an answer may take 3 s, and the \
         rule runs each 5 s.\n"
    );
    assert_eq!(check(&Folder::new(), &text), (0, expected, String::new()));
}

/// A service runs the check before each start, and what it prints is in the system journal then.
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
    fs::write(folder.at("node.toml"), &text).unwrap();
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
        .replace("127.0.0.1:8080", &api.local_addr().unwrap().to_string())
        .replace(
            "/var/lib/kelva/node.db",
            folder.at("node.db").to_str().unwrap(),
        );
    let (code, _, errors) = check(&folder, &text);
    assert_eq!((code, &*errors), (0, ""));

    let files = fs::read_dir(&folder.0).unwrap();
    let files: Vec<_> = files.map(|entry| entry.unwrap().file_name()).collect();
    assert_eq!(files, ["node.toml"]);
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
