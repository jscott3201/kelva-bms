//! Which clock of Linux the port reads.
//!
//! The time since boot and the ordinary monotonic clock tell the same until the system suspends. The node's
//! ages need the first: the second leaves the suspend out, so an old value would look fresh after it. A test cannot
//! suspend the system. In a time namespace the two can be set apart, so the test starts itself again in one.

use std::env;
use std::ops::RangeInclusive;
use std::process::Command;
use std::time::Duration;

use kelva_base::clock::Clock;
use rustix::time::{ClockId, clock_gettime};

/// Set for the run in the namespace, by `env` there. Whoever starts it may drop the environment, as some versions of
/// `sudo` do whatever they are told, and a run that did not know where it is would start itself again without end.
const INSIDE: &str = "KELVA_IN_A_TIME_NAMESPACE";

/// What the run in the namespace says first. Without it there was none.
const BEGUN: &str = "in a time namespace";

/// How far each clock is set forward there, in seconds.
const BOOT: u64 = 100 * 24 * 3600;
const MONOTONIC: u64 = 24 * 3600;

/// The ways to get one: as a user who may make a user namespace, and as root where `sudo` asks for no password.
const WAYS: [&[&str]; 2] = [
    &["unshare", "--user", "--map-root-user"],
    &["sudo", "-n", "unshare"],
];

/// Where a run that measures coverage puts what it counts.
const COUNTS: &str = "LLVM_PROFILE_FILE";

#[test]
fn the_port_reads_the_clock_that_counts_a_suspend() {
    if env::var_os(INSIDE).is_some() {
        println!("{BEGUN}");
        return the_port_tells_the_time_since_boot();
    }
    let mut refusals = String::new();
    for way in WAYS {
        let output = Command::new(way[0])
            .args(&way[1..])
            .args(["--time", "--fork"])
            .args(["--boottime", &BOOT.to_string()])
            .args(["--monotonic", &MONOTONIC.to_string()])
            .args(["env", &format!("{INSIDE}=1")])
            .args(env::var(COUNTS).map(|file| format!("{COUNTS}={file}")))
            .arg(env::current_exe().unwrap())
            .args(["--exact", "--nocapture"])
            .arg("time_namespace::the_port_reads_the_clock_that_counts_a_suspend")
            .output();
        let (is_good, said) = match output {
            Ok(output) => (
                output.status.success(),
                [output.stdout, output.stderr].concat(),
            ),
            Err(error) => (false, error.to_string().into_bytes()),
        };
        let said = String::from_utf8_lossy(&said);
        if said.contains(BEGUN) {
            assert!(is_good, "{said}");
            eprintln!(
                "The choice of the boot clock was tested in a time namespace, with `{}`.",
                way[0]
            );
            return;
        }
        refusals += &format!("\n`{}`: {}", way.join(" "), said.trim());
    }
    eprintln!(
        "No time namespace: that the node reads the boot clock was not tested (docs/testing.md).{refusals}"
    );
    assert!(env::var_os("CI").is_none(), "in CI this test has to run");
}

/// Compares the port with both clocks, where they are apart.
fn the_port_tells_the_time_since_boot() {
    let read = |clock| Duration::try_from(clock_gettime(clock)).unwrap();
    let told_between = |clock| -> (Duration, RangeInclusive<Duration>) {
        let before = read(clock);
        let told = Clock::system().now().monotonic().since_origin();
        (told, before..=read(clock))
    };
    let (told, boot) = told_between(ClockId::Boottime);
    let (_, monotonic) = told_between(ClockId::Monotonic);
    let apart = boot.start().checked_sub(*monotonic.end());
    assert!(
        apart > Some(Duration::from_secs(BOOT - 2 * MONOTONIC)),
        "the namespace does not set the clocks apart: {boot:?} since boot, {monotonic:?} monotonic"
    );
    assert!(
        boot.contains(&told),
        "the port tells {told:?}, the clock that counts a suspend {boot:?}, the other {monotonic:?}"
    );
}
