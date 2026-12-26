//! What the program takes on its command line.

use std::collections::hash_map::RandomState;
use std::ffi::{OsStr, OsString};
use std::hash::{BuildHasher, Hasher};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::time::Duration;

use kelva_bench_load::plan::LONGEST_RUN;

#[cfg(test)]
mod tests;

/// The design loads and how many devices each has (`docs/design/performance-budget.md`, "Design load per class").
const DESIGN_LOADS: [(&str, u32); 3] = [("edge", 100), ("industrial-pc", 500), ("server", 2000)];

/// What the person asked for.
#[derive(Debug, PartialEq, Eq)]
pub enum Asked {
    /// Run a load.
    Run(Arguments),
    /// Print how to use the program, and run nothing.
    Help,
}

/// How to run it.
#[derive(Debug, PartialEq, Eq)]
pub struct Arguments {
    /// The name of the design load.
    pub load: &'static str,
    /// How many devices it has.
    pub devices: u32,
    /// How long the points change, when no signal comes before.
    pub length: Duration,
    /// The seed that was given, or one that nobody chose.
    pub seed: u32,
    /// The mix file, or `None` for the one of the crate.
    pub mix: Option<PathBuf>,
    /// Where the list for readers goes.
    pub list: PathBuf,
    /// The address of all devices.
    pub address: Ipv4Addr,
    /// Whether a reader of the program itself checks the run.
    pub check: bool,
}

/// How to use the program, for `--help`.
pub const USAGE: &str = "\
Usage: kelva-bench-load <edge|industrial-pc|server> [options]

Serves 100, 500 or 2,000 simulated BACnet/IP devices whose points change like those of a building,
and prints a report as JSON when it ends. Ctrl+C or SIGTERM ends it, and the report still comes.

  --seconds <n>     End the run after n seconds, 1 to 2678400. Without it the run goes on until a
                    signal, for 31 days at most
  --seed <n>        0 to 4294967295. The same seed gives the same changes. Without it, a random
                    one is taken and printed
  --mix <file>      What points a device has and how they change, instead of the built-in mix.
                    The built-in mix was not measured at a site
  --list <file>     Where to write the addresses and instance numbers of the devices, once all of
                    them answer. The file goes at the end of the run. One that is there already,
                    or <file>.unfinished, refuses the run: another run has it, or one that was
                    killed left it, and then you can remove it. Default: kelva-bench-load.json
  --address <ipv4>  The address of all devices, one of this machine. Default: 127.0.0.1, where only
                    this machine reaches them. No broadcast is sent from any address
  --check           Read the devices for the whole run, as a node does, and hold every value against
                    the plan, and the number of changes of each class against the mix. Each mistake
                    is a line on standard error. Give a seed that was good before: a random one
                    makes about 1 of 76 runs of edge for 60 seconds bad by chance, because one of
                    the five classes changes too often or too seldom
  -h, --help        Print this and exit

A device that no longer answers, or a point that did not take a change, ends the run with the name
of the device. There is no report then, because a report always has every change that was due.

Exit codes: 0 after a run, 1 when a device or the machine failed or a signal came before every
device answered (there is no report then) or --check found a mistake (the report is there), 2 when
the command line, the mix or the list was refused.
";

/// Reads the command line, without the program's own name.
///
/// # Errors
///
/// The first argument that is refused, as a sentence without its end.
pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Asked, String> {
    let mut arguments = arguments.into_iter();
    let (mut load, mut length, mut seed) = (None, None, None);
    let (mut mix, mut list, mut address) = (None, None, None);
    let mut check = false;
    while let Some(argument) = arguments.next() {
        let name = argument.to_string_lossy().into_owned();
        let mut value = || {
            let next = arguments.next();
            next.ok_or_else(|| format!("{name} needs a value"))
        };
        let is_second = match name.as_str() {
            "--help" | "-h" => return Ok(Asked::Help),
            "--seconds" => {
                let longest = LONGEST_RUN.as_secs();
                let seconds = whole(&value()?).filter(|it| (1..=longest).contains(&u64::from(*it)));
                let seconds = seconds
                    .ok_or_else(|| format!("{name} takes a whole number from 1 to {longest}"))?;
                length
                    .replace(Duration::from_secs(seconds.into()))
                    .is_some()
            }
            "--seed" => {
                let given = whole(&value()?);
                let most = u32::MAX;
                let given =
                    given.ok_or_else(|| format!("{name} takes a whole number from 0 to {most}"))?;
                seed.replace(given).is_some()
            }
            "--check" => std::mem::replace(&mut check, true),
            "--mix" => mix.replace(PathBuf::from(value()?)).is_some(),
            "--list" => list.replace(PathBuf::from(value()?)).is_some(),
            "--address" => {
                let given = value()?.to_str().and_then(|it| it.parse().ok());
                let given = given.filter(is_one_host);
                let given =
                    given.ok_or_else(|| format!("{name} takes an IPv4 address of this machine"))?;
                address.replace(given).is_some()
            }
            _ => match DESIGN_LOADS.iter().find(|(known, _)| *known == name) {
                Some(found) => load.replace(*found).is_some(),
                None => {
                    // Cut and escaped, so that no terminal obeys it.
                    let shown: String = name.chars().take(40).collect();
                    return Err(format!("{shown:?} is no design load and no option"));
                }
            },
        };
        if is_second {
            return Err(format!("{name} is one too many"));
        }
    }
    let (load, devices) = load.ok_or("a design load is missing: edge, industrial-pc or server")?;
    Ok(Asked::Run(Arguments {
        load,
        devices,
        length: length.unwrap_or(LONGEST_RUN),
        seed: seed.unwrap_or_else(any_seed),
        mix,
        list: list.unwrap_or_else(|| "kelva-bench-load.json".into()),
        address: address.unwrap_or(Ipv4Addr::LOCALHOST),
        check,
    }))
}

/// Whether an address can be that of one machine.
fn is_one_host(address: &Ipv4Addr) -> bool {
    !address.is_unspecified() && !address.is_broadcast() && !address.is_multicast()
}

/// `value` as a whole number, in the digits 0 to 9 alone.
fn whole(value: &OsStr) -> Option<u32> {
    let is_digits = |it: &&str| it.bytes().all(|byte| byte.is_ascii_digit());
    value.to_str().filter(is_digits)?.parse().ok()
}

/// A seed that nobody chose. The standard library keys its hash maps with random numbers of the system.
fn any_seed() -> u32 {
    RandomState::new().build_hasher().finish() as u32
}
