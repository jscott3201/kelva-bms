//! The program that runs the device outside a test, as a person runs it for the guide: over UDP on
//! loopback, in real time. Every wait is for something the program says or does, and has a bound.
//! How the program ends is in [`ending`].

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::thread;
use std::time::Duration;

use bacnet_client::client::BACnetClient;
use bacnet_transport::bip::BipTransport;
use bacnet_transport::bvll::encode_bip_mac;
use bacnet_types::enums::{ObjectType, PropertyIdentifier};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_bench_device::{ACTIVE, INACTIVE, Point};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{interval, timeout};

use crate::support::{Client, REQUEST_TIMEOUT, client_config};

mod ending;

/// How long anything here may take: a start, a command, a read, a stop.
const LONG: Duration = Duration::from_secs(20);

/// The program, as cargo built it for these tests.
const PROGRAM: &str = env!("CARGO_BIN_EXE_kelva-bench-device");

/// A running program, what it prints, and a way to type into it.
struct Program {
    /// `None` once it was waited for.
    child: Option<Child>,
    id: u32,
    input: Option<ChildStdin>,
    output: mpsc::UnboundedReceiver<String>,
    errors: mpsc::UnboundedReceiver<String>,
}

impl Drop for Program {
    /// A test that fails leaves no program behind.
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// The lines of `stream`, read on a thread of their own until it ends.
fn lines_of(stream: impl Read + Send + 'static) -> mpsc::UnboundedReceiver<String> {
    let (lines, receiver) = mpsc::unbounded_channel();
    thread::spawn(move || {
        for line in BufReader::new(stream).lines() {
            let Ok(line) = line else { return };
            if lines.send(line).is_err() {
                return;
            }
        }
    });
    receiver
}

/// Waits for the first line of `lines` that contains `words`, and returns it.
async fn line_with(lines: &mut mpsc::UnboundedReceiver<String>, words: &str) -> String {
    let found = async {
        while let Some(line) = lines.recv().await {
            if line.contains(words) {
                return Some(line);
            }
        }
        None
    };
    match timeout(LONG, found).await {
        Ok(Some(line)) => line,
        Ok(None) => panic!("the program ended its output without {words:?}"),
        Err(_) => panic!("the program did not print {words:?} within {LONG:?}"),
    }
}

impl Program {
    fn spawn(arguments: &[&str], input: Stdio) -> Child {
        Command::new(PROGRAM)
            .args(arguments)
            .stdin(input)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }

    fn of(mut child: Child, output: mpsc::UnboundedReceiver<String>) -> Self {
        Self {
            id: child.id(),
            input: child.stdin.take(),
            output,
            errors: lines_of(child.stderr.take().unwrap()),
            child: Some(child),
        }
    }

    fn start(arguments: &[&str], input: Stdio) -> Self {
        let mut child = Self::spawn(arguments, input);
        let output = lines_of(child.stdout.take().unwrap());
        Self::of(child, output)
    }

    /// Starts the program, reads its standard output as far as the address of the device, and no
    /// further. Returns the address, and the rest of the output: its pipe stays open, unread,
    /// until the test drops it.
    async fn start_and_stop_reading(arguments: &[&str]) -> (Self, SocketAddrV4, Unread) {
        let mut child = Self::spawn(arguments, Stdio::piped());
        let output = BufReader::new(child.stdout.take().unwrap());
        let (found, address) = oneshot::channel();
        thread::spawn(move || {
            let mut output = output;
            let mut line = String::new();
            while output.read_line(&mut line).is_ok_and(|read| read > 0) {
                if let Some(address) = line.strip_prefix("address ") {
                    let address = address.trim().parse::<SocketAddrV4>();
                    let _ = found.send(address.map(|address| (address, output)));
                    return;
                }
                line.clear();
            }
        });
        let (_, nothing) = mpsc::unbounded_channel();
        let program = Self::of(child, nothing);
        let found = timeout(LONG, address).await;
        let Ok(Ok(Ok((address, output)))) = found else {
            panic!("the program did not print its address within {LONG:?}");
        };
        (program, address, output)
    }

    /// Waits until the program prints a line with `words` on standard output.
    async fn says(&mut self, words: &str) -> String {
        line_with(&mut self.output, words).await
    }

    /// Waits until the program prints a line with `words` on standard error.
    async fn complains(&mut self, words: &str) -> String {
        line_with(&mut self.errors, words).await
    }

    /// Types one line, as a person does.
    fn types(&mut self, line: &str) {
        let input = self
            .input
            .as_mut()
            .expect("the program reads standard input");
        writeln!(input, "{line}").unwrap();
        input.flush().unwrap();
    }

    /// Sends the signal `name`, such as `TERM`, and says whether it went.
    fn try_signal(&self, name: &str) -> bool {
        // The shell's own kill, which every system with a shell has.
        let sent = Command::new("sh")
            .arg("-c")
            .arg(format!("kill -{name} {}", self.id))
            .stderr(Stdio::null())
            .status();
        sent.is_ok_and(|status| status.success())
    }

    /// Sends the signal `name`, such as `TERM`, to a program that runs.
    fn signal(&self, name: &str) {
        assert!(self.try_signal(name), "kill -{name} failed");
    }

    /// Waits until the program ends, and returns how.
    async fn end(&mut self) -> ExitStatus {
        self.end_while_signalling(None).await
    }

    /// Waits until the program ends, and sends it the signal `name`, if any, each tenth of a second
    /// until then.
    async fn end_while_signalling(&mut self, name: Option<&str>) -> ExitStatus {
        let mut child = self
            .child
            .take()
            .expect("the program was not waited for yet");
        let (ended, mut end) = oneshot::channel();
        thread::spawn(move || {
            let status = child.wait();
            let _ = ended.send((child, status));
        });
        let mut every = interval(Duration::from_millis(100));
        let ends = async {
            loop {
                tokio::select! {
                    ended = &mut end => return ended,
                    _ = every.tick(), if name.is_some() => {
                        if let Some(name) = name {
                            // It may have ended since the last look, so a failed kill is no fault.
                            self.try_signal(name);
                        }
                    }
                }
            }
        };
        match timeout(LONG, ends).await {
            Ok(Ok((_, status))) => status.unwrap(),
            _ => {
                self.try_signal("KILL");
                panic!("the program did not end within {LONG:?}");
            }
        }
    }

    /// Every line the program printed on standard error until it ended.
    async fn every_complaint(&mut self) -> Vec<String> {
        let mut errors = Vec::new();
        while let Some(line) = self.errors.recv().await {
            errors.push(line);
        }
        errors
    }

    /// Runs the program to its end and returns its exit code, standard output and standard error.
    async fn run(arguments: &[&str]) -> (Option<i32>, Vec<String>, Vec<String>) {
        let mut program = Self::start(arguments, Stdio::null());
        let code = program.end().await.code();
        let mut output = Vec::new();
        while let Some(line) = program.output.recv().await {
            output.push(line);
        }
        (code, output, program.every_complaint().await)
    }
}

/// The rest of a program's standard output, unread.
type Unread = BufReader<ChildStdout>;

/// The address the program says the device runs on.
async fn address_of(program: &mut Program) -> SocketAddrV4 {
    let line = program.says("address ").await;
    let address = line.trim_start_matches("address").trim();
    address
        .parse()
        .unwrap_or_else(|_| panic!("no address in {line:?}"))
}

async fn client_of(address: SocketAddrV4) -> Client<BipTransport> {
    let loopback = Ipv4Addr::LOCALHOST;
    let transport = BipTransport::new(loopback, 0, loopback);
    let config = client_config(REQUEST_TIMEOUT);
    Client {
        bacnet: BACnetClient::start(config, transport).await.unwrap(),
        device_mac: encode_bip_mac(address.ip().octets(), address.port()).to_vec(),
    }
}

/// Reads the fan status until it is `expected`, for as long as the controller may take to follow.
async fn status_becomes(client: &Client<BipTransport>, expected: PropertyValue) {
    let follows = async { while client.read(Point::SupplyFanStatus).await.unwrap() != expected {} };
    let followed = timeout(LONG, follows).await;
    assert!(followed.is_ok(), "the fan status is not {expected:?}");
}

#[tokio::test]
async fn the_program_serves_the_device_on_loopback_and_fails_the_fan_until_it_is_told_to_stop() {
    let mut program = Program::start(&["--port", "0", "--instance", "4321"], Stdio::piped());
    let address = address_of(&mut program).await;
    assert_eq!(*address.ip(), Ipv4Addr::LOCALHOST);
    assert_ne!(address.port(), 0);
    assert!(program.says("instance").await.ends_with(" 4321"));

    let client = client_of(address).await;
    let device = ObjectIdentifier::new(ObjectType::DEVICE, 4321).unwrap();
    let name = client
        .read_all(device, PropertyIdentifier::OBJECT_NAME)
        .await;
    assert_eq!(
        name.unwrap().len(),
        1,
        "the device answers as instance 4321"
    );
    let temperature = client.read(Point::SupplyAirTemperature).await.unwrap();
    assert_eq!(temperature, PropertyValue::Real(13.0));
    client
        .write(Point::SupplyFanCommand, 8, ACTIVE)
        .await
        .unwrap();
    status_becomes(&client, ACTIVE).await;

    program.types("fail");
    program.says("The fan status is held off").await;
    // The device holds the status off before the program says so.
    assert_eq!(client.read(Point::SupplyFanStatus).await.unwrap(), INACTIVE);
    program.types("show");
    let shown = program.says("Supply fan command").await;
    assert!(shown.ends_with("slots in use: 8 active"), "{shown}");
    assert!(
        program
            .says("Supply fan status")
            .await
            .ends_with("held off")
    );

    program.types("jump");
    program.complains("\"jump\" is not a command").await;
    program.types("recover");
    program.says("follows the fan command again").await;
    assert_eq!(client.read(Point::SupplyFanStatus).await.unwrap(), ACTIVE);

    program.types("stop");
    program.says("The simulated device has stopped.").await;
    assert_eq!(program.end().await.code(), Some(0));
    // A stopped device has let go of its port.
    UdpSocket::bind(address).unwrap();
}

/// A terminal that went away must not take the device with it: what it prints is lost, the
/// program says so once on standard error, and the commands still work.
#[tokio::test]
async fn a_closed_standard_output_does_not_stop_the_device() {
    let (mut program, address, unread) = Program::start_and_stop_reading(&["--port", "0"]).await;
    drop(unread);
    let client = client_of(address).await;
    client
        .write(Point::SupplyFanCommand, 8, ACTIVE)
        .await
        .unwrap();
    status_becomes(&client, ACTIVE).await;

    for _ in 0..3 {
        program.types("show");
    }
    program.types("fail");
    status_becomes(&client, INACTIVE).await;
    program.types("stop");
    assert_eq!(program.end().await.code(), Some(0));
    let errors = program.every_complaint().await;
    let [complaint] = errors.as_slice() else {
        panic!("one complaint, not {errors:?}");
    };
    let failed = "kelva-bench-device: standard output cannot be written, so what the program says \
                  there is lost: ";
    assert!(complaint.starts_with(failed), "{complaint}");
}

#[tokio::test]
async fn a_wrong_command_line_starts_nothing_and_says_why() {
    let cases: [&[&str]; 5] = [
        &["--port", "70000"],
        &["--instance", "4194303"],
        &["--address", "192.0.2.20:47808"],
        &["--port"],
        &["serve"],
    ];
    for arguments in cases {
        let (code, output, errors) = Program::run(arguments).await;
        assert_eq!(code, Some(2), "{arguments:?}");
        assert_eq!(output, Vec::<String>::new(), "{arguments:?}");
        let [error] = errors.as_slice() else {
            panic!("one line of error for {arguments:?}, not {errors:?}");
        };
        assert!(error.starts_with("kelva-bench-device: "), "{error}");
        assert!(error.ends_with("See kelva-bench-device --help."), "{error}");
    }
}

#[tokio::test]
async fn help_lists_the_options_and_the_commands_and_starts_nothing() {
    let (code, output, errors) = Program::run(&["--help"]).await;
    assert_eq!(code, Some(0));
    assert_eq!(errors, Vec::<String>::new());
    let output = output.join("\n");
    for words in [
        "--port <port>",
        "--instance <instance>",
        "  fail ",
        "  recover ",
        "  stop ",
    ] {
        assert!(output.contains(words), "no {words:?} in {output}");
    }
}
