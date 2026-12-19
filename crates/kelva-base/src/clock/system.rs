//! The operating system's clock.

use std::time::SystemTime;

use super::{Moment, MonotonicTime};

pub fn now() -> Moment {
    let monotonic = monotonic();
    Moment {
        monotonic,
        civil: SystemTime::now(),
    }
}

/// The time since boot. `Instant` will not do: on Linux it stops while the machine is suspended, and
/// a value read before the suspension would look fresh after it.
#[cfg(target_os = "linux")]
fn monotonic() -> MonotonicTime {
    use rustix::time::{ClockId, clock_gettime};

    let since_boot = clock_gettime(ClockId::Boottime)
        .try_into()
        .expect("the time since boot is not negative");
    MonotonicTime(since_boot)
}

#[cfg(not(target_os = "linux"))]
fn monotonic() -> MonotonicTime {
    use std::sync::LazyLock;
    use std::time::Instant;

    static FIRST_READING: LazyLock<Instant> = LazyLock::new(Instant::now);
    MonotonicTime(FIRST_READING.elapsed())
}
