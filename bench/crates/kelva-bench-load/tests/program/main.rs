//! The program as a person or a script runs it: what it prints, what it leaves behind and how it ends.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

const PROGRAM: &str = env!("CARGO_BIN_EXE_kelva-bench-load");
/// Longer than anything here takes on a machine that is busy.
const LONG: Duration = Duration::from_secs(60);

/// An empty folder that goes with the test, and the list in it.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("{name}-{}", std::process::id());
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn list(&self) -> PathBuf {
        self.0.join("devices.json")
    }

    fn is_empty(&self) -> bool {
        fs::read_dir(&self.0).unwrap().next().is_none()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A program that runs, and what it says on standard error. It is killed when a test fails.
struct Program(Child, BufReader<ChildStderr>);

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Program {
    /// Starts it in a shell that runs `before` first, such as a limit, and then becomes the program.
    fn start(before: &str, arguments: &str, list: &Path) -> Self {
        let line = format!("{before} exec \"$0\" {arguments} --list \"$1\"");
        let mut child = Command::new("sh")
            .args(["-c", &line, PROGRAM])
            .arg(list)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let errors = BufReader::new(child.stderr.take().unwrap());
        Self(child, errors)
    }

    /// Waits until it says a line with `words`.
    fn says(&mut self, words: &str) {
        let mut line = String::new();
        while !line.contains(words) {
            line.clear();
            let read = self.1.read_line(&mut line).unwrap();
            assert!(read > 0, "it ended without {words:?}");
        }
    }

    fn signal(&self, name: &str) {
        let id = self.0.id().to_string();
        let sent = Command::new("kill").args(["-s", name, &id]).status();
        assert!(sent.unwrap().success());
    }

    fn has_ended(&mut self) -> bool {
        self.0.try_wait().unwrap().is_some()
    }

    /// Waits for its end: the exit code, what it printed, and what it said since it was last listened to.
    fn ends(mut self) -> (Option<i32>, String, String) {
        let begin = Instant::now();
        while !self.has_ended() {
            assert!(begin.elapsed() < LONG, "it does not end");
            std::thread::sleep(Duration::from_millis(5));
        }
        let (mut printed, mut said) = (String::new(), String::new());
        let output = self.0.stdout.as_mut().unwrap();
        output.read_to_string(&mut printed).unwrap();
        self.1.read_to_string(&mut said).unwrap();
        (self.0.wait().unwrap().code(), printed, said)
    }
}

/// The report, which has to be complete: every class with all that was due.
fn report(printed: &str) -> Value {
    let report: Value = serde_json::from_str(printed).unwrap();
    let classes = report["classes"].as_array().unwrap();
    assert_eq!(classes.len(), 5);
    assert!(
        classes
            .iter()
            .all(|it| it["due"].is_u64() && it["due"] == it["made"])
    );
    report
}

const READY: &str = "every device answers";

#[test]
fn a_run_lists_every_device_while_it_goes_on_and_ends_by_itself_with_a_report() {
    let folder = Folder::new("length");
    let mut program = Program::start("", "edge --seconds 1 --seed 7", &folder.list());
    program.says("100 devices for edge, seed 7");
    program.says(READY);
    let list: Value = serde_json::from_slice(&fs::read(folder.list()).unwrap()).unwrap();
    let devices = list["devices"].as_array().unwrap();
    let instances: Vec<_> = devices.iter().map(|it| it["instance"].as_u64()).collect();
    assert_eq!(instances, (10_001..=10_100).map(Some).collect::<Vec<_>>());
    let ports: HashSet<_> = devices.iter().map(|it| it["port"].as_u64()).collect();
    assert_eq!(ports.len(), 100);
    assert!(devices.iter().all(|it| it["address"] == "127.0.0.1"));

    let (code, printed, said) = program.ends();
    assert_eq!((code, said.as_str()), (Some(0), ""));
    let report = report(&printed);
    assert_eq!(
        (&report["devices"], &report["seconds"]),
        (&100.into(), &1.0.into())
    );
    assert!(folder.is_empty());
}

#[test]
fn a_signal_ends_a_run_with_a_report_and_more_of_them_do_not_cut_it_off() {
    for name in ["INT", "TERM"] {
        let folder = Folder::new(name);
        let mut program = Program::start("", "edge", &folder.list());
        program.says(READY);
        // Again and again until the program is gone, so also while it stops the devices and prints the report.
        let begin = Instant::now();
        while !program.has_ended() {
            assert!(begin.elapsed() < LONG, "{name} does not end it");
            program.signal(name);
        }
        let (code, printed, said) = program.ends();
        assert_eq!((code, said.as_str()), (Some(0), ""), "{name}");
        report(&printed);
        assert!(folder.is_empty(), "{name}");
    }
}

#[test]
fn a_signal_while_the_devices_start_ends_the_program_without_a_report_or_a_list() {
    let folder = Folder::new("early");
    let mut program = Program::start("", "server", &folder.list());
    program.says("2000 devices for server");
    program.signal("TERM");
    let (code, printed, said) = program.ends();
    assert_eq!((code, printed.as_str()), (Some(1), ""));
    assert!(
        said.contains("told to stop before every device had answered"),
        "{said}"
    );
    assert!(folder.is_empty());
}

#[test]
fn the_limit_on_open_files_is_raised_as_far_as_it_goes_and_then_the_number_is_named() {
    let folder = Folder::new("files");
    let arguments = "edge --seconds 1";
    let too_low = Program::start("ulimit -n 100;", arguments, &folder.list());
    let (code, printed, said) = too_low.ends();
    assert_eq!((code, printed.as_str()), (Some(1), ""));
    assert!(said.contains("need 264 open files"), "{said}");
    assert!(said.contains("allows this process 100"), "{said}");
    assert!(folder.is_empty());

    let raised = Program::start("ulimit -Sn 100;", arguments, &folder.list());
    let (code, printed, said) = raised.ends();
    assert_eq!(code, Some(0), "{said}");
    report(&printed);
}

#[test]
fn what_cannot_run_is_refused_before_a_device_starts() {
    let folder = Folder::new("refused");
    let mix = folder.0.join("mix.json");
    fs::write(&mix, "{\n\"classes\": []\n}").unwrap();
    let (mix, missing) = (mix.display(), folder.0.join("missing"));
    for (arguments, list, why) in [
        ("office", folder.list(), "\"office\" is no design load"),
        (
            "edge --mix missing.json",
            folder.list(),
            "the mix cannot be read: ",
        ),
        (
            &format!("edge --mix '{mix}'"),
            folder.list(),
            "the mix: line 2: \"classes\" has to be",
        ),
        (
            "edge",
            missing.join("devices.json"),
            "the list for readers: ",
        ),
    ] {
        let (code, printed, said) = Program::start("", arguments, &list).ends();
        assert_eq!((code, printed.as_str()), (Some(2), ""), "{arguments}");
        assert!(
            said.starts_with(&format!("kelva-bench-load: {why}")),
            "{said}"
        );
        assert_eq!(said.lines().count(), 1, "{said}");
        assert!(!folder.list().exists());
    }
    let (code, printed, _) = Program::start("", "--help", &folder.list()).ends();
    assert_eq!(code, Some(0));
    assert!(printed.starts_with("Usage: kelva-bench-load <edge|industrial-pc|server>"));
}
