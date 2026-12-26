//! What the log says of what the node uses itself.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use kelva_base::clock::{Clock, SimulatedClock};
use kelva_base::meter::{
    Answer, Flash, Found, LateStarts, LifeUsed, Memory, Meter, PartReading, PreEndOfLife, Reading,
    Readings, Reason, Said, Source, Starts, Wear,
};
use kelva_base::store::{LockTimes, LongestWaits, Store};
use kelva_runtime::rule::FaultRule;
use kelva_runtime::scan::ThreadMeter;
use tokio::runtime::Builder;
use tokio::task::{spawn_blocking, yield_now};
use tokio::time::{sleep, timeout};

use super::building::{Building, Folder, Lines, Log, until};
use crate::node::metering::{Metering, tell};
use crate::node::snapshots::tests::until_the_rule_judges;
use crate::node::start::TABLES;

const WRITERS: [&str; 3] = ["node_store_log", "node_store_checkpoint", "snapshots"];

/// The fields of each line about the bytes of `writer`, in their order.
fn written(log: &Log, writer: &str) -> Vec<String> {
    let begins = format!("INFO bytes written part=\"{writer}\" ");
    let lines = log.with(&begins).into_iter();
    lines.map(|line| line.replace(&begins, "")).collect()
}

/// The number of bytes in the total of a line.
fn total(line: &str) -> u64 {
    let number = line
        .strip_prefix("total=\"")
        .and_then(|rest| rest.split_once(' '));
    number.unwrap().0.parse().unwrap()
}

/// Those whose memory has a line. The process adds the queue of its log.
const HOLDERS: [&str; 4] = ["engines", "point_table", "driver", "api"];

/// What the lines say about the memory of each of [`HOLDERS`], of the process, and of nobody, in their order.
fn memory(log: &Log) -> [Vec<String>; 6] {
    let [engines, points, driver, api] =
        HOLDERS.map(|part| format!("INFO memory used part=\"{part}\" bytes="));
    let process = "INFO memory of the process total=".to_owned();
    let nobody = "INFO memory that no part explains not_accounted=".to_owned();
    [engines, points, driver, api, process, nobody].map(|begins| {
        let lines = log.with(&begins).into_iter();
        let said = lines.map(|line| line.replace(&begins, "").replace('"', ""));
        said.collect()
    })
}

/// An estimated number of bytes, as [`memory`] has it.
fn estimated(said: &str) -> u64 {
    let number = said.strip_suffix(" estimated");
    number.unwrap_or_else(|| panic!("{said}")).parse().unwrap()
}

#[tokio::test(start_paused = true)]
async fn each_part_that_there_is_says_what_memory_it_takes_and_what_is_left_of_the_process_is_nobodys()
 {
    let log = Log::new();
    let (_building, mut node) = Building::with_node().await;
    // The first lines come before the command.
    node.run_for(1).await;
    node.turn_on_the_fan().await;
    node.run_for(3_601).await;
    node.end().await;
    let lines = memory(&log);
    assert!(lines.iter().all(|lines| lines.len() == 3), "{lines:?}");
    // Nobody has a line without being one of them.
    assert_eq!(log.with("memory used").len(), 3 * HOLDERS.len());
    let [engines, points, driver, api, ..] = &lines;
    let of = |lines: &[String]| lines.iter().map(|said| estimated(said)).collect::<Vec<_>>();
    let program = FaultRule::load(open_control_library::bundle("AHU-0039").unwrap()).unwrap();
    // An engine runs after an hour, and none after the stop.
    let program = program.footprint().bytes();
    let engines = of(engines);
    assert!(engines[1] > program && program >= engines[2], "{engines:?}");
    // The command holds until the stop, and its record is longer than that of a point.
    let points = of(points);
    assert!(points[0] > 0 && points[2] > 0, "{points:?}");
    assert!(points[1] > points[0] + 2_000, "{points:?}");
    assert!(points[1] > points[2] + 2_000, "{points:?}");
    // It has asked its device all the time.
    let driver = of(driver);
    assert!(driver[1] > driver[0] + 100 * 100, "{driver:?}");
    // It has the same points all the time, and is gone after the stop.
    let api = of(api);
    assert!(api[0] > 0 && api == [api[0], api[0], 0], "{api:?}");
    for time in 0..3 {
        let [parts @ .., total, left] = lines.each_ref().map(|lines| &*lines[time]);
        if cfg!(target_os = "linux") {
            let sum: u64 = parts.into_iter().map(estimated).sum();
            assert_eq!(estimated(left) + sum, estimated(total), "{lines:?}");
        } else {
            assert_eq!([total, left], ["unknown not_on_this_system"; 2]);
        }
    }
}

/// The last ones come after the state writer has stored, and after the store has moved its log into the database.
#[tokio::test(start_paused = true)]
async fn each_writer_and_the_store_have_lines_at_the_start_after_an_hour_and_at_the_end_of_the_stop()
 {
    let log = Log::new();
    let (building, mut node) = Building::with_node().await;
    let is_told = |times: usize| {
        for writer in WRITERS {
            assert_eq!(written(&log, writer).len(), times, "{writer}");
        }
        for lines in [
            "how long the store was held part=\"node_store_lock\" by=\"base\"",
            "the longest waits",
        ] {
            assert_eq!(log.with(lines).len(), times, "{lines}");
        }
    };
    is_told(0);
    node.run_for(1).await;
    is_told(1);
    node.run_for(3500).await;
    is_told(1);
    node.run_for(100).await;
    is_told(2);
    // Without an answer of the rule the state writer has nothing to store.
    until_the_rule_judges(&building, &mut node).await;
    node.end().await;
    is_told(3);
    let lines = log.with("INFO ");
    let place = |words: &str| lines.iter().rposition(|line| line.contains(words)).unwrap();
    assert!(place("stopped part=store") < place("bytes written part=\"node_store_log\""));

    let [in_log, in_database, snapshots] = WRITERS.map(|writer| written(&log, writer));
    // Nothing that the node does in its ordinary work makes them estimated.
    for line in in_log.iter().chain(&snapshots) {
        assert!(line.contains(" counted\" day="), "{line}");
    }
    assert!(
        in_log[0].contains(" day=\"unknown too_short\" since=\"20"),
        "{in_log:?}"
    );
    assert!(
        in_log.is_sorted_by_key(|line| total(line)) && total(&in_log[0]) > 0,
        "{in_log:?}"
    );
    assert!(
        in_database[0].starts_with("total=\"0 at_most\""),
        "{in_database:?}"
    );
    assert!(total(&in_database[2]) > 0, "{in_database:?}");
    assert!(
        snapshots[2].contains("part_of=\"node_store_log\""),
        "{snapshots:?}"
    );
    // Of its bytes only those of the stop are its own work: the first ones are its generation.
    let own = snapshots.iter().map(|line| total(line));
    let [first, second, last] = own.collect::<Vec<_>>()[..] else {
        panic!("{snapshots:?}")
    };
    assert!(first == second && second < last, "{snapshots:?}");
    assert!(last < total(&in_log[2]), "{snapshots:?} {in_log:?}");
}

/// One part never answers. Another one answers only when the task that runs the node has gone on after the question, so
/// nobody reads a part on the thread of that task.
#[tokio::test(start_paused = true)]
async fn a_part_that_never_says_what_it_uses_has_a_line_that_says_so_and_holds_up_neither_node_nor_stop()
 {
    let log = Log::new();
    let (_building, mut node) = Building::with_node().await;
    let asked = Arc::new(AtomicUsize::new(0));
    let counts = Arc::clone(&asked);
    let hangs = move || {
        counts.fetch_add(1, Ordering::SeqCst);
        loop {
            thread::park();
        }
    };
    node.node.meter().add("hangs", Source::asked(hangs));
    let hangs = || loop {
        thread::park();
    };
    let meter = node.node.meter();
    meter.add("takes memory and hangs", Source::estimated(hangs));
    let (tell, told) = mpsc::channel();
    let (told, is_asked) = (Mutex::new(told), Arc::new(AtomicBool::new(false)));
    let asks = Arc::clone(&is_asked);
    let waits_for_the_node = move || {
        asks.store(true, Ordering::SeqCst);
        // The one who tells is gone after the first time.
        let _ = told.lock().unwrap().recv();
        Answer::Waited(LongestWaits::default(), Found::Estimated)
    };
    let needs_the_node = Source::asked(waits_for_the_node);
    node.node.meter().add("needs the node", needs_the_node);
    tokio::spawn(async move {
        while !is_asked.load(Ordering::SeqCst) {
            yield_now().await;
        }
        tell.send(()).unwrap();
    });
    node.run_for(5).await;
    let answered = "the longest waits for the store part=\"needs the node\" command_ms=0.0 other_ms=0.0 found=\"estimated\"";
    assert_eq!(log.with(answered).len(), 1);
    let began = Instant::now();
    node.end().await;
    assert!(began.elapsed() < Duration::from_secs(10));
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    let missing = ["hangs", "takes memory and hangs"].map(|part| {
        format!("WARN a part does not say what it uses part=\"{part}\" reason=\"no_answer\"")
    });
    let lines = log.with("does not say what it uses");
    assert_eq!(lines, [missing.clone(), missing].concat());
    let [others @ .., _, left] = memory(&log);
    assert!(others.iter().all(|lines| lines.len() == 2), "{others:?}");
    let reason = if cfg!(target_os = "linux") {
        "unknown no_answer"
    } else {
        "unknown not_on_this_system"
    };
    assert_eq!(left, [reason; 2]);
    assert_eq!(written(&log, "node_store_log").len(), 2);
}

/// Each look finds that another hour is over, because the part sets the clock of the meter on whenever it is asked.
#[tokio::test(start_paused = true)]
async fn the_node_looks_once_a_second_whether_another_hour_is_over() {
    let folder = Folder::new();
    let store = Store::open(&folder.store()).unwrap();
    let [hours, seconds] = [(); 2].map(|()| SimulatedClock::starting_at(UNIX_EPOCH));
    let mut metering = Metering::of(Meter::new(hours.clock()), &store, seconds.clock());
    let looks = Arc::new(AtomicUsize::new(0));
    let counts = Arc::clone(&looks);
    let an_hour_passes = move || {
        hours.advance(Duration::from_secs(3600));
        counts.fetch_add(1, Ordering::SeqCst);
        Answer::Waited(LongestWaits::default(), Found::Counted)
    };
    metering.meter.add("hours", Source::asked(an_hour_passes));
    let time_passes = async {
        for _ in 0..105 {
            seconds.advance(Duration::from_millis(100));
            sleep(Duration::from_millis(100)).await;
        }
    };
    tokio::select! {
        // The clock is set on before each look at it.
        biased;
        () = time_passes => {}
        never = metering.follow() => match never {},
    }
    assert_eq!(looks.load(Ordering::SeqCst), 11);
}

/// The only thread that may block is taken, as on a machine that stands still. A stop does not wait for a later look, so
/// it says that the lines are missing.
#[test]
fn lines_that_nobody_could_read_in_time_come_with_a_later_look() {
    let (log, folder, clock) = (Log::new(), Folder::new(), Clock::system());
    let store = Store::open(&folder.store()).unwrap();
    let mut metering = Metering::of(Meter::new(clock.clone()), &store, clock);
    let mut runtime = Builder::new_current_thread();
    let runtime = runtime.enable_time().max_blocking_threads(1).build();
    runtime.unwrap().block_on(async {
        let (goes, may_go) = mpsc::channel::<()>();
        spawn_blocking(move || may_go.recv());
        let _ = timeout(Duration::from_millis(2_500), metering.follow()).await;
        assert_eq!(log.with(""), Vec::<String>::new());
        metering.tell_the_last().await;
        assert_eq!(log.with("WARN the log has no last lines").len(), 1);
        drop(goes);
        for _ in 0..30 {
            if log.with("INFO").is_empty() {
                let _ = timeout(Duration::from_secs(1), metering.follow()).await;
            }
        }
    });
    assert_eq!(written(&log, "node_store_log").len(), 1);
}

/// Every part that there is and every crate that can change the store, with the longest number that a reading can have, in
/// lines as those of the process: at a start, after each hour of a day, and at a stop.
#[tokio::test(start_paused = true)]
async fn the_lines_of_a_day_with_the_longest_values_have_less_than_100_kb() {
    let (_building, node) = Building::with_node().await;
    let mut readings = node.node.meter().readings(Duration::from_secs(30));
    let longest = Reading::Known(u64::MAX, Found::Estimated);
    // The log and its queue are added by the process.
    let mut parts: Vec<_> = readings.parts.iter().map(|part| part.name).collect();
    parts.extend(["log", "log_queue"]);
    let said = Said::Written {
        total: longest,
        day: longest,
        part_of: Some("node_store_log"),
    };
    let mut crates: Vec<_> = TABLES
        .iter()
        .filter_map(|it| it.name.split('_').next())
        .collect();
    crates.push("node");
    crates.sort_unstable();
    crates.dedup();
    let a_century = Duration::from_millis(100 * 366 * 86_400_000 + 1) + Duration::from_micros(100);
    let held = crates.into_iter().map(|by| LockTimes {
        by,
        changes: u64::MAX,
        mean: a_century,
        longest: a_century,
        over_the_bound: u64::MAX,
    });
    let held = Said::Answered(Ok(Answer::Held(held.collect(), Found::Estimated)));
    let waits = LongestWaits {
        command: a_century,
        other: a_century,
    };
    let waited = Said::Answered(Ok(Answer::Waited(waits, Found::Estimated)));
    let starts = Starts {
        within_an_hour: u32::MAX,
        is_at_least: false,
        across_reboots: u32::MAX,
        is_flagged: true,
    };
    let starts = Said::Answered(Ok(Answer::Starts(Ok(starts))));
    let flash = Flash {
        // The longest that Linux allows.
        device: Some("m".repeat(31)),
        wear: Ok(Wear {
            since_boot: a_century,
            life_a: Err(Reason::NotSupported),
            life_b: Err(Reason::NotSupported),
            pre_end_of_life: Err(Reason::NotSupported),
        }),
        is_flagged: true,
    };
    let flash = Said::Answered(Ok(Answer::Flash(flash)));
    let late = LateStarts {
        thread: "kelva-scan-0".to_owned(),
        within: ThreadMeter::BOUNDS.map(|bound| (bound, u64::MAX)).into(),
        later: u64::MAX,
    };
    let late = Said::Answered(Ok(Answer::LateStarts(vec![late])));
    readings.parts = parts
        .into_iter()
        .map(|name| PartReading {
            name,
            said: match name {
                "node_store_lock" => held.clone(),
                "node_store_queue" => waited.clone(),
                "starts" => starts.clone(),
                "flash" => flash.clone(),
                "late_frames" => late.clone(),
                "engines" | "point_table" | "driver" | "api" | "log_queue" => Said::Memory(longest),
                _ => said.clone(),
            },
        })
        .collect();
    readings.memory = Memory {
        total: longest,
        not_accounted: longest,
    };
    let (lines, bytes) = length_of(&readings);
    assert_eq!(lines, 4 + 6 + 1 + 5 + 1 + 1 + 1 + 2);
    let a_day = bytes * (1 + 24 + 1);
    println!("{lines} lines with {bytes} bytes, {a_day} a day");
    assert!(a_day < 100_000, "{a_day}");
    let _ = node.node.stop().await;
}

/// How many lines the log has of `readings`, and how many bytes they are with the settings of the process.
fn length_of(readings: &Readings) -> (usize, usize) {
    let lines = Lines::default();
    let writer = lines.clone();
    let log = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_target(false)
        .with_writer(move || writer.clone());
    tracing::subscriber::with_default(log.finish(), || tell(readings));
    let lines = lines.lock();
    (
        lines.iter().filter(|byte| **byte == b'\n').count(),
        lines.len(),
    )
}

/// The other reasons are those of a number, and the line has them in its place.
#[test]
fn a_number_that_is_not_known_stands_in_its_line_with_the_reason() {
    let log = Log::new();
    let written = Said::Written {
        total: Reading::Unknown(Reason::NotRead),
        day: Reading::Known(7, Found::AtMost),
        part_of: None,
    };
    let takes = Said::Memory(Reading::Known(8, Found::AtMost));
    let hangs = Said::Memory(Reading::Unknown(Reason::NoAnswer));
    let parts = [("log", written), ("one", takes), ("other", hangs)];
    let part = |(name, said)| PartReading { name, said };
    tell(&Readings {
        since: UNIX_EPOCH + Duration::from_millis(1_800_000_000_999),
        parts: parts.map(part).into(),
        memory: Memory {
            total: Reading::Known(9, Found::Estimated),
            not_accounted: Reading::Unknown(Reason::PartsSayMore),
        },
    });
    let lines = [
        "INFO bytes written part=\"log\" total=\"unknown not_read\" day=\"7 at_most\" since=\"2027-01-15T08:00:00Z\"",
        "INFO memory used part=\"one\" bytes=\"8 at_most\"",
        "WARN a part does not say what it uses part=\"other\" reason=\"no_answer\"",
        "INFO memory of the process total=\"9 estimated\"",
        "INFO memory that no part explains not_accounted=\"unknown parts_say_more\"",
    ];
    assert_eq!(log.with(""), lines);
}

/// A warning each hour for the rest of its life would help nobody whose box has no eMMC.
#[test]
fn a_device_without_figures_never_warns_and_one_whose_figures_could_not_be_read_does() {
    let line = |device: Option<&str>, wear, is_flagged| {
        let log = Log::new();
        let device = device.map(str::to_owned);
        let flash = Flash {
            device,
            wear,
            is_flagged,
        };
        let meter = Meter::new(Clock::system());
        meter.add("flash", Source::asked(move || Answer::Flash(flash.clone())));
        tell(&meter.readings(Duration::from_secs(30)));
        log.with("part=\"flash\"").concat()
    };
    let end = "WARN the flash was nearly worn out when the box started part=\"flash\"";
    for (reason, level) in [
        (Reason::NotSupported, "INFO"),
        (Reason::NeedsPrivilege, "INFO"),
        (Reason::NotOnThisSystem, "INFO"),
        (Reason::NotRead, "WARN"),
    ] {
        let said = format!("device=\"sda\" reason=\"{}\"", reason.code());
        let unknown = format!("{level} nobody can say how worn the flash is part=\"flash\"");
        assert_eq!(
            line(Some("sda"), Err(reason), false),
            format!("{unknown} {said}")
        );
        assert_eq!(
            line(Some("sda"), Err(reason), true),
            format!("{end} {said}")
        );
        assert!(!line(None, Err(reason), false).contains("device"));
        for figure in 0..3 {
            let life = |place| {
                if figure == place {
                    Err(reason)
                } else {
                    Ok(LifeUsed::UpTo(10))
                }
            };
            let spare = if figure == 2 {
                Err(reason)
            } else {
                Ok(PreEndOfLife::Normal)
            };
            let wear = Ok(Wear {
                since_boot: Duration::from_secs(7_199),
                life_a: life(0),
                life_b: life(1),
                pre_end_of_life: spare,
            });
            let known = format!(
                "{level} how worn the flash was when the box started part=\"flash\" device=\"mmcblk0\" hours_ago=1 "
            );
            assert!(
                line(Some("mmcblk0"), wear, false).starts_with(&known),
                "{figure}"
            );
        }
    }
}

/// The last lines come when the thread has ended.
#[tokio::test(start_paused = true)]
async fn each_scan_thread_has_a_line_with_what_it_has_counted_of_its_frames() {
    let log = Log::new();
    let (_building, mut node) = Building::with_node().await;
    let pool = node.node.parts.scan.as_ref().unwrap();
    let meters = pool
        .meters()
        .map(|(name, meter)| (name.to_owned(), meter.clone()));
    let [(thread, meter)] = &meters.collect::<Vec<_>>()[..] else {
        panic!("another number of threads")
    };
    node.run_for(3_601).await;
    until("a frame has started", || meter.starts() != [0; 6]).await;
    node.end().await;
    let [a, b, c, d, e, later] = meter.starts();
    let frames = format!(
        "{a} up to 1 %, {b} up to 5 %, {c} up to 10 %, {d} up to 25 %, {e} up to 50 %, {later} later"
    );
    let begins = format!(
        "INFO how late the frames started part=\"late_frames\" thread=\"{thread}\" frames="
    );
    let lines = log.with(&begins);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[2], format!("{begins}\"{frames}\""));
}
