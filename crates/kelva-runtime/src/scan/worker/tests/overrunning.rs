//! Which instants count as overruns, and what the log says of them.

use proptest::prelude::*;
use serde_json::json;

use super::*;
use crate::journal::ScanOverran;
use crate::scan::{Overran, Stage};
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
    asleep: &'static [(u64, u64)],
    overruns: u64,
    /// The frames that were skipped, of all instances together.
    skipped: u64,
}

const CASES: &[Case] = &[
    Case {
        what: "a frame from 5 s to 17 s costs the instant at 10 s",
        instances: &[("slow", 5, &[(1, 12)])],
        asleep: &[],
        overruns: 1,
        skipped: 1,
    },
    Case {
        what: "a frame from 5 s to 32 s costs four",
        instances: &[("slow", 5, &[(1, 27)])],
        asleep: &[],
        overruns: 4,
        skipped: 4,
    },
    Case {
        what: "a frame from 5 s to 12 s: the next one starts late, and nothing is lost",
        instances: &[("slow", 5, &[(1, 7)])],
        asleep: &[],
        overruns: 0,
        skipped: 0,
    },
    Case {
        what: "a frame that ends on the next instant",
        instances: &[("slow", 5, &[(1, 5)])],
        asleep: &[],
        overruns: 0,
        skipped: 0,
    },
    Case {
        what: "short frames behind a neighbour that takes 12 s: each lost the instant at 5 s",
        instances: &[
            ("short", 5, &[]),
            ("other", 5, &[]),
            ("slow", 60, &[(0, 12)]),
        ],
        asleep: &[],
        overruns: 2,
        skipped: 2,
    },
    Case {
        what: "a short frame behind a neighbour that takes 7 s is 2 s late",
        instances: &[("short", 5, &[]), ("slow", 60, &[(0, 7)])],
        asleep: &[],
        overruns: 0,
        skipped: 0,
    },
    Case {
        what: "a frame that lost an instant to its neighbour and costs the next one itself",
        instances: &[("both", 5, &[(1, 12)]), ("slow", 60, &[(0, 12)])],
        asleep: &[],
        overruns: 2,
        skipped: 2,
    },
    Case {
        what: "a suspend of an hour",
        instances: &[("one", 5, &[]), ("other", 1, &[])],
        asleep: &[(7, 3607)],
        overruns: 0,
        skipped: 719 + 3599,
    },
    Case {
        what: "a suspend that ends on an instant: the one before was lost asleep",
        instances: &[("one", 5, &[])],
        asleep: &[(7, 15)],
        overruns: 0,
        skipped: 1,
    },
    Case {
        what: "the first frame after a suspend is from 3607 s to 3619 s. It costs its own instance the one at \
               3610 s, and its neighbour the one at 3605 s too",
        instances: &[("slow", 5, &[(2, 12)]), ("short", 5, &[])],
        asleep: &[(7, 3607)],
        overruns: 1 + 2,
        skipped: 719 + 1 + 721,
    },
    Case {
        what: "the instant at 10 s came asleep, and was lost at work at 20 s",
        instances: &[("slow", 5, &[(2, 7)]), ("short", 10, &[])],
        asleep: &[(8, 15)],
        overruns: 1,
        skipped: 1 + 1,
    },
];

fn skipped(frames: &[(&str, Frame)]) -> u64 {
    frames.iter().map(|(_, frame)| frame.skipped).sum()
}

#[test]
fn each_instant_that_is_lost_while_the_thread_is_at_work_counts_once_and_a_late_one_does_not() {
    for case in CASES {
        let thread = with(case.instances);
        let meter = thread.meter.clone();
        let until = case.asleep.last().map_or(0, |(_, woken)| *woken) + 50;
        let frames = thread.run(until, case.asleep);
        let counted = (meter.overruns(), skipped(&frames));
        assert_eq!(counted, (case.overruns, case.skipped), "{}", case.what);
        assert_eq!(meter.starts().iter().sum::<u64>(), frames.len() as u64);
    }
}

#[test]
fn what_an_instance_lost_before_the_thread_had_it_is_no_overrun() {
    // It was started at 0 s and lay somewhere until 23 s. The thread is at work since 20 s.
    let mut thread = Simulated::new();
    let lying = Instance::start_due(thread.table.bound_at(1), thread.table.now());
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
    let frames = thread.run(30, &[]);
    assert_eq!((frames[0].1.skipped, meter.overruns()), (23, 0));
}

#[test]
fn the_meter_has_how_late_each_frame_started() {
    // The short one runs at 7 s for 5 s, which is 40 % of its period, and is on time in all others.
    let thread = with(&[("short", 5, &[]), ("slow", 60, &[(0, 7)])]);
    let meter = thread.meter.clone();
    let frames = thread.run(21, &[]);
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

/// The same for the journal. The run began at this second.
const fn told(run: Stage, runs: u64, frames: u64, longest_delay: u64, began: u64) -> Overran {
    Overran {
        run,
        runs,
        frames,
        longest_delay: seconds(longest_delay),
        began: MonotonicTime::from_origin(seconds(began)),
    }
}

#[test]
fn a_run_of_overruns_has_one_line_at_its_end_and_the_next_run_has_its_own() {
    let log = Log::new();
    // Three frames in a row take 12 s. They cost one instant, one and two, and the last of these losses is seen
    // at 41 s, when the instance has waited since 30 s. The fourth is from 50 s to 62 s.
    let slow = &[(1, 12), (2, 12), (3, 12), (6, 12)];
    let thread = with(&[("slow", 5, slow)]);
    let meter = thread.meter.clone();
    thread.run(100, &[]);
    assert_eq!(meter.overruns(), 5);
    assert_eq!(log.lines(), [line("ended", 4, 11.0), line("ended", 1, 7.0)]);
    // Nobody took the first before the second was there.
    assert_eq!(meter.take_overran(), Some(told(Stage::Ended, 2, 5, 11, 17)));
    assert_eq!(meter.take_overran(), None);
}

#[test]
fn the_longest_delay_leaves_out_the_time_asleep() {
    let log = Log::new();
    let thread = with(&[("slow", 5, &[(2, 12)]), ("short", 5, &[])]);
    thread.run(3700, &[(7, 3607)]);
    // The short one was due at 10 s. The thread had it on its hands from 3607 s to 3619 s.
    assert_eq!(log.lines(), [line("ended", 3, 12.0)]);
}

#[test]
fn a_thread_that_does_not_catch_up_is_told_of_after_a_minute_and_again_at_the_end() {
    let log = Log::new();
    let mut thread = Simulated::new();
    // The first loss is seen at 12 s, and at 72 s there are eight. Ten frames are slow, and one long after them.
    let is_slow = |frame| frame < 10 || frame == 20;
    thread.add("slow", 5, move |frame| if is_slow(frame) { 12 } else { 0 });
    let meter = thread.meter.clone();
    let frames = thread.run(300, &[]);
    assert_eq!(meter.overruns(), skipped(&frames));
    let lines = [("goes_on", 8, 11.0), ("ended", 6, 11.0), ("ended", 1, 7.0)];
    let lines = lines.map(|(run, frames, delay)| line(run, frames, delay));
    assert_eq!(log.lines(), lines);
    // The first two are one run.
    let all = told(Stage::Ended, 2, 15, 11, 12);
    assert_eq!(meter.take_overran(), Some(all));
}

/// It says so at the first frame after a minute, not before, and no third time however long the run is.
#[test]
fn a_run_of_five_minutes_is_told_of_at_its_first_minute_and_at_its_end() {
    let log = Log::new();
    let mut thread = Simulated::new();
    let (meter, clock) = (thread.meter.clone(), thread.table.clock.clock());
    let now = move || clock.now().monotonic().since_origin().as_secs();
    let taken = Arc::new(Mutex::new(Vec::new()));
    let takes = Arc::clone(&taken);
    // A frame of 6 s costs an instant every 30 s, and somebody takes what the thread has told at each frame.
    thread.add("slow", 5, move |frame| {
        let overran = meter.take_overran();
        let mut taken = takes.lock().unwrap();
        taken.extend(overran.map(|overran| (now(), overran)));
        if frame < 55 { 6 } else { 0 }
    });
    let meter = thread.meter.clone();
    thread.run(400, &[]);
    let after_a_minute = told(Stage::GoesOn, 1, 3, 5, 30);
    let at_the_end = told(Stage::Ended, 1, 8, 5, 30);
    let expected = [(90, after_a_minute), (335, at_the_end)];
    assert_eq!(*taken.lock().unwrap(), expected);
    assert_eq!(meter.overruns(), 3 + 8);
    assert_eq!(
        log.lines(),
        [line("goes_on", 3, 5.0), line("ended", 8, 5.0)]
    );

    // Nothing has told of either when nobody took the first. It is one run all the same.
    let both = at_the_end.after(after_a_minute);
    assert_eq!(both, told(Stage::Ended, 1, 11, 5, 30));
    let at = MonotonicTime::from_origin(Duration::from_millis(335_250));
    let entry = json!(ScanOverran::of("kelva-scan-0".to_owned(), &both, at));
    let expected = json!({
        "thread": "kelva-scan-0",
        "run": "ended",
        "runs": 1,
        "frames": 11,
        "longest_delay_ms": 5000,
        "first_loss_ms_ago": 305_250,
    });
    assert_eq!(entry, expected);
}

/// The words of the log are those of the journal.
#[test]
fn a_thread_that_stops_or_goes_on_is_told_of_by_the_word_of_the_log() {
    for run in [Stage::Ended, Stage::GoesOn, Stage::Stopped] {
        let log = Log::new();
        let mut overruns = Overruns::on("kelva-scan-0".to_owned(), ThreadMeter::default());
        let at = |second| MonotonicTime::from_origin(seconds(second));
        overruns.frame(at(10), seconds(2), 1);
        match run {
            Stage::Ended => overruns.end(),
            Stage::GoesOn => overruns.frame(at(70), seconds(1), 0),
            Stage::Stopped => overruns.stop(),
        }
        let word = json!(run);
        assert_eq!(log.lines(), [line(word.as_str().unwrap(), 1, 2.0)]);
    }
}

#[test]
fn a_thread_that_stops_while_it_is_behind_says_what_it_has_seen_of_its_losses() {
    let log = Log::new();
    let slow: &[Runs] = &[("slow", 5, &[(1, 12), (2, 12)])];
    // The frame that would tell of the first loss does not begin any more.
    let thread = with(slow);
    let meter = thread.meter.clone();
    thread.run(17, &[]);
    assert_eq!((meter.overruns(), log.lines().len()), (0, 0));
    // Here it does, and the one after it does not.
    let thread = with(slow);
    let meter = thread.meter.clone();
    thread.run(29, &[]);
    assert_eq!(meter.overruns(), 1);
    assert_eq!(log.lines(), [line("stopped", 1, 7.0)]);
    let stopped = told(Stage::Stopped, 1, 1, 7, 17);
    assert_eq!(meter.take_overran(), Some(stopped));
}

/// The periods of the instances in the histories that are made up.
const PERIODS: [(&str, u64); 3] = [("one", 1), ("two", 5), ("three", 10)];

/// A thread with an instance of each of [`PERIODS`], whose frames take these seconds, in turn and then none.
fn made_up(takes: Vec<Vec<u64>>) -> Simulated {
    let mut thread = Simulated::new();
    for ((name, period), takes) in PERIODS.into_iter().zip(takes) {
        thread.add(name, period, move |frame| {
            takes.get(frame).copied().unwrap_or_default()
        });
    }
    thread
}

/// How long the first frames of each of the instances take.
fn any_takes() -> impl Strategy<Value = Vec<Vec<u64>>> {
    // Most take no time, so that the thread catches up now and then.
    let takes = prop_oneof![3 => Just(0), 1 => 0_u64..25];
    proptest::collection::vec(proptest::collection::vec(takes, 0..12), PERIODS.len())
}

/// What is lost at work by the definition: walks every instant of the instances up to the last that ran, and
/// asks for each that has no frame where the thread was when the next one came.
fn lost_at_work(frames: &[(&str, Frame)], waits: &[(Duration, Duration)]) -> u64 {
    let mut lost = 0;
    for (name, period) in PERIODS {
        let own = frames.iter().filter(|(of, _)| *of == name);
        let ran: Vec<Duration> = own.map(|(_, frame)| frame.due.since_origin()).collect();
        let mut instant = Duration::ZERO;
        while instant < *ran.last().unwrap() {
            let next = instant + seconds(period);
            let is_asleep = |(from, to): &(Duration, Duration)| *from < next && next <= *to;
            if !ran.contains(&instant) && !waits.iter().any(is_asleep) {
                lost += 1;
            }
            instant = next;
        }
    }
    lost
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 128,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// And no loss is left to be seen when the thread waits, so it belongs to the run that is open. Then the thread has
    /// told of each.
    #[test]
    fn on_a_machine_that_never_sleeps_the_overruns_are_the_skipped_frames(takes in any_takes()) {
        let thread = made_up(takes);
        let (meter, seen) = (thread.meter.clone(), Arc::clone(&thread.seen));
        let mut told = 0;
        let frames = thread.run_and_tell(400, &[], |now, _| {
            let came = PERIODS.map(|(_, period)| now.as_secs() / period + 1);
            let ran = seen.lock().unwrap().len() as u64;
            assert_eq!(meter.overruns(), came.iter().sum::<u64>() - ran, "at {now:?}");
            told += meter.take_overran().map_or(0, |overran| overran.frames);
            assert_eq!(told, meter.overruns(), "at {now:?}");
        });
        prop_assert_eq!(meter.overruns(), skipped(&frames));
    }

    #[test]
    fn on_a_machine_that_sleeps_the_overruns_are_those_that_a_walk_over_the_instants_finds(
        takes in any_takes(),
        sleeps in proptest::collection::vec((0_u64..30, 1_u64..60), 1..5),
    ) {
        let mut now = 0;
        let mut asleep = Vec::new();
        for (awake, lasts) in sleeps {
            asleep.push((now + awake, now + awake + lasts));
            now += awake + lasts;
        }
        let thread = made_up(takes);
        let meter = thread.meter.clone();
        let mut waits = Vec::new();
        let frames = thread.run_and_tell(500, &asleep, |from, to| waits.push((from, to)));
        prop_assert_eq!(meter.overruns(), lost_at_work(&frames, &waits));
    }
}
