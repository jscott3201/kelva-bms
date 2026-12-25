use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use proptest::prelude::*;

use super::super::{Kind, Meter, Source};
use super::*;
use crate::clock::SimulatedClock;

/// Longer than any answer takes, on a machine that stands still for a while.
const PATIENCE: Duration = Duration::from_secs(30);

const fn estimated(bytes: u64) -> Reading {
    Reading::Known(bytes, Found::Estimated)
}

const fn unknown(reason: Reason) -> Reading {
    Reading::Unknown(reason)
}

const fn part(said: Said) -> PartReading {
    PartReading { name: "one", said }
}

const fn uses(reading: Reading) -> PartReading {
    part(Said::Memory(reading))
}

fn a_meter() -> Meter {
    Meter::new(SimulatedClock::starting_at(std::time::UNIX_EPOCH).clock())
}

#[test]
fn the_total_is_the_resident_memory_and_whatever_is_not_a_number_of_kilobytes_is_none() {
    let status =
        |line: &str| format!("Name:\tkelva-node\nVmHWM:\t   99999 kB\n{line}\nThreads:\t31\n");
    let is = |line: &str| resident_in(&status(line));
    assert_eq!(is("VmRSS:\t   13484 kB"), estimated(13_484 * 1_024));
    let most = u64::MAX / 1_024;
    assert_eq!(is(&format!("VmRSS: {most} kB")), estimated(most * 1_024));
    for line in [
        "",
        "VmRSS:",
        "VmRSS:\tkB",
        "VmRSS:\t0 kB",
        "VmRSS:\t-4 kB",
        "VmRSS:\t13484",
        "VmRSS:\t13484 MB",
        "VmRSS:\t13 484 kB",
        "RssAnon:\t13484 kB",
        &format!("VmRSS:\t{} kB", most + 1),
        &format!("VmRSS:\t{}0 kB", u64::MAX),
    ] {
        assert_eq!(is(line), unknown(Reason::NotRead), "{line:?}");
    }
    assert_eq!(resident_in(""), unknown(Reason::NotRead));
}

/// 8 MiB that were written to are resident, whatever the rest of the process does meanwhile.
#[test]
fn on_linux_the_total_grows_with_what_the_process_takes_and_elsewhere_it_says_why_there_is_none() {
    const MORE: usize = 8 << 20;
    let before = resident();
    let taken = vec![1_u8; MORE];
    let after = resident();
    assert_eq!(
        taken.iter().map(|byte| usize::from(*byte)).sum::<usize>(),
        MORE
    );
    if cfg!(target_os = "linux") {
        let (Reading::Known(before, Found::Estimated), Reading::Known(after, Found::Estimated)) =
            (before, after)
        else {
            panic!("{before:?} {after:?}");
        };
        // The kernel may be behind by some pages of each thread.
        assert!(after >= before + (MORE as u64) / 2, "{before} {after}");
    } else {
        assert_eq!([before, after], [unknown(Reason::NotOnThisSystem); 2]);
    }
}

#[test]
fn what_is_left_leaves_out_the_parts_that_know_only_their_limits_and_those_that_tell_no_memory() {
    let parts = [
        uses(estimated(300)),
        uses(Reading::Known(5_000, Found::AtMost)),
        part(Said::Answered(Err(Reason::NoAnswer))),
        part(Said::Written {
            total: unknown(Reason::NotRead),
            day: unknown(Reason::TooShort),
            part_of: None,
        }),
        uses(estimated(200)),
    ];
    assert_eq!(left_of(estimated(1_000), &parts), estimated(500));
    assert_eq!(left_of(estimated(1_000), &[]), estimated(1_000));
}

#[test]
fn what_is_left_is_unknown_with_the_reason_of_the_first_part_that_has_none_or_of_the_total() {
    let silent = [
        uses(estimated(1)),
        uses(unknown(Reason::NoAnswer)),
        // This one alone would be more than all of it.
        uses(estimated(5_000)),
    ];
    let left = left_of(estimated(1_000), &silent);
    assert_eq!(left, unknown(Reason::NoAnswer));
    for reason in [Reason::NotRead, Reason::NotOnThisSystem] {
        assert_eq!(left_of(unknown(reason), &silent), unknown(reason));
        assert_eq!(left_of(unknown(reason), &[]), unknown(reason));
    }
}

proptest! {
    /// The sum of the parts is worked out in more than 64 bits here.
    #[test]
    fn the_parts_and_what_is_left_are_the_total_or_the_parts_say_more(
        total in any::<u64>(),
        parts in prop::collection::vec(prop_oneof![0..1_000_u64, any::<u64>()], 0..5),
    ) {
        let read: Vec<_> = parts.iter().map(|bytes| uses(estimated(*bytes))).collect();
        let together: u128 = parts.iter().map(|bytes| u128::from(*bytes)).sum();
        match left_of(estimated(total), &read) {
            Reading::Known(left, Found::Estimated) => {
                prop_assert_eq!(u128::from(left) + together, u128::from(total));
            }
            said => {
                prop_assert_eq!(said, unknown(Reason::PartsSayMore));
                prop_assert!(together > u128::from(total));
            }
        }
    }
}

#[test]
fn a_part_says_whether_it_estimates_or_knows_its_limit_and_one_that_hangs_has_no_number_and_leaves_none()
 {
    let meter = a_meter();
    meter.add("held", Source::estimated(|| 700));
    meter.add("limited", Source::at_most(|| u64::MAX));
    let read = meter.readings(PATIENCE);
    let limit = Reading::Known(u64::MAX, Found::AtMost);
    let said: Vec<_> = read.parts.iter().map(|part| part.said.clone()).collect();
    assert_eq!(said, [Said::Memory(estimated(700)), Said::Memory(limit)]);
    let left = match read.memory.total {
        Reading::Known(total, _) => estimated(total - 700),
        none @ Reading::Unknown(_) => none,
    };
    assert_eq!(read.memory.not_accounted, left);

    let (_goes_on, waits) = mpsc::channel::<()>();
    let waits = Mutex::new(waits);
    let hangs = move || waits.lock().unwrap().recv().map_or(0, |()| 0);
    meter.add("hangs", Source::estimated(hangs));
    let read = meter.readings(Duration::from_millis(50));
    let silent = Said::Memory(unknown(Reason::NoAnswer));
    assert_eq!(read.parts[2].said, silent);
    assert_eq!(read.parts[0].said, Said::Memory(estimated(700)));
    let left = match read.memory.total {
        Reading::Known(..) => unknown(Reason::NoAnswer),
        none @ Reading::Unknown(_) => none,
    };
    assert_eq!(read.memory.not_accounted, left);
}

/// The slow part has 700 bytes when it is asked, and answers only during the next look. It has 9,000 by then.
#[test]
fn an_answer_to_an_earlier_look_is_none_in_this_one_and_nobody_knows_what_is_left() {
    let meter = a_meter();
    let (goes_on, waits) = mpsc::channel::<()>();
    let (holds, waits) = (Arc::new(AtomicU64::new(700)), Mutex::new(waits));
    let held = Arc::clone(&holds);
    let slow = move || {
        let bytes = held.load(Ordering::SeqCst);
        // Until the other part lets go of its end.
        let _ = waits.lock().unwrap().recv();
        bytes
    };
    meter.add("slow", Source::estimated(slow));
    let silent = Said::Memory(unknown(Reason::NoAnswer));
    let first = meter.readings(Duration::from_millis(50));
    assert_eq!(first.parts[0].said, silent);
    holds.store(9_000, Ordering::SeqCst);
    let goes_on = Mutex::new(Some(goes_on));
    let lets_go = move || goes_on.lock().unwrap().take().map_or(0, |_| 0);
    meter.add("lets go", Source::estimated(lets_go));
    let read = meter.readings(PATIENCE);
    assert_eq!(read.parts[0].said, silent);
    assert_eq!(read.parts[1].said, Said::Memory(estimated(0)));
    let left = match read.memory.total {
        Reading::Known(..) => unknown(Reason::NoAnswer),
        none @ Reading::Unknown(_) => none,
    };
    assert_eq!(read.memory.not_accounted, left);

    let end = Instant::now() + PATIENCE;
    let mut said = silent.clone();
    while said == silent {
        assert!(Instant::now() < end, "it is never asked again");
        thread::sleep(Duration::from_millis(1));
        said = meter.readings(PATIENCE).parts.remove(0).said;
    }
    assert_eq!(said, Said::Memory(estimated(9_000)));
}

/// It is told the times, so no wait decides who comes when.
#[test]
fn a_look_at_memory_is_for_whoever_comes_while_the_reading_that_it_began_for_waits_and_for_nobody_later()
 {
    let (goes_on, waits) = mpsc::channel::<()>();
    let waits = Mutex::new(waits);
    let Source(Kind::Asked(slow)) =
        Source::estimated(move || waits.lock().unwrap().recv().map_or(0, |()| 700))
    else {
        panic!("it is asked");
    };
    let began = Instant::now();
    let at = |seconds| began + Duration::from_secs(seconds);
    assert_eq!(slow.look(at(0), at(10)), Some(0));
    assert_eq!(slow.look(at(9), at(19)), Some(0));
    // The one that has joined waits still, and the look is as old as before.
    assert_eq!(slow.look(at(10), at(20)), None);
    // Nor does whoever has joined it wait for good.
    assert_eq!(slow.answer_after(0, Duration::from_millis(50)), None);
    goes_on.send(()).unwrap();
    let said = Said::Memory(estimated(700));
    assert_eq!(slow.answer_after(0, PATIENCE), Some(said));
    assert_eq!(slow.look(at(30), at(40)), Some(1));
    // A later look is as good for whoever joins it as the first.
    assert_eq!(slow.look(at(39), at(49)), Some(1));
    assert_eq!(slow.look(at(40), at(50)), None);
}
