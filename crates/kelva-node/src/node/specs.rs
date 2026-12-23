//! How each part of the node is supervised, and why it has the time that it has to stop.
//!
//! All of them but the loader are core. When one of them ends, the node stops, and for the loader that is so until services
//! are started again in place (AIO-756).

use std::time::Duration;

use kelva_base::supervision::ChildSpec;

use super::Part;

/// The stop has a step more than there are parts, for its own entry in the journal. What waits is stored before it, and
/// the last try at that begins within a second. Another connection, such as that of a part that was given up, can keep
/// the store busy for five seconds, for this try and for the one of the stop's entry. A dead disk never answers.
const JOURNAL: Duration = Duration::from_secs(12);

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

/// It stores what waits. The limit covers the try that runs and one last one. For each of them another connection can keep
/// the store busy for five seconds, and then its change may hold the lock for
/// [two seconds](kelva_base::store::SERVICE_LIMIT).
///
/// There can be more tries that wait: when the recorder has as many events as it may keep and more is in the queue, or when
/// it gets its session only at the stop. Then the limit ends the step, and what is not stored when the process ends is
/// lost.
pub(super) const RECORDER: ChildSpec = core(15);

/// It finishes one frame, which takes microseconds.
pub(super) const SCAN: ChildSpec = core(3);

/// At its turn no rule runs any more, so nobody needs the engine that it is at, and it holds nothing on the equipment or in
/// the store. One that has no order ends at once, and one engine takes milliseconds. So a stop does not wait for a program
/// that hangs it.
pub(super) const LOADER: ChildSpec = ChildSpec::service(Duration::from_secs(1));

/// It ends by itself within ten seconds: five for the requests that run and five for a disk that hangs.
pub(super) const API: ChildSpec = core(12);

/// How long the step of `part` in the stop may take.
pub(super) const fn stop_limit(part: Part) -> Duration {
    let spec = match part {
        Part::Api => API,
        Part::Scan => SCAN,
        Part::Loader => LOADER,
        Part::Recorder => RECORDER,
        Part::Commands => COMMANDS,
        Part::Driver => DRIVER,
        Part::Collection => COLLECTION,
        Part::Journal => return JOURNAL,
        Part::Store => STORE,
    };
    spec.stop_limit
}

#[cfg(test)]
mod tests {
    use kelva_base::store::{BUSY_TIMEOUT, SERVICE_LIMIT};
    use kelva_base::supervision::{ROUND, RestartRule};

    use super::*;
    use crate::node::entries::LAST_TRY;

    /// One try at the store is one piece of work, and an idle wait may come after it.
    #[test]
    fn a_part_that_waits_for_a_busy_store_and_then_for_work_is_not_stalled() {
        for spec in [STORE, DRIVER, COMMANDS, COLLECTION, RECORDER, SCAN, API] {
            assert!(BUSY_TIMEOUT + ROUND < spec.stall_limit, "{spec:?}");
            // The node stops when one of them ends.
            assert_eq!(spec.restart_rule, RestartRule::Never);
        }
        assert_eq!(LOADER.restart_rule, RestartRule::Always);
        assert_eq!(LOADER.stall_limit, Duration::from_secs(30));
    }

    /// The module above has the same table.
    #[test]
    fn each_step_of_the_stop_has_its_time_and_two_tries_at_a_busy_store_fit_where_there_are_two() {
        let steps = [
            (Part::Api, 12),
            (Part::Scan, 3),
            (Part::Recorder, 15),
            (Part::Commands, 182),
            (Part::Driver, 5),
            (Part::Collection, 2),
            (Part::Loader, 1),
            (Part::Journal, 12),
            (Part::Store, 5),
        ];
        for (part, seconds) in steps {
            assert_eq!(stop_limit(part), Duration::from_secs(seconds), "{part}");
        }
        // SQLite waits a little longer than it is told to.
        let a_try = BUSY_TIMEOUT + Duration::from_millis(300);
        // The guard gives the change of a service its own time after that.
        assert!(stop_limit(Part::Recorder) > 2 * (a_try + SERVICE_LIMIT));
        assert!(stop_limit(Part::Journal) > LAST_TRY + 2 * a_try);
        let whole = steps.iter().map(|(_, seconds)| seconds).sum::<u64>();
        assert!(whole < 4 * 60);
    }
}
