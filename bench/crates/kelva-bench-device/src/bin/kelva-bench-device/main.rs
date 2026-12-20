//! `kelva-bench-device`: runs the simulated BACnet device outside a test, so that a person can run the
//! node against it by hand (the guide page "Run the node against the simulated device").
//!
//! It serves [`SimulatedDevice::start_on_loopback_udp_port`] on 127.0.0.1 and a port the person
//! picks, prints where it runs and its points, and takes one command per line of standard input
//! ([`commands`]). Ctrl+C, SIGTERM or the command `stop` stop the device and end the program; a
//! second signal ends it at once ([`signals`]). The end of standard input does not: the device then
//! runs until a signal. A device that ends by itself ends the program with 1.
//!
//! It is a bench tool and never part of the node. It binds 127.0.0.1 and answers only what this
//! machine sends there. What it prints never holds up the device ([`output`]).

use std::io::{self, Write};
use std::net::SocketAddrV4;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use kelva_bench_device::{DeviceError, SimulatedDevice};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

mod arguments;
mod commands;
mod echo;
mod output;
mod points;
mod signals;
mod start;

use arguments::{Asked, Settings};
use commands::{Command, Line};
use output::Printer;
use signals::Signals;

/// The program ran and stopped as asked.
const STOPPED: u8 = 0;
/// The device did not start, failed or ended by itself while it ran, or a second signal ended the
/// program.
const FAILED: u8 = 1;
/// The command line was wrong.
const WRONG_COMMAND_LINE: u8 = 2;

/// How long the program waits at most, as it ends, for an output that nobody reads. Longer than a
/// signal's second ([`signals`]), so that a second Ctrl+C can still cut the wait short.
const LAST_OUTPUT: Duration = Duration::from_secs(3);

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let printer = match Printer::start() {
        Ok(printer) => printer,
        Err(error) => {
            // Without its threads the program prints this one line itself.
            let _ = writeln!(
                io::stderr(),
                "kelva-bench-device: nothing can be printed: {error}"
            );
            return ExitCode::from(FAILED);
        }
    };
    let code = match arguments::parse(std::env::args_os().skip(1)) {
        Ok(Asked::Run(settings)) => run(settings, &printer).await,
        Ok(Asked::Help) => {
            printer.say(arguments::USAGE);
            printer.say("\n");
            printer.say(commands::COMMANDS);
            STOPPED
        }
        Err(refused) => {
            printer.complain(&format!("{refused}. See kelva-bench-device --help."));
            WRONG_COMMAND_LINE
        }
    };
    printer.finish(Instant::now() + LAST_OUTPUT).await;
    ExitCode::from(code)
}

/// Runs the device until it is told to stop or ends by itself, and returns the exit code.
async fn run(settings: Settings, printer: &Printer) -> u8 {
    // Caught before the device starts, so that a signal never ends the program without a stop.
    let signals = match Signals::catch() {
        Ok(signals) => signals,
        Err(error) => {
            printer.complain(&format!(
                "the device does not start: no signal can be caught: {error}"
            ));
            return FAILED;
        }
    };
    let (ask, mut asked) = watch::channel(false);
    tokio::spawn(signals::follow(signals, ask, printer.clone()));
    let device = match start::device(settings.instance, settings.port).await {
        Ok(device) => device,
        Err(error) => {
            printer.complain(&format!("the device does not start: {error}"));
            return FAILED;
        }
    };
    let outcome = match device.udp_address() {
        Some(address) => serve(&device, address, settings.instance, &mut asked, printer).await,
        // A device on UDP always has one.
        None => Err(DeviceError::Stopped),
    };
    if outcome.is_ok() {
        printer.say("Stopping the simulated device.\n");
    }
    match (outcome, device.stop().await) {
        (Ok(()), Ok(())) => {
            printer.say("The simulated device has stopped.\n");
            STOPPED
        }
        (Ok(()), Err(error)) => {
            printer.complain(&format!("the device did not stop cleanly: {error}"));
            FAILED
        }
        (Err(DeviceError::Stopped), Err(cause)) => {
            printer.complain(&format!("the device has ended by itself: {cause}"));
            FAILED
        }
        (Err(DeviceError::Stopped), Ok(())) => {
            printer.complain("the device has ended by itself");
            FAILED
        }
        (Err(error), stopped) => {
            printer.complain(&format!("the device fails: {error}"));
            if let Err(error) = stopped {
                printer.complain(&format!("the device did not stop cleanly: {error}"));
            }
            FAILED
        }
    }
}

/// Prints where the device runs, then carries out commands until it is asked to stop: by a signal
/// or `stop`.
///
/// # Errors
///
/// [`DeviceError::Stopped`] when the device ends without being told to, and the first read the
/// device refuses while the program prints its points at the start.
async fn serve(
    device: &SimulatedDevice,
    address: SocketAddrV4,
    instance: u32,
    asked: &mut watch::Receiver<bool>,
    printer: &Printer,
) -> Result<(), DeviceError> {
    let mut held = false;
    let rows = points::rows(device).await?;
    printer.say(&points::started(address, instance, &rows, held));
    printer.say("\n");
    printer.say(commands::COMMANDS);
    let mut lines = read_standard_input(printer.clone());
    let mut reading = true;
    loop {
        // A signal goes first, then the end of the device, then a command.
        let line = tokio::select! {
            biased;
            _ = asked.wait_for(|asked| *asked) => return Ok(()),
            () = device.ended() => return Err(DeviceError::Stopped),
            line = lines.recv(), if reading => line,
        };
        let command = match line {
            None => {
                reading = false;
                printer.say("Standard input has ended. The device runs until Ctrl+C or SIGTERM.\n");
                continue;
            }
            Some(Ok(None)) => continue,
            Some(Ok(Some(Command::Stop))) => return Ok(()),
            Some(Ok(Some(command))) => command,
            Some(Err(refused)) => {
                printer.complain(&format!("{refused}."));
                continue;
            }
        };
        tokio::select! {
            biased;
            _ = asked.wait_for(|asked| *asked) => return Ok(()),
            done = carry_out(command, device, &mut held, printer) => done?,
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
    printer: &Printer,
) -> Result<(), DeviceError> {
    match command {
        Command::Fail => {
            device.hold_fan_status_off().await?;
            *held = true;
            printer
                .say("The fan status is held off: the fan does not prove, whatever its command.\n");
        }
        Command::Recover => {
            device.release_fan_status().await?;
            *held = false;
            printer.say("The fan status follows the fan command again.\n");
        }
        Command::Show => match points::rows(device).await {
            Ok(rows) => printer.say(&points::table(&rows, *held)),
            Err(DeviceError::Stopped) => return Err(DeviceError::Stopped),
            Err(error) => printer.complain(&format!("the points cannot be read: {error}")),
        },
        Command::Help => printer.say(commands::COMMANDS),
        Command::Stop => {}
    }
    Ok(())
}

/// The lines of standard input, taken as commands, from a thread of their own. A read of standard
/// input cannot be cancelled, so it must not hold up the end of the program. The channel closes at
/// the end of the input, or when it cannot be read.
fn read_standard_input(printer: Printer) -> mpsc::Receiver<Line> {
    let (lines, receiver) = mpsc::channel(4);
    let complain = printer.clone();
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
                    complain.complain(&format!("standard input cannot be read: {error}"));
                    return;
                }
            }
        }
    };
    let started = thread::Builder::new()
        .name("standard input".to_owned())
        .spawn(reader);
    if let Err(error) = started {
        printer.complain(&format!("commands cannot be read: {error}"));
    }
    receiver
}
