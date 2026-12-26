//! The program as a person or a script runs it: what it prints, what it leaves behind and how it ends.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::UdpSocket;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use serde_json::{Value, json};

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
struct Program(Child, BufReader<UnixStream>);

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Program {
    /// Starts it in a shell that runs `before` first, such as a limit, and then becomes the program.
    fn start(before: &str, arguments: &str, list: &Path) -> Self {
        Self::start_heard(UnixStream::pair().unwrap(), before, arguments, list)
    }

    /// Starts it with a standard error that is full. So it stops at the first word that it wants to say, and goes on
    /// when somebody listens.
    fn start_unheard(arguments: &str, list: &Path) -> Self {
        let (ours, mut errors) = UnixStream::pair().unwrap();
        errors.set_nonblocking(true).unwrap();
        for piece in [1024, 1] {
            let full = loop {
                if let Err(error) = errors.write_all(&vec![b'.'; piece]) {
                    break error;
                }
            };
            assert_eq!(full.kind(), ErrorKind::WouldBlock);
        }
        errors.set_nonblocking(false).unwrap();
        Self::start_heard((ours, errors), "", arguments, list)
    }

    fn start_heard(
        (ours, errors): (UnixStream, UnixStream),
        before: &str,
        arguments: &str,
        list: &Path,
    ) -> Self {
        let line = format!("{before} exec \"$0\" {arguments} --list \"$1\"");
        let child = Command::new("sh")
            .args(["-c", &line, PROGRAM])
            .arg(list)
            .stdout(Stdio::piped())
            .stderr(OwnedFd::from(errors))
            .spawn()
            .unwrap();
        Self(child, BufReader::new(ours))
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

    fn signal(&self, signal: Signal) {
        kill(Pid::from_raw(self.0.id() as i32), signal).unwrap();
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
fn a_run_ends_by_itself_with_a_report_and_takes_its_list_away() {
    let folder = Folder::new("length");
    let mut program = Program::start("", "edge --seconds 1 --seed 7", &folder.list());
    program.says("100 devices for edge, seed 7");
    program.says(READY);
    let (code, printed, said) = program.ends();
    assert_eq!((code, said.as_str()), (Some(0), ""));
    let report = report(&printed);
    assert_eq!(
        (&report["devices"], &report["seconds"]),
        (&100.into(), &1.0.into())
    );
    assert_eq!(report.get("reader"), None, "nobody asked for a check");
    let classes = report["classes"].as_array().unwrap();
    assert!(
        classes
            .iter()
            .all(|it| it["holds"] == true && it.get("seen").is_none())
    );
    assert!(folder.is_empty());
}

#[test]
fn a_checked_run_without_a_mistake_ends_as_any_other_and_its_report_has_the_reader() {
    let folder = Folder::new("checked");
    let mut program = Program::start("", "edge --seconds 1 --seed 7 --check", &folder.list());
    program.says(READY);
    let (code, printed, said) = program.ends();
    assert_eq!((code, said.as_str()), (Some(0), ""));
    let report = report(&printed);
    assert!(report["reader"]["cpu_seconds"].as_f64().unwrap() > 0.0);
    let classes = report["classes"].as_array().unwrap();
    assert!(classes.iter().all(|it| it["seen"].is_u64()));
}

/// Sends a WriteProperty of a device's first temperature, and waits for the answer. `value` is encoded.
fn write(port: u64, property: u8, value: &[u8]) {
    let mut request = vec![1, 4, 0, 5, 1, 15, 0x0C, 0, 0, 0, 1, 0x19, property, 0x3E];
    request.extend(value);
    request.push(0x3F);
    let mut frame = vec![0x81, 0x0A, 0, request.len() as u8 + 4];
    frame.extend(request);
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.set_read_timeout(Some(LONG)).unwrap();
    socket.send_to(&frame, ("127.0.0.1", port as u16)).unwrap();
    let mut answer = [0; 64];
    let length = socket.recv(&mut answer).unwrap();
    assert_eq!(answer[6..length], [0x20, 1, 15], "a SimpleACK");
}

/// Somebody takes a point out of service and gives it a value of his own. No change is due for it, so the generator
/// itself does not notice.
#[test]
fn a_value_that_is_not_the_plan_s_ends_a_checked_run_with_its_report_the_device_and_the_exit_code_1()
 {
    let folder = Folder::new("wrong-value");
    let mut mix: Value = serde_json::from_str(include_str!("../../mix.json")).unwrap();
    for class in mix["classes"].as_array_mut().unwrap() {
        class["change_every_seconds"] = json!(86_400);
    }
    let file = folder.0.join("mix.json");
    fs::write(&file, mix.to_string()).unwrap();
    for (check, code) in [("--check", 1), ("", 0)] {
        let arguments = format!(
            "edge --seconds 2 --seed 7 --mix '{}' {check}",
            file.display()
        );
        let mut program = Program::start("", &arguments, &folder.list());
        program.says(READY);
        let list: Value = serde_json::from_slice(&fs::read(folder.list()).unwrap()).unwrap();
        let port = list["devices"][99]["port"].as_u64().unwrap();
        // Out_Of_Service is TRUE, and Present_Value is 99.0.
        write(port, 81, &[0x11]);
        write(port, 85, &[0x44, 0x42, 0xC6, 0, 0]);
        let (ended, printed, said) = program.ends();
        assert_eq!(ended, Some(code), "{said}");
        report(&printed);
        let expected =
            format!("kelva-bench-load: device 10100 at 127.0.0.1:{port} ANALOG_INPUT,1: ");
        let is_told = said.starts_with(&expected) && said.contains(" the reader got Real(99.0), ");
        assert_eq!(
            (is_told, said.lines().count()),
            (code == 1, code as usize),
            "{said}"
        );
    }
}

#[test]
fn a_run_lists_every_device_until_a_signal_ends_it_with_a_report_and_more_do_not_cut_it_off() {
    for signal in [Signal::SIGINT, Signal::SIGTERM] {
        let folder = Folder::new(signal.as_str());
        let mut program = Program::start("", "edge", &folder.list());
        program.says(READY);
        let list: Value = serde_json::from_slice(&fs::read(folder.list()).unwrap()).unwrap();
        let devices = list["devices"].as_array().unwrap();
        let instances: Vec<_> = devices.iter().map(|it| it["instance"].as_u64()).collect();
        assert_eq!(instances, (10_001..=10_100).map(Some).collect::<Vec<_>>());
        let ports: HashSet<_> = devices.iter().map(|it| it["port"].as_u64()).collect();
        assert_eq!(ports.len(), 100);
        assert!(devices.iter().all(|it| it["address"] == "127.0.0.1"));

        // Again and again until the program is gone, so also while it stops the devices and prints the report.
        let begin = Instant::now();
        while !program.has_ended() {
            assert!(begin.elapsed() < LONG, "{signal} does not end it");
            program.signal(signal);
            std::thread::sleep(Duration::from_millis(1));
        }
        let (code, printed, said) = program.ends();
        assert_eq!((code, said.as_str()), (Some(0), ""), "{signal}");
        report(&printed);
        assert!(folder.is_empty(), "{signal}");
    }
}

/// The signal comes as soon as there is a file to leave behind. The program cannot start its devices meanwhile, however
/// late the signal is.
#[test]
fn a_signal_right_after_the_list_was_begun_ends_the_program_without_a_report_or_a_file() {
    for signal in [Signal::SIGINT, Signal::SIGTERM] {
        let folder = Folder::new(&format!("early-{signal}"));
        let mut program = Program::start_unheard("server", &folder.list());
        let begin = Instant::now();
        while folder.is_empty() {
            assert!(begin.elapsed() < LONG, "it begins no list");
        }
        program.signal(signal);
        program.says("2000 devices for server");
        let (code, printed, said) = program.ends();
        assert_eq!((code, printed.as_str()), (Some(1), ""), "{signal}");
        let why = "kelva-bench-load: told to stop before every device had answered\n";
        assert_eq!(said, why, "{signal}");
        assert!(folder.is_empty(), "{signal}");
    }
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
