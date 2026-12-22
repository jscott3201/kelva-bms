//! When an act happened, by both clocks, and in which start of the node.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::clock::{BootId, Clock};

/// Stamps the acts of one start of the node.
///
/// Nothing else makes a [`Stamp`], so no caller says what time it was or whether the clock was right.
#[derive(Clone, Debug)]
pub struct Stamps {
    clock: Clock,
    boot: BootId,
    start: Option<i64>,
}

impl Stamps {
    /// The stamps of the start with the number `start`, which the store has [counted](crate::store::start::raise).
    /// It is `None` only for a step of the command line tool that writes while no node runs.
    ///
    /// `boot` is the run of the boot clock that `clock` reads.
    #[must_use]
    pub fn new(clock: Clock, boot: BootId, start: Option<u64>) -> Self {
        // The store counts no higher than its integers go.
        let start = start.map(|start| i64::try_from(start).unwrap_or(i64::MAX));
        Self { clock, boot, start }
    }

    /// The stamp of an act that happens now.
    #[must_use]
    pub fn now(&self) -> Stamp {
        let now = self.clock.now();
        let since_origin = now.monotonic().since_origin();
        Stamp {
            at_utc_us: micros(now.civil()),
            // Nothing in the node can tell yet whether the time of day is right (AIO-83).
            clock_trusted: false,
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
