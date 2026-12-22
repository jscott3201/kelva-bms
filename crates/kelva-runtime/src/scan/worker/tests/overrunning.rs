//! Which frames count as overruns, and what the log says of them.

use proptest::prelude::*;

use super::*;
use crate::tests::log_lines::Log;

/// An instance: its name, its period in seconds, and which of its frames take how many seconds. The others
/// take no time.
type Runs = (&'static str, u64, &'static [(usize, u64)]);

/// A thread with these instances. They are added in this order, and all start at 0 s.
fn with(instances: &[Runs]) -> Simulated {
    let mut thread = Simulated::new();
    for &(name, period, slow) in instances {
        thread.add(name, period, move |frame| {
            let slow = slow.iter().find(|(at, _)| *at == frame);
            slow.map_or(0, |(_, seconds)| *seconds)
        });
    }
    thread
}

/// One history of a thread, and what it has to count.
struct Case {
    what: &'static str,
    instances: &'static [Runs],
    /// From when to when the machine is suspended.
    asleep: Option<(u64, u64)>,
    overruns: u64,
    /// The frames that were skipped, of all instances together.
    skipped: u64,
}

const CASES: &[Case] = &[
    Case {
        what: "a frame from 5 s to 17 s: the end of it counts, and what it cost does not count again",
        instances: &[("slow", 5, &[(1, 12)])],
        asleep: None,
        overruns: 1,
        skipped: 1,
    },
    Case {
        what: "a frame that ends on the next instant costs none, and has overrun",
        instances: &[("slow", 5, &[(1, 5)])],
        asleep: None,
        overruns: 1,
        skipped: 0,
    },
    Case {
        what: "a frame that ends before the next instant",
        instances: &[("slow", 5, &[(1, 4)])],
        asleep: None,
        overruns: 0,
        skipped: 0,
    },
    Case {
        what: "short frames behind a neighbour that takes 12 s: each lost the instant at 5 s, and at the end \
               of neither the next one was due",
        instances: &[
            ("short", 5, &[]),
            ("other", 5, &[]),
            ("slow", 60, &[(0, 12)]),
        ],
        asleep: None,
        overruns: 2,
        skipped: 2,
    },
    Case {
        what: "a short frame behind a neighbour that takes 7 s is 2 s late and lost nothing",
        instances: &[("short", 5, &[]), ("slow", 60, &[(0, 7)])],
        asleep: None,
        overruns: 0,
        skipped: 0,
    },
    Case {
        what: "a frame that lost an instant before it and passes one itself is one frame",
        instances: &[("both", 5, &[(1, 4)]), ("slow", 60, &[(0, 12)])],
        asleep: None,
        overruns: 1,
        skipped: 1,
    },
    Case {
        what: "a suspend of an hour",
        instances: &[("one", 5, &[]), ("other", 1, &[])],
        asleep: Some((7, 3607)),
        overruns: 0,
        skipped: 719 + 3599,
    },
    Case {
        what: "a suspend that ends on an instant: the one before was lost asleep",
        instances: &[("one", 5, &[])],
        asleep: Some((7, 15)),
        overruns: 0,
        skipped: 1,
    },
    Case {
        what: "the first frame after a suspend takes 12 s, and its neighbour loses more behind it",
        instances: &[("slow", 5, &[(2, 12)]), ("short", 5, &[])],
        asleep: Some((7, 3607)),
        overruns: 2,
        skipped: 719 + 721 + 1,
    },
    Case {
        what: "an instant that came asleep, and was lost at work",
        instances: &[("slow", 5, &[(2, 7)]), ("short", 10, &[])],
        asleep: Some((8, 15)),
        overruns: 2,
        skipped: 1 + 1,
    },
];

#[test]
fn a_frame_overruns_when_its_instance_loses_an_instant_while_the_thread_is_at_work() {
    for case in CASES {
        let thread = with(case.instances);
        let meter = thread.meter.clone();
        let until = case.asleep.map_or(0, |(_, woken)| woken) + 50;
        let frames = thread.run(until, case.asleep);
        let skipped: u64 = frames.iter().map(|(_, frame)| frame.skipped).sum();
        let counted = (meter.overruns(), skipped);
        assert_eq!(counted, (case.overruns, case.skipped), "{}", case.what);
        assert_eq!(meter.starts().iter().sum::<u64>(), frames.len() as u64);
    }
}

#[test]
fn what_an_instance_lost_before_the_thread_had_it_is_no_overrun() {
    // It was started at 0 s and lay somewhere until 23 s. The thread is at work since 20 s.
    let mut thread = Simulated::new();
    let lying = Instance::start(thread.table.bound_at(1), thread.table.now());
    thread.table.clock.advance(seconds(20));
    thread.worker.woke = thread.table.now().monotonic();
    thread.table.clock.advance(seconds(3));
    let sink = Sink {
        name: "one",
        clock: thread.table.clock.clone(),
        seen: Arc::clone(&thread.seen),
        takes: |_| 0,
        frames: 0,
    };
    let request = thread.entry(lying, sink);
    thread.worker.answer(request);
    let meter = thread.meter.clone();
    let frames = thread.run(30, None);
    assert_eq!((frames[0].1.skipped, meter.overruns()), (23, 0));
}

#[test]
fn the_meter_has_how_late_each_frame_started() {
    // The short one runs at 7 s for 5 s, which is 40 % of its period, and is on time in all others.
    let thread = with(&[("short", 5, &[]), ("slow", 60, &[(0, 7)])]);
    let meter = thread.meter.clone();
    let frames = thread.run(21, None);
    assert_eq!(frames.len(), 1 + 5);
    assert_eq!(meter.starts(), [5, 0, 0, 0, 1, 0]);
}

/// The line for a run of overruns.
fn line(run: &str, frames: u64, longest_delay_s: f64) -> String {
    format!(
        "WARN a scan thread fell behind thread=\"kelva-scan-0\" run=\"{run}\" frames={frames} \
         longest_delay_s={longest_delay_s:?}"
    )
}

#[test]
fn a_run_of_overruns_has_one_line_at_its_end_and_the_next_run_has_its_own() {
    let log = Log::new();
    // Three frames in a row take 12 s. The third begins at 29 s for 25 s, and ends 11 s after 30 s.
    let slow = &[(1, 12), (2, 12), (3, 12), (6, 6)];
    let thread = with(&[("slow", 5, slow)]);
    let meter = thread.meter.clone();
    thread.run(100, None);
    assert_eq!(meter.overruns(), 4);
    assert_eq!(log.lines(), [line("ended", 3, 11.0), line("ended", 1, 1.0)]);
}

#[test]
fn the_longest_delay_leaves_out_the_time_asleep() {
    let log = Log::new();
    let thread = with(&[("slow", 5, &[(2, 12)]), ("short", 5, &[])]);
    thread.run(3700, Some((7, 3607)));
    // The short one was due at 10 s. The thread had it on its hands from 3607 s to 3619 s.
    assert_eq!(log.lines(), [line("ended", 2, 12.0)]);
}

#[test]
fn a_thread_that_does_not_catch_up_is_told_of_after_a_minute_and_not_again_at_the_end() {
    let log = Log::new();
    let mut thread = Simulated::new();
    // The first ends at 12 s and the sixth at 72 s. Ten are slow, and one more long after them.
    let is_slow = |frame| frame < 10 || frame == 20;
    thread.add("slow", 5, move |frame| if is_slow(frame) { 12 } else { 0 });
    let meter = thread.meter.clone();
    thread.run(300, None);
    assert_eq!(meter.overruns(), 11);
    assert_eq!(
        log.lines(),
        [line("goes_on", 6, 11.0), line("ended", 1, 7.0)]
    );
}

#[test]
fn a_thread_that_stops_while_it_is_behind_says_so() {
    let log = Log::new();
    let thread = with(&[("slow", 5, &[(1, 12)])]);
    thread.run(17, None);
    assert_eq!(log.lines(), [line("stopped", 1, 7.0)]);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// However long the machine sleeps and wherever it wakes.
    #[test]
    fn frames_that_take_no_time_never_overrun(from in 0_u64..40, lasts in 1_u64..400) {
        let thread = with(&[("one", 1, &[]), ("two", 5, &[]), ("three", 15, &[])]);
        let meter = thread.meter.clone();
        thread.run(from + lasts + 40, Some((from, from + lasts)));
        prop_assert_eq!(meter.overruns(), 0);
    }

    /// Whatever its neighbour does. A loss that nobody counts would leave a rule without its frames unseen.
    #[test]
    fn a_machine_that_never_sleeps_skips_no_frame_without_an_overrun(
        slow in proptest::collection::vec(0_u64..25, 1..8),
    ) {
        let mut thread = Simulated::new();
        thread.add("short", 5, |_| 0);
        thread.add("slow", 10, move |frame| slow.get(frame).copied().unwrap_or_default());
        let meter = thread.meter.clone();
        let frames = thread.run(200, None);
        let lossy = frames.iter().filter(|(_, frame)| frame.skipped > 0).count() as u64;
        // A frame can stand for the loss before it and for the one after it.
        prop_assert!(meter.overruns() * 2 >= lossy, "{} for {lossy}", meter.overruns());
        prop_assert!(meter.overruns() <= frames.len() as u64);
    }
}
