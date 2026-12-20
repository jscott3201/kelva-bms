//! `kelva-bench-device`: runs the simulated BACnet device outside a test, so that a person can run the
//! node against it by hand (the guide page "Run the node against the simulated device").
//!
//! It serves [`SimulatedDevice::start_on_loopback_udp_port`] on 127.0.0.1 and a port the person
//! picks, prints where it runs and its points, and takes one command per line of standard input
//! ([`commands`]). Ctrl+C, SIGTERM or the command `stop` stop the device and end the program.
//! The end of standard input does not: the device then runs until a signal.
//!
//! It is a bench tool and never part of the node. Nothing beyond this machine can reach it.

use std::io::{self, Write};
use std::net::SocketAddrV4;
use std::process::ExitCode;
use std::thread;

use kelva_bench_device::{DeviceError, DeviceOptions, SimulatedDevice};
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::sync::mpsc;

mod arguments;
mod commands;
mod echo;
mod points;

use arguments::{Asked, Settings};
use commands::{Command, Line};

/// The program ran and stopped as asked.
const STOPPED: u8 = 0;
/// The device did not start, or failed while it ran.
const FAILED: u8 = 1;
/// The command line was wrong.
const WRONG_COMMAND_LINE: u8 = 2;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match arguments::parse(std::env::args_os().skip(1)) {
        Ok(Asked::Run(settings)) => ExitCode::from(run(settings).await),
        Ok(Asked::Help) => {
            say(arguments::USAGE);
            say("\n");
            say(commands::COMMANDS);
            ExitCode::from(STOPPED)
        }
        Err(refused) => {
            complain(&format!("{refused}. See kelva-bench-device --help."));
            ExitCode::from(WRONG_COMMAND_LINE)
        }
    }
}

/// Runs the device until it is told to stop, and returns the exit code.
async fn run(settings: Settings) -> u8 {
    // Caught before the device starts, so that a signal never ends the program without a stop.
    let mut signals = match Signals::catch() {
        Ok(signals) => signals,
        Err(error) => {
            complain(&format!(
                "the device does not start: no signal can be caught: {error}"
            ));
            return FAILED;
        }
    };
    let options = DeviceOptions {
        instance: settings.instance,
        clock: None,
    };
    let device = match SimulatedDevice::start_on_loopback_udp_port(options, settings.port).await {
        Ok(device) => device,
        Err(error) => {
            complain(&format!("the device does not start: {error}"));
            return FAILED;
        }
    };
    let mut held = false;
    let outcome = match device.udp_address() {
        Some(address) => serve(&device, address, settings.instance, &mut signals, &mut held).await,
        None => Err(DeviceError::Stopped),
    };
    if let Err(error) = &outcome {
        complain(&format!("the device fails: {error}"));
    }
    say("Stopping the simulated device.\n");
    match (device.stop().await, outcome) {
        (Ok(()), Ok(())) => {
            say("The simulated device has stopped.\n");
            STOPPED
        }
        (Err(error), _) => {
            complain(&format!("the device did not stop cleanly: {error}"));
            FAILED
        }
        (Ok(()), Err(_)) => FAILED,
    }
}

/// Prints where the device runs, then carries out commands until a signal or `stop`.
///
/// # Errors
///
/// [`DeviceError::Stopped`] when the device ends without being told to, and the first read the
/// device refuses while the program prints its points at the start.
async fn serve(
    device: &SimulatedDevice,
    address: SocketAddrV4,
    instance: u32,
    signals: &mut Signals,
    held: &mut bool,
) -> Result<(), DeviceError> {
    let rows = points::rows(device).await?;
    say(&points::started(address, instance, &rows, *held));
    say("\n");
    say(commands::COMMANDS);
    let mut lines = read_standard_input();
    loop {
        let line = tokio::select! {
            () = signals.next() => return Ok(()),
            line = lines.recv() => line,
        };
        let Some(line) = line else {
            say("Standard input has ended. The device runs until Ctrl+C or SIGTERM.\n");
            signals.next().await;
            return Ok(());
        };
        match line {
            Ok(None) => {}
            Ok(Some(Command::Stop)) => return Ok(()),
            Ok(Some(command)) => carry_out(command, device, held).await?,
            Err(refused) => complain(&format!("{refused}.")),
        }
    }
}

/// Carries out one command and says what came of it.
///
/// # Errors
///
/// [`DeviceError::Stopped`] when the device no longer runs. A read that the device refuses for `show`
/// is printed, and the device runs on.
async fn carry_out(
    command: Command,
    device: &SimulatedDevice,
    held: &mut bool,
) -> Result<(), DeviceError> {
    match command {
        Command::Fail => {
            device.hold_fan_status_off().await?;
            *held = true;
            say("The fan status is held off: the fan does not prove, whatever its command.\n");
        }
        Command::Recover => {
            device.release_fan_status().await?;
            *held = false;
            say("The fan status follows the fan command again.\n");
        }
        Command::Show => match points::rows(device).await {
            Ok(rows) => say(&points::table(&rows, *held)),
            Err(DeviceError::Stopped) => return Err(DeviceError::Stopped),
            Err(error) => complain(&format!("the points cannot be read: {error}")),
        },
        Command::Help => say(commands::COMMANDS),
        Command::Stop => {}
    }
    Ok(())
}

/// The lines of standard input, taken as commands, from a thread of their own. A read of standard
/// input cannot be cancelled, so it must not hold up the end of the program. The channel closes at
/// the end of the input, or when it cannot be read.
fn read_standard_input() -> mpsc::Receiver<Line> {
    let (lines, receiver) = mpsc::channel(4);
    let reader = move || {
        let mut input = io::stdin().lock();
        loop {
            match commands::next_line(&mut input) {
                Ok(Some(line)) => {
                    if lines.blocking_send(line).is_err() {
                        return;
                    }
                }
                Ok(None) => return,
                Err(error) => {
                    complain(&format!("standard input cannot be read: {error}"));
                    return;
                }
            }
        }
    };
    let started = thread::Builder::new()
        .name("standard input".to_owned())
        .spawn(reader);
    if let Err(error) = started {
        complain(&format!("commands cannot be read: {error}"));
    }
    receiver
}

/// The signals that stop the device: Ctrl+C and SIGTERM.
struct Signals {
    interrupt: Signal,
    terminate: Signal,
}

impl Signals {
    fn catch() -> io::Result<Self> {
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
        })
    }

    /// Waits for the next of them.
    async fn next(&mut self) {
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.terminate.recv() => {}
        }
    }
}

/// Prints `text` on standard output. A closed output loses it, and never ends the device.
fn say(text: &str) {
    let mut output = io::stdout().lock();
    let _ = output.write_all(text.as_bytes());
    let _ = output.flush();
}

/// Prints `text` and a line feed on standard error, for a refusal or a failure.
fn complain(text: &str) {
    let mut output = io::stderr().lock();
    let _ = writeln!(output, "kelva-bench-device: {text}");
}
