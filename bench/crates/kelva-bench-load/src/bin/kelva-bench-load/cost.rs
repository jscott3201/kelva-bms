//! What this process takes of the machine, by the count of the operating system, and the files that it may open.
//!
//! The devices are the only work of the process, but for the few requests with which it asks them whether they answer.
//! So its cost is the generator's own, and a reader or a node beside it has its cost counted apart. The reader of a run
//! that is checked is in the process, on a thread of its own, whose processor time is told apart.

use std::time::Duration;

use nix::sys::resource::{Resource, Usage, UsageWho, getrlimit, getrusage, setrlimit};
use nix::sys::time::TimeVal;
use nix::time::{ClockId, clock_gettime};

#[cfg(test)]
mod tests;

/// What each device keeps open: its own socket, and the one on which the stack listens for broadcasts.
pub const FILES_OF_A_DEVICE: u64 = 2;

/// What the rest of the program may need open: the standard streams, the event queue of the runtime, the client that
/// asks and the list. Far more than it was seen to take.
const OTHER_FILES: u64 = 64;

fn usage() -> Result<Usage, String> {
    getrusage(UsageWho::RUSAGE_SELF)
        .map_err(|error| format!("the system does not say what the process used: {error}"))
}

/// The processor time that the process has used so far, in all of its threads.
///
/// What ran in the process before this program did, such as `cargo run`, counts too. So only the difference of two
/// tells what the program used.
///
/// # Errors
///
/// The system does not say.
pub fn processor_time() -> Result<Duration, String> {
    let time = |time: TimeVal| Duration::new(time.tv_sec() as u64, time.tv_usec() as u32 * 1000);
    usage().map(|used| time(used.user_time()) + time(used.system_time()))
}

/// The processor time that the thread which asks has used so far.
///
/// # Errors
///
/// The system does not say.
pub fn processor_time_of_thread() -> Result<Duration, String> {
    clock_gettime(ClockId::CLOCK_THREAD_CPUTIME_ID)
        .map(Duration::from)
        .map_err(|error| format!("the system does not say what the thread used: {error}"))
}

/// The most memory that this program has had resident at one time, in bytes.
///
/// It is `VmHWM` and not `ru_maxrss`, which on Linux outlives the start of a program: one that a larger program
/// started has the peak of that one there. The mark of `VmHWM` is that of the memory that the program itself got.
///
/// # Errors
///
/// The system does not say.
#[cfg(target_os = "linux")]
pub fn peak_memory() -> Result<u64, String> {
    let status = std::fs::read_to_string("/proc/self/status")
        .map_err(|error| format!("/proc/self/status cannot be read: {error}"))?;
    peak_in(&status)
}

/// The most memory that this program has had resident at one time, in bytes.
///
/// # Errors
///
/// The system does not say.
#[cfg(target_os = "macos")]
pub fn peak_memory() -> Result<u64, String> {
    // In bytes here, where Linux has KiB, and it begins anew with each program.
    usage().map(|used| used.max_rss() as u64)
}

/// The peak in the text of `/proc/self/status`, where it stands as `VmHWM:     1234 kB` and means KiB.
#[cfg(any(target_os = "linux", test))]
fn peak_in(status: &str) -> Result<u64, String> {
    let mut lines = status.lines();
    let peak = lines.find_map(|line| line.strip_prefix("VmHWM:")?.strip_suffix("kB"));
    let kib = peak.and_then(|peak| peak.trim().parse::<u64>().ok());
    kib.map(|kib| kib * 1024)
        .ok_or_else(|| "/proc/self/status has no VmHWM in kB".to_owned())
}

/// Raises the process's own limit on open files as far as `devices` devices need it. That changes no setting of the
/// machine, and nothing at all when the limit is high enough.
///
/// # Errors
///
/// The hard limit is lower than that, or the system refuses. The text has the number that is needed.
pub fn allow_files_for(devices: u32) -> Result<(), String> {
    let needed = FILES_OF_A_DEVICE * u64::from(devices) + OTHER_FILES;
    let limit = || {
        getrlimit(Resource::RLIMIT_NOFILE)
            .map_err(|error| format!("the system does not say how many files may be open: {error}"))
    };
    let (soft, hard) = limit()?;
    if soft < needed {
        // What counts is not the answer but what the limit is afterwards.
        let _ = setrlimit(Resource::RLIMIT_NOFILE, needed.min(hard), hard);
    }
    let (allowed, _) = limit()?;
    if allowed < needed {
        return Err(format!(
            "the devices need {needed} open files, and the system allows this process {allowed}: raise the hard \
             limit (ulimit -Hn {needed}, or --ulimit nofile={needed} for a container)"
        ));
    }
    Ok(())
}
