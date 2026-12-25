//! `kelva-bench-load`: hundreds of simulated BACnet devices that change like a building, for the runs that measure the
//! node.
//!
//! ```text
//! cargo run --release -p kelva-bench-load -- edge --seconds 3600 --seed 7
//! ```
//!
//! starts the devices of one design load of `docs/design/performance-budget.md`. Each is a BACnet server of its own with
//! the points of the mix. Once all of them answer, the program writes where they are to a file, and the points change
//! until the end. Then it prints a report on standard output: what was due and what was made of each class, and what
//! the generator itself took of the machine. What a person wants to know meanwhile, such as the seed, goes to standard
//! error.
//!
//! # What can be relied on
//!
//! - **The same seed and length give the same changes,** at the same times from the beginning of the run. The ports
//!   differ from run to run, because the system chooses them.
//! - **The rates do not drift,** because each change is due at a time from the beginning. A machine that stands still
//!   makes what it missed when it goes on, and is not behind afterwards.
//! - **All devices and all changes, or no report.** Each device is asked over the wire before the run, about once a
//!   minute during it and at the end, and each value is read back once it was changed. The first device that does not
//!   answer, or has a point that did not take its change, ends the run with an error that names it. So does one that
//!   made another number of changes than its plan has, which is counted anew at the end.
//! - **It ends.** A run goes on until its length is over or a signal comes, and for 31 days at most. A signal while the
//!   devices still start ends the program without a report.
//! - **Two runs do not mix their lists.** The second one with the same file for its list is refused before a device
//!   starts. So is one after a run that was killed, until a person removes the file that it left.
//! - **The cost is the generator's own.** The process does nothing else, so the system counts a reader or a node beside
//!   it apart. What cannot be told apart is the time that the devices take to answer it, which is in the generator's.
//!
//! # Who reaches the devices
//!
//! Without `--address` they are at 127.0.0.1. The socket of each device, from which it answers, is bound to that address
//! itself, so what another machine sends to a device never gets there. The BACnet stack binds a second socket for each,
//! only to listen for broadcasts: at 0.0.0.0 and the device's port on macOS, at 255.255.255.255 on Linux. What comes in
//! there over another network interface, or was not sent to a broadcast address, the stack drops before it reads it.
//! With `--address`, every machine that reaches the address reaches the devices.
//!
//! No device sends a broadcast. All share one address, so this does not show how devices are found by broadcast on many
//! hosts.
//!
//! # Where it runs
//!
//! On Linux and macOS, on a machine or in a container, with no path or setting of the host. It needs two open files for
//! each device, and raises its own limit as far as the system lets it.
//!
//! A client can have 64 subscriptions at a device, and at most 16 of them without a lifetime: as many as the stack
//! allows by itself.
//!
//! The report comes some time after the end, because the changes that were due are counted anew, and no signal cuts the
//! count off. For 2,000 devices after 31 days it took a laptop 97 seconds on one processor, 56 on two, 34 on four and
//! 21 on ten, and it is shorter in proportion for fewer devices or days. A container that is killed meanwhile has no
//! report. The usual ten seconds to stop are enough for two days of 2,000 devices. After a month of them, give it
//! three minutes (`docker stop -t 180`).
//!
//! This is a tool for tests and never part of the node.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use kelva_bench_load::mix::Mix;
use tokio::signal::unix::{SignalKind, signal};

mod arguments;
mod asker;
mod cost;
mod device;
mod link;
mod list;
mod run;
#[cfg(test)]
mod tests;

use arguments::{Arguments, Asked};
use list::List;
use run::Settings;

/// The run ended as it should: its length was over, or a signal asked for the end.
const RAN: u8 = 0;
/// A device or the machine failed, or the stop came too early, so there is no report.
const FAILED: u8 = 1;
/// The command line, the mix or the list was refused. No device was started.
const REFUSED: u8 = 2;

/// How long a device has to answer when it is asked whether it is there.
const ANSWER_WITHIN: Duration = Duration::from_secs(3);
/// How long it takes to ask each device once.
const ASK_ALL_WITHIN: Duration = Duration::from_secs(60);
/// More than a mix may hold, so that its reader sees that a longer file is too long.
const MOST_READ: u64 = 1024 * 1024;

#[tokio::main]
async fn main() -> ExitCode {
    let done = match arguments::parse(std::env::args_os().skip(1)) {
        Ok(Asked::Help) => print(arguments::USAGE),
        Ok(Asked::Run(asked)) => serve(asked).await,
        Err(why) => Err((REFUSED, format!("{why}. See kelva-bench-load --help"))),
    };
    match done {
        Ok(()) => RAN.into(),
        Err((code, why)) => {
            say(&why);
            code.into()
        }
    }
}

/// Says one line on standard error. A person who closed it wants to hear nothing.
fn say(line: &str) {
    let _ = writeln!(io::stderr(), "kelva-bench-load: {line}");
}

fn print(text: &str) -> Result<(), (u8, String)> {
    let printed = io::stdout().write_all(text.as_bytes());
    printed.map_err(|error| (FAILED, format!("nothing can be printed: {error}")))
}

/// Runs what was asked for, or gives the exit code and the reason.
async fn serve(asked: Arguments) -> Result<(), (u8, String)> {
    let refused = |why: String| (REFUSED, why);
    let failed = |why: String| (FAILED, why);
    let mix = mix(asked.mix.as_deref()).map_err(refused)?;
    // Caught before the list makes its file and for as long as the program runs. So no signal ends it in a way that
    // leaves the file behind, nor while the report is written.
    let caught =
        |kind| signal(kind).map_err(|error| failed(format!("no signal can be caught: {error}")));
    let mut interrupt = caught(SignalKind::interrupt())?;
    let mut terminate = caught(SignalKind::terminate())?;
    let mut list =
        List::at(asked.list).map_err(|error| refused(format!("the list for readers: {error}")))?;
    cost::allow_files_for(asked.devices).map_err(failed)?;
    let stop = async {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
    };

    let (devices, load, seed) = (asked.devices, asked.load, asked.seed);
    say(&format!("{devices} devices for {load}, seed {seed}"));
    let settings = Settings {
        load,
        devices,
        mix,
        seed,
        length: asked.length,
        address: asked.address,
        answer_within: ANSWER_WITHIN,
        ask_all_within: ASK_ALL_WITHIN,
    };
    let ready = |places: &[_]| {
        let written = list.write(places);
        written.map_err(|error| format!("the list for readers cannot be written: {error}"))?;
        say("every device answers, and the list for readers is written");
        Ok(())
    };
    let report = run::run(&settings, stop, ready).await.map_err(failed)?;
    let text = serde_json::to_string_pretty(&report).map_err(|error| failed(error.to_string()))?;
    print(&format!("{text}\n"))
}

/// The mix of the file at `path`, or the one that comes with the crate.
fn mix(path: Option<&Path>) -> Result<Mix, String> {
    let Some(path) = path else {
        return Mix::shipped().map_err(|mistake| format!("the mix of the crate: {mistake}"));
    };
    let mut bytes = Vec::new();
    let read = File::open(path).and_then(|file| file.take(MOST_READ).read_to_end(&mut bytes));
    read.map_err(|error| format!("the mix cannot be read: {error}"))?;
    Mix::read(&bytes).map_err(|mistake| format!("the mix: {mistake}"))
}
