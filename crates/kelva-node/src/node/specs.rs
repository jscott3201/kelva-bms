//! How each part of the node is supervised, and why it has the time that it has to stop.
//!
//! The recorder, the loader, the state writer and the API are services, and all others are core. A service is started again
//! in place when it fails, and [parked](super::supervisor) when it fails too often. The API never is.

use std::time::Duration;

use kelva_base::supervision::{ChildSpec, Class};
use kelva_runtime::state_writer;

use super::Part;
use super::aside::READ;

/// The stop has a step more than there are parts, for its own entry in the journal. What waits is stored before it, and
/// the last try at that begins within a second. Another connection, such as that of a part that was given up, can keep
/// the store busy for five seconds, for this try and for the one of the stop's entry. A dead disk never answers.
const JOURNAL: Duration = Duration::from_secs(12);

/// How long work has after the last step of a stop that was given up there, such as a call to a disk that hangs. Nothing
/// but such work is left then, and it ends with the process.
pub const LAST_WORK: Duration = Duration::from_secs(2);

/// How long the last lines of the log have to get out before the process ends.
pub const LAST_LINES: Duration = Duration::from_secs(1);

/// How much longer than all of that a stop may take before it counts as one that never ends.
const MARGIN: Duration = Duration::from_secs(10);

const fn core(stop_limit: u64) -> ChildSpec {
    ChildSpec::core(Duration::from_secs(stop_limit))
}

const fn service(stop_limit: u64) -> ChildSpec {
    ChildSpec::service(Duration::from_secs(stop_limit))
}

/// Nothing of it runs that could fall silent, so it has no heartbeat. The parts that write to it have one. At the stop
/// the last connection empties the log into the file.
pub(super) const STORE: ChildSpec = core(5);

pub(super) const DRIVER: ChildSpec = core(5).on_its_runtime();

/// The releases have all of it but the two seconds that the path has to end, and the two of the last look at the ledger.
/// They are given up before, unless claims go on ending. Each takes its turn, and half a second of it: five requests, at
/// the ten in a second that the driver allows itself. What is left of it is for a disk that does not take the ends.
pub(super) const COMMANDS: ChildSpec = core(184).on_its_runtime();

/// It ends with the driver.
pub(super) const COLLECTION: ChildSpec = core(2).on_its_runtime();

/// It stores what waits, and has all of the limit for that but the [two seconds](super::aside::READ) in which the node
/// counts what is left. That covers the try that runs and one last one. For each of them another connection can keep the
/// store busy for five seconds, and then its change may hold the lock for
/// [two seconds](kelva_base::store::SERVICE_LIMIT).
///
/// There can be more tries that wait: when the recorder has as many events as it may keep and more is in the queue, or when
/// it gets its session only at the stop. Then the limit ends the step, and what is not stored when the process ends is
/// lost.
pub(super) const RECORDER: ChildSpec = service(17);

/// It finishes one frame, which takes microseconds.
pub(super) const SCAN: ChildSpec = core(3);

/// At its turn no rule runs any more, so nobody needs the engine that it is at, and it holds nothing on the equipment or in
/// the store. One that has no order ends at once, and one engine takes milliseconds. So a stop does not wait for a program
/// that hangs it.
pub(super) const LOADER: ChildSpec = service(1);

/// It gives each change one try, and begins none that could end after this. The releases wait for it, so the limit is short: what
/// it cannot store costs a fault rule a fresh start and nothing else.
pub(super) const STATE_WRITER: ChildSpec = ChildSpec::service(state_writer::STOP_LIMIT);

/// It ends by itself within ten seconds: five for the requests that run and five for a disk that hangs.
///
/// It is started again however often it fails, because without it nobody could see a point, release an override or trip a
/// stop switch. Three starts of it may hang before the next one waits until one of them ends.
pub(super) const API: ChildSpec = ChildSpec {
    restart_limit: None,
    hanging_limit: 3,
    ..service(12).on_its_runtime()
};

/// The specification of `part`. The entry of the stop has none, because it is no part.
const fn of(part: Part) -> Option<ChildSpec> {
    Some(match part {
        Part::Api => API,
        Part::Scan => SCAN,
        Part::Loader => LOADER,
        Part::StateWriter => STATE_WRITER,
        Part::Recorder => RECORDER,
        Part::Commands => COMMANDS,
        Part::Driver => DRIVER,
        Part::Collection => COLLECTION,
        Part::Store => STORE,
        Part::Journal => return None,
    })
}

/// What becomes of the node when `part` fails.
pub(super) fn class(part: Part) -> Class {
    of(part).map_or(Class::Core, |spec| spec.class)
}

/// How long the step of `part` in the stop may take.
pub(super) fn stop_limit(part: Part) -> Duration {
    of(part).map_or(JOURNAL, |spec| spec.stop_limit)
}

/// The steps of a stop, in their order. A part that is missing here is one that the limit of the whole stop does not count.
pub(super) const STEPS: [Part; 10] = [
    Part::Api,
    Part::Scan,
    Part::StateWriter,
    Part::Recorder,
    Part::Commands,
    Part::Driver,
    Part::Collection,
    Part::Loader,
    Part::Journal,
    Part::Store,
];

/// How long a whole stop may take, up to the last line of the log. The supervisor ends the process after that. It is
/// about four minutes.
pub(super) fn whole_stop() -> Duration {
    whole_of(stop_limit)
}

/// The same for steps that have these limits.
fn whole_of(limit: impl Fn(Part) -> Duration) -> Duration {
    let steps: Duration = STEPS.into_iter().map(limit).sum();
    // The one read after the steps is that of the last lines about what the node uses.
    steps + READ + LAST_WORK + LAST_LINES + MARGIN
}

#[cfg(test)]
mod tests {
    use kelva_base::settings::{self, Place, Value, ValueType};
    use kelva_base::store::{BUSY_TIMEOUT, SERVICE_LIMIT};
    use kelva_base::supervision::{BackOff, ROUND, RestartLimit, RestartRule, RunsOn};

    use kelva_faults::recorder::STOP_LIMIT;

    use super::*;
    use crate::node::entries::LAST_TRY;

    /// One try at the store is one piece of work, and an idle wait may come after it.
    #[test]
    fn a_part_that_waits_for_a_busy_store_and_then_for_work_is_not_stalled() {
        for spec in STEPS.into_iter().filter_map(of) {
            assert!(BUSY_TIMEOUT + ROUND < spec.stall_limit, "{spec:?}");
        }
    }

    /// The supervisor passes over a service on the runtime of the services while that does nothing. A thread that hangs is none
    /// of those, and no core part ever is: its class says that it has the other runtime.
    #[test]
    fn each_part_that_is_a_task_says_so_and_only_the_api_is_on_the_runtime_of_the_services() {
        let tasks = |class: Class| {
            let runs_there = move |part: &Part| {
                of(*part).is_some_and(|it| it.runs_on == RunsOn::ItsRuntime && it.class == class)
            };
            STEPS.into_iter().filter(runs_there).collect::<Vec<_>>()
        };
        let core = [Part::Commands, Part::Driver, Part::Collection];
        assert_eq!(tasks(Class::Core), core);
        assert_eq!(tasks(Class::Service), [Part::Api]);
    }

    /// A disk may hold the recorder up for as long as one stop gives it, and that is no stall.
    #[test]
    fn every_service_is_started_again_and_only_the_api_has_no_limit_for_that() {
        for part in STEPS.into_iter().filter(|part| of(*part).is_some()) {
            let spec = of(part).unwrap();
            let services = [Part::Recorder, Part::Loader, Part::StateWriter, Part::Api];
            let (class, restart_rule, seconds) = if services.contains(&part) {
                (Class::Service, RestartRule::Always, 30)
            } else {
                (Class::Core, RestartRule::Never, 10)
            };
            let expected = (class, restart_rule, Duration::from_secs(seconds));
            assert_eq!((spec.class, spec.restart_rule, spec.stall_limit), expected);
            let is_never_parked = spec.restart_limit.is_none() && spec.class == Class::Service;
            assert_eq!(is_never_parked, part == Part::Api);
            assert_eq!(spec.hanging_limit, if is_never_parked { 3 } else { 2 });
        }
        assert!(RECORDER.stop_limit < RECORDER.stall_limit);
    }

    /// They come from the settings register. Another default there changes how every node judges its services.
    #[test]
    fn a_service_may_be_silent_for_30_s_and_has_three_restarts_in_ten_minutes_after_1_to_60_s() {
        let back_off = BackOff {
            first: Duration::from_secs(1),
            longest: Duration::from_secs(60),
        };
        let limit = RestartLimit {
            restarts: 3,
            window: Duration::from_secs(600),
        };
        for (spec, restart_limit) in [
            (RECORDER, Some(limit)),
            (LOADER, Some(limit)),
            (STATE_WRITER, Some(limit)),
            // It is only told by it.
            (API, None),
        ] {
            let figures = (spec.stall_limit, spec.back_off, spec.restart_limit);
            assert_eq!(figures, (Duration::from_secs(30), back_off, restart_limit));
        }
        assert_eq!(RestartLimit::OF_A_SERVICE, limit);
    }

    /// The settings register is in the bottom crate, which knows no part. So it names one as the journal does, and a name that
    /// no service has would give the bounds of the others to the part that was meant.
    #[test]
    fn each_part_with_bounds_of_its_own_in_the_settings_register_is_a_service() {
        let mut named = Vec::new();
        for declared in settings::ALL {
            match declared.value {
                ValueType::Duration(it) => named.extend(it.narrower.iter().map(|it| it.part)),
                ValueType::Count(it) => named.extend(it.narrower.iter().map(|it| it.part)),
                ValueType::Text(_) => {}
            }
        }
        assert_eq!(named, [Part::Api.code(), Part::Recorder.code()]);
        for name in named {
            let part = Part::ALL.into_iter().find(|it| it.code() == name).unwrap();
            assert_eq!(class(part), Class::Service, "{part}");
        }
    }

    /// A stall limit that is no longer than its stop would give up a recorder that a disk holds up at a stop.
    #[test]
    fn no_stall_limit_that_may_be_set_for_the_recorder_is_as_short_as_its_stop() {
        let stall_limit = settings::SERVICE_STALL_LIMIT.declaration();
        let at_its_stop = Value::Duration(RECORDER.stop_limit);
        let recorder = Place::Part(Part::Recorder.code());
        let refused = stall_limit.check(recorder, at_its_stop).unwrap_err();
        assert_eq!(refused.code(), "setting_out_of_bounds");
        assert_eq!(stall_limit.check(Place::Node, at_its_stop), Ok(at_its_stop));
    }

    /// The supervisor takes its limit from the steps, so one that gets more time later moves it.
    #[test]
    fn the_whole_stop_may_take_as_long_as_its_steps_and_the_last_lines_and_ten_seconds() {
        let steps: Duration = STEPS.into_iter().map(stop_limit).sum();
        assert_eq!(whole_stop(), steps + Duration::from_secs(2 + 2 + 1 + 10));
        assert_eq!(whole_stop(), Duration::from_secs(264));
        for longer in STEPS {
            let more = |part| u32::from(part == longer) * Duration::from_secs(7);
            let whole = whole_of(|part| stop_limit(part) + more(part));
            assert_eq!(whole, whole_stop() + Duration::from_secs(7), "{longer}");
        }
    }

    /// The module above has the same table.
    #[test]
    fn each_step_of_the_stop_has_its_time_and_two_tries_at_a_busy_store_fit_where_there_are_two() {
        let steps = [
            (Part::Api, 12),
            (Part::Scan, 3),
            (Part::StateWriter, 8),
            (Part::Recorder, 17),
            (Part::Commands, 184),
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
        assert!(stop_limit(Part::Recorder) - READ > 2 * (a_try + SERVICE_LIMIT));
        // The recorder says nothing at its end that it has no time left for.
        assert_eq!(stop_limit(Part::Recorder) - READ, STOP_LIMIT);
        assert!(stop_limit(Part::Journal) > LAST_TRY + 2 * a_try);
        assert_eq!(steps.map(|(part, _)| part), STEPS);
    }
}
