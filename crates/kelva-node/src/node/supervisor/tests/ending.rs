//! When the supervisor ends the process, on a clock that each test moves by hand.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Barrier;

use super::*;
use crate::node::Stopped;
use crate::node::aside::READ;
use crate::node::start::LONGEST_STEP;

/// One without a thread, so that the test makes each look.
pub fn by_hand(children: Children, exits: &Exits) -> Supervisor {
    Supervisor {
        children: Arc::new(Mutex::new(children)),
        clock: Clock::system(),
        exit: exits.door(),
        reporter: None,
        now: channel().0,
        looks: watch::channel(()).1,
    }
}

impl Watched {
    /// One look, `time` after the last one. The stop was asked for before it, or not.
    pub fn round_after(&mut self, time: Duration, is_asked: bool) -> Option<CoreFault> {
        self.clock.advance(time);
        let now = self.clock.clock().now().monotonic();
        self.children.round(now, || is_asked)
    }

    /// After how many looks in a row, a second apart, the process ends, and why. `None` when it does not after 1000.
    pub fn ends_after(&mut self, is_asked: bool) -> Option<(u64, CoreFault)> {
        (1..=1000).find_map(|looks| {
            let fault = self.round_after(SECOND, is_asked)?;
            Some((looks, fault))
        })
    }
}

fn specs_of_the_parts() -> [(Part, ChildSpec); 9] {
    [
        (Part::Store, specs::STORE),
        (Part::Driver, specs::DRIVER),
        (Part::Commands, specs::COMMANDS),
        (Part::Collection, specs::COLLECTION),
        (Part::Recorder, specs::RECORDER),
        (Part::Scan, specs::SCAN),
        (Part::Loader, specs::LOADER),
        (Part::StateWriter, specs::STATE_WRITER),
        (Part::Api, specs::API),
    ]
}

/// The first look takes the time from which a silence counts. A service is told as stalled, and that is all.
#[test]
fn a_silent_core_part_ends_the_process_after_ten_seconds_and_a_silent_service_never_does() {
    for (part, spec) in specs_of_the_parts() {
        let mut watched = Watched::new();
        let _silent = watched.watch(part, spec);
        assert_eq!(watched.round_after(SECOND, false), None);
        let is_core = spec.class == Class::Core;
        let expected = is_core.then_some((10, CoreFault::Silent(part)));
        assert_eq!(watched.ends_after(false), expected, "{part}");
        assert_eq!(watched.state(part), ChildState::Stalled, "{part}");
    }
}

/// The look that finds the part silent is the eleventh one. Asked for before the tenth, or between that and this one, the
/// stop goes first. After it the process is ending already.
#[test]
fn a_stop_goes_before_a_part_that_the_same_look_finds_silent_and_not_before_one_from_an_earlier_look()
 {
    let silent = Some(CoreFault::Silent(Part::Driver));
    for (asked_before, expected) in [(10, None), (11, None), (12, silent)] {
        let (mut watched, _silent) = Watched::with_driver();
        let mut rounds = (2..=100).map(|look| watched.round_after(SECOND, look >= asked_before));
        assert_eq!(rounds.find(Option::is_some).flatten(), expected);
        assert_eq!(watched.state(Part::Driver), ChildState::Stalled);
    }
}

/// How it ends is settled by the first of them.
#[test]
fn a_process_ends_once_and_by_one_of_the_supervisor_and_the_stop() {
    let failed = |part| {
        let mut watched = Watched::new();
        watched.children.failed = Some(part);
        watched
    };
    let mut watched = failed(Part::Scan);
    let ended = Some(CoreFault::Ended(Part::Scan));
    assert_eq!(watched.round_after(SECOND, false), ended);
    assert_eq!(watched.ends_after(false), None);

    let exits = Exits::default();
    // Nothing of the node is stopped any more, and nobody says that it has stopped.
    let ends_it = by_hand(watched.children, &exits);
    assert!(!ends_it.begins_to_stop() && !ends_it.has_stopped());

    let stopped = by_hand(failed(Part::Scan).children, &exits);
    assert!(stopped.begins_to_stop() && stopped.has_stopped());
    // A look that finds the limit over just then does nothing any more.
    let mut children = lock(&stopped.children);
    let stop = children.stop.as_mut().unwrap();
    stop.goes_on(specs::whole_stop(), false);
    assert!(stop.is_over());
    let now = Watched::new().clock.clock().now().monotonic();
    assert_eq!(children.round(now, || true), None);
}

/// The stop comes to its end at the very look that finds it over its limit. One of the two ends the process, and the
/// other one knows that it does not.
#[test]
fn a_stop_that_ends_at_the_look_that_would_end_it_ends_the_process_once() {
    let now = Watched::new().clock.clock().now().monotonic();
    let exits = Exits::default();
    for turn in 0..500 {
        let mut children = Children::default();
        let stop = children.stop.get_or_insert_default();
        stop.goes_on(specs::whole_stop(), false);
        let (node, both) = (by_hand(children, &exits), Barrier::new(2));
        let (fault, has_stopped) = thread::scope(|scope| {
            let looks = scope.spawn(|| {
                both.wait();
                // Whoever comes to the barrier last goes on first, and that is mostly this one.
                (0..turn).for_each(|_| std::hint::spin_loop());
                lock(&node.children).round(now, || true)
            });
            both.wait();
            let has_stopped = node.has_stopped();
            (looks.join().unwrap(), has_stopped)
        });
        let expected = (!has_stopped).then_some(CoreFault::StopTooLong(None));
        assert_eq!(fault, expected);
    }
}

/// The supervisor waits for the log then, for a second at most. When it fails there, whoever waits for it ends the process.
#[test]
fn a_stop_that_ends_while_the_supervisor_ends_the_process_does_not_go_on_to_an_end_of_its_own() {
    let exits = Exits::default();
    let after = |is_ending, looks| Stopped {
        supervisor: Some(Supervisor {
            looks,
            ..by_hand(
                Children {
                    is_ending,
                    ..Children::default()
                },
                &exits,
            )
        }),
        ..Stopped::default()
    };
    let (_is_there, looks) = watch::channel(());
    let _last = after(false, looks).process_ends();

    let (is_there, looks) = watch::channel(());
    let stopped = after(true, looks);
    thread::scope(|scope| {
        let ends = scope.spawn(|| catch_unwind(AssertUnwindSafe(|| stopped.process_ends())));
        thread::sleep(SECOND / 2);
        assert!(!ends.is_finished() && !exits.has_one());
        drop(is_there);
        assert!(ends.join().unwrap().is_err());
    });
    assert_eq!(exits.take(), [CoreFault::Unwatched]);
}

/// Nobody asked for it.
#[test]
fn a_stop_that_the_end_of_a_service_began_has_the_same_limit() {
    let mut watched = Watched::new();
    let _api = watched.watch(Part::Api, specs::API);
    let node = by_hand(watched.children, &Exits::default());
    let ended = Ended {
        part: Part::Api,
        cause: "a bug".to_owned(),
    };
    assert!(!node.ended_unasked(&ended));
    watched.children = std::mem::take(&mut *lock(&node.children));
    assert_eq!(watched.round_after(SECOND, false), None);
    let whole = specs::whole_stop().as_secs();
    let expected = Some((whole, CoreFault::StopTooLong(None)));
    assert_eq!(watched.ends_after(false), expected);
}

/// Every step takes all of its time. The supervisor leaves the stop alone until its last line, and for ten seconds more.
#[test]
fn a_stop_is_ended_ten_seconds_after_the_last_line_that_the_slowest_one_has() {
    for (is_starting, wait) in [(false, Duration::ZERO), (true, LONGEST_STEP)] {
        let mut watched = Watched::new();
        watched.children.is_starting = is_starting;
        // The one that sees the request.
        assert_eq!(watched.round_after(SECOND, true), None);
        let steps: Duration = specs::STEPS.into_iter().map(specs::stop_limit).sum();
        let last_line = wait + steps + READ + specs::LAST_WORK + specs::LAST_LINES;
        for part in specs::STEPS {
            watched.children.stopping = Some(part);
        }
        for _ in 0..last_line.as_secs() + 9 {
            assert_eq!(watched.round_after(SECOND, true), None);
        }
        let fault = watched.round_after(SECOND, true);
        assert_eq!(fault, Some(CoreFault::StopTooLong(Some(Part::Store))));
    }
}

/// The step of the start may take less than it is given. The stop has its whole time from when it begins.
#[test]
fn a_stop_that_was_asked_for_during_the_start_counts_from_when_it_begins() {
    let mut watched = Watched::new();
    watched.children.is_starting = true;
    for _ in 0..6 {
        assert_eq!(watched.round_after(SECOND, true), None);
    }
    watched.children.is_starting = false;
    let whole = specs::whole_stop().as_secs();
    let expected = Some((whole, CoreFault::StopTooLong(None)));
    assert_eq!(watched.ends_after(true), expected);
}

/// A machine that sleeps in the middle of a stop has its steps sleep as well.
#[test]
fn a_stop_is_not_ended_because_the_machine_slept() {
    let mut watched = Watched::new();
    assert_eq!(watched.round_after(SECOND, true), None);
    assert_eq!(watched.round_after(24 * 3600 * SECOND, true), None);
    let whole = specs::whole_stop().as_secs();
    let ends_after = watched.ends_after(true).map(|(looks, _)| looks);
    assert_eq!(ends_after, Some(whole - 1));
}

/// Whoever reads the log has to know what failed, and that it is to be started again.
#[test]
fn each_reason_for_the_end_of_the_process_has_one_line_that_says_what_to_do() {
    let part = "ERROR the node cannot go on without a part that failed, so it ends now and keeps its claims; \
                start it again";
    let stop = "ERROR the stop does not come to its end, so the node ends now and keeps the claims that are \
                left; start it again";
    let whole = specs::whole_stop().as_secs();
    let answers = "core_runtime_answers=true service_runtime_answers=false core_runtime_late_ms=0 service_runtime_late_ms=31000";
    for (fault, expected) in [
        (
            CoreFault::Silent(Part::Commands),
            format!("{part} part=command authority cause=\"silent\" {answers}"),
        ),
        (
            CoreFault::Ended(Part::Scan),
            format!("{part} part=scan thread cause=\"ended_unasked\" {answers}"),
        ),
        (
            CoreFault::StopTooLong(Some(Part::Api)),
            format!("{stop} part=API limit_s={whole} {answers}"),
        ),
        (
            CoreFault::StopTooLong(None),
            format!("{stop} limit_s={whole} {answers}"),
        ),
    ] {
        let log = Log::new();
        fault.tell(Seen {
            core_answers: Some(true),
            services_answer: Some(false),
            core_is_silent: false,
            core_late_ms: Some(0),
            services_late_ms: Some(31_000),
        });
        assert_eq!(log.with(""), [expected]);
    }
}
