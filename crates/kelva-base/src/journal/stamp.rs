//! When an act happened, by both clocks, and in which start of the node.

use std::error::Error;
use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::clock::trust::{ClockTrust, Reading};
use crate::clock::{BootId, Clock, MonotonicTime};

/// Stamps the acts of one start of the node.
///
/// Nothing else makes a [`Stamp`], so no caller says what time it was or whether the clock was right.
#[derive(Clone, Debug)]
pub struct Stamps {
    clock: Clock,
    trust: ClockTrust,
    boot: BootId,
    start: Option<i64>,
}

impl Stamps {
    /// The stamps of the start with the number `start`, which the store has [counted](crate::store::start::raise).
    /// It is `None` only for a step of the command line tool that writes while no node runs.
    ///
    /// `boot` is the run of the boot clock that `clock` reads. `trust` is asked for each stamp.
    ///
    /// # Errors
    ///
    /// [`NotAStart`] when no store can have counted `start`. No entry with it could be stored.
    pub fn new(
        clock: Clock,
        trust: ClockTrust,
        boot: BootId,
        start: Option<u64>,
    ) -> Result<Self, NotAStart> {
        let start = match start {
            None => None,
            Some(0) => return Err(NotAStart),
            Some(start) => Some(i64::try_from(start).map_err(|_| NotAStart)?),
        };
        Ok(Self {
            clock,
            trust,
            boot,
            start,
        })
    }

    /// The stamp of an act that happens now.
    #[must_use]
    pub fn now(&self) -> Stamp {
        let Reading { moment, is_trusted } = self.trust.read(&self.clock);
        let since_origin = moment.monotonic().since_origin();
        Stamp {
            at_utc_us: micros(moment.civil()),
            clock_trusted: is_trusted,
            start: self.start,
            boot: self.boot.clone(),
            // The column holds 292 years.
            boot_ns: i64::try_from(since_origin.as_nanos()).unwrap_or(i64::MAX),
        }
    }
}

/// When one act happened: the time of day and whether it was trusted, the start of the node, and the reading of the
/// boot clock with the run that it belongs to.
///
/// Take it when the act happens. An act that goes ahead before it can be stored keeps its stamp with the change that
/// waits, and is [appended late](super::append_late) with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub(super) at_utc_us: i64,
    pub(super) clock_trusted: bool,
    pub(super) start: Option<i64>,
    pub(super) boot: BootId,
    pub(super) boot_ns: i64,
}

impl Stamp {
    /// The time of day as a column `_utc_us` has it, for a table that says when the act happened: microseconds since
    /// 1970, and negative before that.
    #[must_use]
    pub const fn at_utc_us(&self) -> i64 {
        self.at_utc_us
    }

    /// The reading of the boot clock, for an entry that says how long before it something was.
    #[must_use]
    pub const fn monotonic(&self) -> MonotonicTime {
        MonotonicTime::from_origin(Duration::from_nanos(self.boot_ns.unsigned_abs()))
    }
}

/// A number that no start of a node has. The first is 1, and the highest is that of the store's integers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAStart;

impl fmt::Display for NotAStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a start of the node has a number from 1 to {}", i64::MAX)
    }
}

impl Error for NotAStart {}

/// The microsecond since 1970 that `time` is in. It is negative before that: a clock that somebody has set can be
/// anywhere. A time that does not fit becomes the nearest one that does.
pub(super) fn micros(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_micros()).unwrap_or(i64::MAX),
        Err(before) => {
            let micros = before.duration().as_nanos().div_ceil(1000);
            i64::try_from(micros).map_or(i64::MIN, |micros| -micros)
        }
    }
}

/// The beginning of the microsecond `micros`. `None` when the operating system has no such time.
pub(super) fn time_of(micros: i64) -> Option<SystemTime> {
    let distance = Duration::from_micros(micros.unsigned_abs());
    if micros < 0 {
        UNIX_EPOCH.checked_sub(distance)
    } else {
        UNIX_EPOCH.checked_add(distance)
    }
}
