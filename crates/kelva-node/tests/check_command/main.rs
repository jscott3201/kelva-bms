//! `kelva-node` as a process: what it prints, how it ends, and that the check touches nothing.
#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

#[path = "../configuration/fixture.rs"]
#[allow(dead_code, reason = "the other tests use the rest")]
mod fixture;

use std::ffi::OsStr;
use std::fs;
use std::net::{Ipv4Addr, TcpListener, UdpSocket};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};

use fixture::{good, line_of, set, set_in};

/// An empty folder that is gone when the test ends. The command runs in it.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("kelva-node-check-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // One that a killed test of an earlier process with this number left behind.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn node(&self, args: &[&OsStr]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_kelva-node"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap()
    }

    /// Checks a file with this text. Gives the exit code, the document and the text for a person.
    fn check(&self, text: &str) -> (i32, Value, String) {
        fs::write(self.0.join("node.toml"), text).unwrap();
        let output = self.node(&["--check".as_ref(), "node.toml".as_ref()]);
        let document = String::from_utf8(output.stdout).unwrap();
        assert_eq!(document.lines().count(), 1, "{document}");
        (
            output.status.code().unwrap(),
            serde_json::from_str(&document).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_good_file_ends_with_0_and_shows_the_defaults_and_the_values_in_force() {
    let text = good();
    let (code, document, words) = Folder::new().check(&text);
    assert_eq!(code, 0, "{words}");
    let line = line_of(&text, "# of status");
    assert_eq!(document["accepted"], true);
    assert_eq!(document["level_table_confirmed"], true);
    assert_eq!(document["level_table_rules_checked"], false);
    assert_eq!(document["same_names"], json!([]));
    assert_eq!(
        document["defaults"],
        json!([
            { "line": line, "key": "rule.inputs[1].device_fault", "value": "hold" },
            { "line": line, "key": "rule.inputs[1].out_of_service", "value": "pass" },
        ])
    );
    assert_eq!(document["in_force"]["poll_interval_seconds"], 5.0);
    assert_eq!(document["in_force"]["misses_before_offline"], 3);
    assert_eq!(document["in_force"]["rule_period_seconds"], 5);

    for expected in [
        "\"node.toml\" is accepted",
        "confirmed by \"A. Person\"",
        "Not checked yet: the rules of the level table",
        &format!("line {line}, rule.inputs[1].device_fault = \"hold\""),
        &format!("line {line}, rule.inputs[1].out_of_service = \"pass\""),
        "poll_interval_seconds = 5",
    ] {
        assert!(words.contains(expected), "{expected:?} is not in: {words}");
    }
}

#[test]
fn a_table_that_nobody_confirmed_is_no_error_and_is_said_to_refuse_every_write() {
    let text = set("[level_table]", "confirmed_by", "");
    let text = set_in(&text, "[level_table]", "confirmed_at", "");
    let text = set_in(&text, "[level_table]", "confirmed", "confirmed = false");
    let (code, document, words) = Folder::new().check(&text);
    assert_eq!(code, 0, "{words}");
    assert_eq!(document["accepted"], true);
    assert_eq!(document["level_table_confirmed"], false);
    assert!(words.contains("NOT CONFIRMED"), "{words}");
    assert!(words.contains("every write will be refused"), "{words}");
}

#[test]
fn a_name_that_is_there_twice_is_pointed_out() {
    let text = set("# mode", "name", "name = \"Supply fan status\" # again");
    let (code, document, words) = Folder::new().check(&text);
    let (line, first) = (
        line_of(&text, "# again"),
        line_of(&text, "Supply fan status"),
    );
    assert_eq!(code, 0);
    assert_eq!(
        document["same_names"],
        json!([{ "line": line, "key": "points[4].name", "first_line": first }])
    );
    assert!(
        words.contains(&format!("line {line}, points[4].name")),
        "{words}"
    );
}

#[test]
fn a_refused_file_ends_with_1_and_every_finding_has_its_line_and_its_key() {
    let text = set("[network]", "port", "port = 0");
    let text = set_in(&text, "[api]", "address", "");
    let (code, document, words) = Folder::new().check(&text);
    assert_eq!(code, 1);
    let (port, api) = (line_of(&text, "port = 0"), line_of(&text, "[api]"));
    let problem = "expected a whole number from 1 to 65535";
    let missing = "it is missing, and it has no default";
    assert_eq!(
        document,
        json!({
            "accepted": false,
            "findings": [
                {
                    "line": port, "key": "network.port", "pass": "schema",
                    "code": "out_of_range", "problem": problem,
                },
                {
                    "line": api, "key": "api.address", "pass": "schema",
                    "code": "missing", "problem": missing,
                },
            ],
            "more": 0,
        })
    );
    for expected in [
        "\"node.toml\" is refused".to_owned(),
        format!("line {port}, network.port: {problem}"),
        format!("line {api}, api.address: {missing}"),
        "2 findings".to_owned(),
    ] {
        assert!(words.contains(&expected), "{expected:?} is not in: {words}");
    }
}

#[test]
fn a_file_that_cannot_be_read_ends_with_2_and_prints_no_document() {
    let folder = Folder::new();
    for path in [&b"none.toml"[..], b".", b"/dev/null", b"not\xFFutf8\n.toml"] {
        let output = folder.node(&["--check".as_ref(), OsStr::from_bytes(path)]);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert_eq!(output.stdout, b"");
        let words = String::from_utf8(output.stderr).unwrap();
        assert!(words.starts_with("kelva-node: cannot check "), "{words}");
        assert_eq!(words.lines().count(), 1, "{words}");
    }
}

#[test]
fn the_node_says_that_it_cannot_run_yet_and_refuses_what_it_does_not_know() {
    let folder = Folder::new();
    fs::write(folder.0.join("node.toml"), good()).unwrap();
    for (args, expected) in [
        (
            &[][..],
            "cannot run a node yet; `kelva-node --check <file>`",
        ),
        (&["--check"], "`--check` needs the path"),
        (
            &["--check", "node.toml", "node.toml"],
            "`--check` takes one file",
        ),
        (&["node.toml"], "unknown arguments"),
        (&["--check=node.toml"], "unknown arguments"),
        (&["--version", "node.toml"], "unknown arguments"),
        (&["\u{1b}[2J"], "\\u{1b}[2J"),
    ] {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let output = folder.node(&args);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert_eq!(output.stdout, b"");
        let words = String::from_utf8(output.stderr).unwrap();
        assert!(words.contains(expected), "{expected:?} is not in: {words}");
    }
    let odd = folder.node(&[OsStr::from_bytes(b"\xFF")]);
    assert_eq!(odd.status.code(), Some(2));
}

#[test]
fn help_and_version_print_on_stdout() {
    let folder = Folder::new();
    let version = format!("kelva-node {}\n", env!("CARGO_PKG_VERSION"));
    for arg in ["--version", "-V"] {
        let output = folder.node(&[arg.as_ref()]);
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(output.stdout, version.as_bytes());
    }
    for arg in ["--help", "-h"] {
        let output = folder.node(&[arg.as_ref()]);
        assert_eq!(output.status.code(), Some(0));
        let words = String::from_utf8(output.stdout).unwrap();
        assert!(words.contains("kelva-node --check <file>"), "{words}");
    }
}

/// The ports that the file names are taken, so a node that opened them would fail or say so. The device is
/// a socket of this test, and hears nothing.
#[test]
fn the_check_makes_no_file_and_opens_no_port_and_sends_nothing_to_the_device() {
    let folder = Folder::new();
    let api = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let own = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let device = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let store = folder.0.join("node.db");
    let text = good()
        .replace(
            "192.0.2.20:47808",
            &device.local_addr().unwrap().to_string(),
        )
        .replace("192.0.2.10", "127.0.0.1")
        .replace("192.0.2.255", "127.0.0.1")
        .replace(
            "port = 47808",
            &format!("port = {}", own.local_addr().unwrap().port()),
        )
        .replace("127.0.0.1:8080", &api.local_addr().unwrap().to_string())
        .replace("/var/lib/kelva/node.db", store.to_str().unwrap());
    let (code, _, words) = folder.check(&text);
    assert_eq!(code, 0, "{words}");

    let files: Vec<_> = fs::read_dir(&folder.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(files, ["node.toml"]);
    assert_eq!(
        fs::read_to_string(folder.0.join("node.toml")).unwrap(),
        text
    );
    // The process has ended, so whatever it sent to this machine is here.
    for socket in [&own, &device] {
        socket.set_nonblocking(true).unwrap();
        let heard = socket.recv(&mut [0; 1500]);
        assert_eq!(heard.unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    }
    api.set_nonblocking(true).unwrap();
    let called = api.accept();
    assert_eq!(called.unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
}
