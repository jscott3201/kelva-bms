//! How each part of the node is supervised, and why it has the time that it has to stop.
//!
//! All of them are core: when one of them ends, the node stops.

use std::time::Duration;

use kelva_base::supervision::ChildSpec;

const fn core(stop_limit: u64) -> ChildSpec {
    ChildSpec::core(Duration::from_secs(stop_limit))
}

/// Nothing of it runs that could fall silent, so it has no heartbeat. The parts that write to it have one. At the stop
/// the last connection empties the log into the file.
pub(super) const STORE: ChildSpec = core(5);

pub(super) const DRIVER: ChildSpec = core(5);

/// The releases have all of it but the two seconds that the path has to end. They are given up before, unless claims go
/// on ending. Each takes its turn, and half a second of it: five requests, at the ten in a second that the driver allows
/// itself. What is left of it is for a disk that does not take the ends.
pub(super) const COMMANDS: ChildSpec = core(182);

/// It ends with the driver.
pub(super) const COLLECTION: ChildSpec = core(2);

/// It stores what waits. Another connection can keep the store busy for five seconds, for the try that runs and for the
/// last one.
pub(super) const RECORDER: ChildSpec = core(12);

/// It finishes one frame, which takes microseconds.
pub(super) const SCAN: ChildSpec = core(3);

/// It ends by itself within ten seconds: five for the requests that run and five for a disk that hangs.
pub(super) const API: ChildSpec = core(12);

#[cfg(test)]
mod tests {
    use kelva_base::store::BUSY_TIMEOUT;
    use kelva_base::supervision::{ROUND, RestartRule};

    use super::*;

    /// One try at the store is one piece of work, and an idle wait may come after it.
    #[test]
    fn a_part_that_waits_for_a_busy_store_and_then_for_work_is_not_stalled() {
        for spec in [STORE, DRIVER, COMMANDS, COLLECTION, RECORDER, SCAN, API] {
            assert!(BUSY_TIMEOUT + ROUND < spec.stall_limit, "{spec:?}");
            // The node stops when one of them ends.
            assert_eq!(spec.restart_rule, RestartRule::Never);
        }
    }
}
