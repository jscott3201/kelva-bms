//! What the looks make of the two runtimes, on a clock that each test moves by hand. The test marks for the runtime of the
//! core, and says what became of the wake-ups on that of the services.

use tokio::task::yield_now;
use tokio::time::sleep;

use super::*;
use crate::node::supervisor::judged::{Beat, Judged};

/// The runtime of the services in time, and two ways not to be. Neither is an excuse for the core.
const SERVICES: [Answer; 3] = [Answer::InTime, Answer::Nothing, Answer::Late];

const NOTHING: &str = "the runtime of the services does nothing any more";
const GOES_ON: &str = "the runtime of the services goes on";
const LATE: &str = "the runtime of the services does everything late";

impl Watched {
    /// Adds the two runtimes. Gives the heartbeat of the core and that of the services.
    fn with_two_runtimes(&mut self) -> [Heartbeat; 2] {
        let beats = [Heartbeat::default(), Heartbeat::default()];
        let Judged { core, services, .. } = &mut self.children.runtimes;
        [*core, *services] = beats.each_ref().map(|beat| Some(Beat::of(beat)));
        assert_eq!(self.round_after(SECOND, false), None);
        beats
    }

    /// So many looks a second apart, before which the runtime of the services did this. The process goes on.
    fn services_do(&mut self, answer: Answer, looks: u32) {
        self.children.answers.services = Some(answer);
        for _ in 0..looks {
            assert_eq!(self.round_after(SECOND, false), None);
        }
    }
}

/// It never marked, so the silence counts from its start on. Neither the steps of a start, which have a limit of their own,
/// nor services that are silent as well keep it from that.
#[test]
fn a_core_runtime_that_is_silent_for_ten_seconds_ends_the_process_whatever_else_goes_on() {
    let cases = SERVICES.map(|services| [(true, services), (false, services)]);
    for (is_starting, services) in cases.into_iter().flatten() {
        let mut watched = Watched::new();
        watched.children.is_starting = is_starting;
        watched.children.answers.services = Some(services);
        let [core, _services] = watched.with_two_runtimes();
        for _ in 1..10 {
            assert_eq!(watched.round_after(SECOND, false), None);
        }
        // Just in time.
        core.mark();
        assert_eq!(watched.round_after(SECOND, false), None);
        // A machine that slept had it sleep as well.
        assert_eq!(watched.round_after(24 * 3600 * SECOND, false), None);
        let expected = Some((9, CoreFault::CoreRuntime));
        assert_eq!(watched.ends_after(false), expected, "{services:?}");
    }
}

/// The stop is asked for before the look that finds the runtime silent for too long, or in that look. The releases may still
/// come through, and the limit of the stop is what ends one that hangs.
#[test]
fn a_silent_core_runtime_ends_no_process_that_stops() {
    for asked_before in [2, 10, 11] {
        let mut watched = Watched::new();
        let _silent = watched.with_two_runtimes();
        for look in 2..=100 {
            assert_eq!(watched.round_after(SECOND, look >= asked_before), None);
        }
        let ended = watched.ends_after(true).map(|(_, fault)| fault);
        assert_eq!(ended, Some(CoreFault::StopTooLong(None)));
    }
}

/// The part marked last so many seconds before the runtime did. When both are over their limit in the same look, the line has
/// the part, which says more.
#[test]
fn the_line_of_a_silent_part_names_the_core_runtime_when_that_was_silent_for_five_seconds() {
    for seconds_before in 0..10 {
        let (mut watched, driver) = Watched::with_driver();
        let [core, _services] = watched.with_two_runtimes();
        driver.mark();
        for _ in 0..=seconds_before {
            core.mark();
            assert_eq!(watched.round_after(SECOND, false), None);
        }
        let (_, fault) = watched.ends_after(false).unwrap();
        assert_eq!(fault, CoreFault::Silent(Part::Driver), "{seconds_before}");
        let log = Log::new();
        fault.tell(watched.children.runtimes.seen(Answers::default()));
        let silent_for = 10 - seconds_before;
        let named = log.with("part=driver cause=\"silent\" also_silent=\"core_runtime\"");
        assert_eq!(named.len(), usize::from(silent_for >= 5), "{silent_for}");
        let late = format!("core_runtime_late_ms={}", 1000 * (silent_for - 1));
        assert_eq!(log.with(&late).len(), 1, "{late}: {:?}", log.with(""));
    }
}

/// With one runtime silent or both, no part of the core is passed over: it is the part that is over its limit first here.
#[test]
fn a_core_part_is_judged_while_the_core_runtime_does_nothing_and_whatever_that_of_the_services_does()
 {
    for services in SERVICES {
        let (mut watched, _silent) = Watched::with_driver();
        let _marks_no_more = watched.with_two_runtimes();
        watched.children.answers = Answers {
            core: Some(Answer::Nothing),
            services: Some(services),
        };
        let ended = watched.ends_after(false).map(|(_, fault)| fault);
        assert_eq!(ended, Some(CoreFault::Silent(Part::Driver)), "{services:?}");
    }
}

/// The heartbeat of the services is silent all the time, and nothing goes by that.
#[test]
fn services_whose_runtime_does_nothing_for_thirty_seconds_have_one_line_and_one_more_when_it_goes_on()
 {
    let log = Log::new();
    let told = |words| log.with(words).len();
    let mut watched = Watched::new();
    let _silent = watched.with_two_runtimes();
    watched.children.runtimes.core = None;
    // One that is only busy.
    watched.services_do(Answer::InTime, 100);
    for time in 1..=2 {
        watched.services_do(Answer::Nothing, 29);
        assert_eq!((told(NOTHING), told(GOES_ON)), (time - 1, time - 1));
        watched.services_do(Answer::Nothing, 1);
        assert_eq!((told(NOTHING), told(GOES_ON)), (time, time - 1));
        watched.services_do(Answer::Nothing, 1000);
        assert_eq!((told(NOTHING), told(GOES_ON)), (time, time - 1));
        watched.services_do(Answer::InTime, 1);
        assert_eq!((told(NOTHING), told(GOES_ON)), (time, time));
    }
    assert_eq!(told(LATE), 0);
    let line = &log.with(NOTHING)[0];
    assert!(
        line.starts_with("ERROR") && line.contains("silent_s=30"),
        "{line}"
    );
    assert!(
        line.contains("a restart of the node brings the API back"),
        "{line}"
    );
}

/// Any wake-up that runs ends the silence, and only the last one has the services judged again.
#[test]
fn services_whose_runtime_does_everything_late_have_one_warning_until_they_are_judged_again() {
    // Whether it does everything late, or nothing in most of the looks.
    for nothing in [0, 1, 20] {
        let log = Log::new();
        let told = |words| log.with(words).len();
        let mut watched = Watched::new();
        let _beats = watched.with_two_runtimes();
        watched.children.runtimes.core = None;
        for time in 1..=2 {
            for look in 1..=1000 {
                let is_late = look % (nothing + 1) == 0;
                let answer = if is_late {
                    Answer::Late
                } else {
                    Answer::Nothing
                };
                watched.services_do(answer, 1);
                let expected = if look < 30 { time - 1 } else { time };
                assert_eq!(told(LATE), expected, "{nothing} {look}");
            }
            watched.services_do(Answer::InTime, 1);
        }
        assert_eq!((told(NOTHING), told(GOES_ON)), (0, 0), "{nothing}");
        let line = &log.with(LATE)[0];
        assert!(
            line.contains("WARN") && line.contains("late_s=30"),
            "{line}"
        );
    }
}

/// It is late when it goes on, and the API was not judged for long by then.
#[test]
fn a_runtime_that_goes_on_late_is_told_as_both() {
    let log = Log::new();
    let mut watched = Watched::new();
    let _beats = watched.with_two_runtimes();
    watched.children.runtimes.core = None;
    watched.services_do(Answer::Nothing, 40);
    watched.services_do(Answer::Late, 1);
    let told = [NOTHING, GOES_ON, LATE].map(|words| log.with(words).len());
    assert_eq!(told, [1, 1, 1]);
}

/// There is nothing to do then but to wait for the stop.
#[test]
fn a_node_that_stops_says_nothing_of_the_runtime_of_its_services() {
    for answer in [Answer::Nothing, Answer::Late] {
        let log = Log::new();
        let mut watched = Watched::new();
        let _beats = watched.with_two_runtimes();
        watched.children.answers.services = Some(answer);
        for _ in 0..100 {
            assert_eq!(watched.round_after(SECOND, true), None);
        }
        assert_eq!(log.with("the runtime of the services"), [""; 0]);
    }
}

/// The clock of the node says how late it was.
#[tokio::test(start_paused = true)]
async fn the_heartbeat_of_a_runtime_says_how_late_it_was_and_ends_with_the_supervisor() {
    let clock = SimulatedClock::starting_at(std::time::UNIX_EPOCH);
    let (core, services) = (
        CoreRuntime::of_this_task(),
        ServiceRuntime::of(Handle::current()),
    );
    let (mut judged, beats) = Judged::start(&clock.clock(), &core, &services);
    sleep(SECOND / 2).await;
    for late in [0, 3, 0] {
        clock.advance((1 + late) * SECOND);
        sleep(SECOND).await;
        // It has marked in between.
        judged.look(20 * SECOND, None);
        let seen = judged.seen(Answers::default());
        let expected = Some(1000 * u64::from(late));
        let both = (seen.core_late_ms, seen.services_late_ms);
        assert_eq!(both, (expected, expected));
        assert!(!judged.core_is_over_its_limit());
    }
    let tasks = || Handle::current().metrics().num_alive_tasks();
    assert_eq!(tasks(), 2);
    drop(beats);
    yield_now().await;
    assert_eq!(tasks(), 0);
}
