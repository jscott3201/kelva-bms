//! Asks the kernel of Linux whether its clock is synchronised, and how far off it can be.
//!
//! A time service such as chrony tells the kernel that it keeps the clock right, and the kernel counts how far off the
//! clock can be since then. [`read`] gives both. It takes no argument, so nobody can set or slew the clock with it. On
//! another system there is no such answer, and it always gives an error.
//!
//! What the node makes of it is in `kelva-node`, the only crate that uses this one. The design is the note on units,
//! locale and time, `docs/design/units-locale-time.md` (AIO-83), "Clock trust and steps".
//!
//! # When a filter keeps the call out
//!
//! A service manager or a container can refuse a process every call that changes a clock. This one is among them, although it
//! only asks. It gives an error then, and the node trusts no clock. glibc makes it as `clock_adjtime`: under a filter on
//! `adjtimex` alone it answers, and under one that lets only `adjtimex` through it does not. That was seen on Linux 7.0
//! with glibc 2.41, under filters of seccomp.
//!
//! # Unsafe code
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
pub fn read() -> io::Result<KernelClock> {
    let (state, answer) = ask()?;
    Ok(of_timex(state, &answer))
}

/// The return value of the call, and what it has written.
#[cfg(target_os = "linux")]
#[expect(
    unsafe_code,
    reason = "nothing safe asks this of the kernel yet (AGENTS.md, rule 3)"
)]
fn ask() -> io::Result<(i32, libc::timex)> {
    // All zero. With `modes` 0 the call only asks.
    let mut asked = std::mem::MaybeUninit::<libc::timex>::zeroed();
    // SAFETY: the pointer is to a whole `timex` of our own, which nothing else has and which outlives the call. The kernel
    // reads and writes no more than that. Every field is a whole number, for which any bytes are a value, so it is
    // initialised whether the call worked or not.
    let (state, answer) = unsafe { (libc::adjtimex(asked.as_mut_ptr()), asked.assume_init()) };
    if state < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((state, answer))
}

/// The largest error counts, and not `esterror`, which is what the time service guesses.
#[cfg(target_os = "linux")]
fn of_timex(state: i32, answer: &libc::timex) -> KernelClock {
    of_answer(state, answer.maxerror)
}

/// What the return value of the call says, with the largest error in microseconds. The kernel gives 0 to 4 for a
/// synchronised clock, where 1 to 4 have to do with a leap second, and 5 for any other. A number that it does not have yet
/// speaks for nothing.
#[cfg(any(target_os = "linux", test))]
fn of_answer(state: i32, max_error: impl TryInto<u64>) -> KernelClock {
    KernelClock {
        is_synchronised: (0..=4).contains(&state),
        max_error: micros(max_error),
    }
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

    #[test]
    fn a_clock_is_synchronised_in_the_states_0_to_4_and_in_no_other() {
        for state in -1..=6 {
            let clock = of_answer(state, 7);
            assert_eq!(clock.is_synchronised, (0..5).contains(&state), "{state}");
            assert_eq!(clock.max_error, Duration::from_micros(7));
        }
    }

    /// Only the kernel makes such an answer here. Where it is kept from that, the test below says so.
    #[cfg(target_os = "linux")]
    #[test]
    fn of_the_two_errors_the_largest_one_counts_and_the_states_are_those_of_linux() {
        let Ok((_, mut answer)) = ask() else { return };
        (answer.maxerror, answer.esterror) = (3, 4);
        let said = of_timex(libc::TIME_OK, &answer);
        assert_eq!(said.max_error, Duration::from_micros(3));
        assert!(said.is_synchronised && of_timex(libc::TIME_WAIT, &answer).is_synchronised);
        assert!(!of_timex(libc::TIME_ERROR, &answer).is_synchronised);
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
