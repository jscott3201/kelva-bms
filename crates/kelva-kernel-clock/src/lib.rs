//! Asks the kernel of Linux whether its clock is synchronised, and how far off it can be.
//!
//! A time service such as chrony tells the kernel that it keeps the clock right, and the kernel counts how far off the
//! clock can be since then. [`read`] gives both. It takes no argument, so nobody can set or slew the clock with it. On
//! another system there is no such answer, and it always gives an error.
//!
//! What the node makes of it is in `kelva-node`, the only crate that uses this one. The design is the note on units,
//! locale and time, `docs/design/units-locale-time.md` (AIO-83), "Clock trust and steps".
//!
//! This is the only crate of the node with `unsafe` code, and it has one call. It is there because no crate that the node
//! builds with wraps that call. It goes when a release of `rustix` has it (its pull request 1755).

use std::io;
use std::time::Duration;

/// What the kernel says of its clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KernelClock {
    /// Whether it counts as synchronised.
    pub is_synchronised: bool,
    /// The most that it can be off, as the time service has said and the kernel has counted on. It means nothing while the
    /// clock is not synchronised.
    pub max_error: Duration,
}

/// Asks the kernel. It needs no privilege and does not wait.
///
/// # Errors
///
/// What the operating system says when it does not answer, such as a filter of system calls that keeps this one out. On
/// another system than Linux it is always [`Unsupported`](io::ErrorKind::Unsupported).
#[cfg(target_os = "linux")]
#[expect(
    unsafe_code,
    reason = "nothing safe asks this of the kernel yet (AGENTS.md, rule 3)"
)]
pub fn read() -> io::Result<KernelClock> {
    // All zero. With `modes` 0 the call only asks.
    let mut asked = std::mem::MaybeUninit::<libc::timex>::zeroed();
    // SAFETY: the pointer is to a whole `timex` of our own, which nothing else has and which outlives the call. The kernel
    // reads and writes no more than that. Every field is a whole number, for which any bytes are a value, so it is
    // initialised whether the call worked or not.
    let (state, answer) = unsafe { (libc::adjtimex(asked.as_mut_ptr()), asked.assume_init()) };
    if state < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(KernelClock {
        is_synchronised: state != libc::TIME_ERROR,
        max_error: micros(answer.maxerror),
    })
}

/// Asks nobody: only Linux has an answer.
///
/// # Errors
///
/// Always [`Unsupported`](io::ErrorKind::Unsupported).
#[cfg(not(target_os = "linux"))]
pub fn read() -> io::Result<KernelClock> {
    Err(io::ErrorKind::Unsupported.into())
}

/// So many microseconds. A number below 0 is none that the kernel gives, and says nothing of how far off the clock is.
#[cfg(any(target_os = "linux", test))]
fn micros(count: impl TryInto<u64>) -> Duration {
    count
        .try_into()
        .map_or(Duration::MAX, Duration::from_micros)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_that_is_no_number_of_microseconds_is_the_largest_one() {
        assert_eq!(micros(1_100_000), Duration::from_millis(1100));
        assert_eq!(micros(-1), Duration::MAX);
    }

    /// A container may keep the call out. A machine of CI does not, so there it has to answer.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_kernel_answers_whoever_asks() {
        match read() {
            Ok(clock) => println!("{clock:?}"),
            Err(error) => {
                assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{error}");
                assert!(std::env::var_os("CI").is_none(), "{error}");
                println!("not asked: a filter of system calls keeps the call out");
            }
        }
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn a_system_that_cannot_say_gives_an_error() {
        let error = read().map_err(|error| error.kind());
        assert_eq!(error, Err(io::ErrorKind::Unsupported));
    }
}
