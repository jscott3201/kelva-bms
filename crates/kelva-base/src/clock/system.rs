//! The operating system's clock.

use std::time::SystemTime;

use super::{Moment, MonotonicTime};

#[expect(clippy::disallowed_methods, reason = "the production clock itself")]
pub fn now() -> Moment {
    let monotonic = monotonic();
    Moment {
        monotonic,
        civil: SystemTime::now(),
    }
}

/// The time since boot. `Instant` will not do: on Linux it stops while the operating system is
/// suspended, and a value read before the suspend would look fresh after it.
#[cfg(target_os = "linux")]
#[expect(
    clippy::expect_used,
    reason = "the kernel never gives a negative time since boot, and no time the node could take \
              instead would be true: every age and deadline is measured on this clock"
)]
fn monotonic() -> MonotonicTime {
    use rustix::time::{ClockId, clock_gettime};

    // `Monotonic` tells the same time until the system suspends. The test in a time namespace, where the
    // two are set apart, guards the choice (`tests/clock/time_namespace.rs`).
    #[expect(clippy::disallowed_methods, reason = "the production clock itself")]
    let since_boot = clock_gettime(ClockId::Boottime)
        .try_into()
        .expect("the time since boot is not negative");
    MonotonicTime(since_boot)
}

#[cfg(not(target_os = "linux"))]
#[expect(clippy::disallowed_methods, reason = "the production clock itself")]
fn monotonic() -> MonotonicTime {
    use std::sync::LazyLock;
    use std::time::Instant;

    static FIRST_READING: LazyLock<Instant> = LazyLock::new(Instant::now);
    MonotonicTime(FIRST_READING.elapsed())
}
