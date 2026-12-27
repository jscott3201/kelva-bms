//! That the numbers are the system's, in the units that they say. How many files a run may open is tested with the
//! program, because a limit that was lowered stays so for the whole process.

use std::hint::black_box;
use std::time::Instant;

use nix::sys::time::TimeValLike;

use super::*;

#[test]
fn the_peak_of_memory_comes_from_its_own_line_in_kib_or_there_is_none() {
    for (status, peak) in [
        (
            "Name:\tload\nVmPeak:\t   99 kB\nVmHWM:\t 1234 kB\nVmRSS:\t   7 kB\n",
            Some(1234 * 1024),
        ),
        ("Name:\tVmHWM: 5 kB\nVmRSS:\t   7 kB\n", None),
        ("VmHWM:\t 1234 MB\n", None),
        ("VmHWM:\t -1 kB\n", None),
        ("VmHWM:\t kB\n", None),
        ("", None),
    ] {
        assert_eq!(peak_in(status).ok(), peak, "{status}");
    }
}

#[test]
fn work_and_memory_of_this_process_show_in_what_the_system_counts() {
    const MIB: u64 = 1024 * 1024;
    let parts = || {
        let used = usage().unwrap();
        [used.user_time(), used.system_time()]
            .map(|it| Duration::from_micros(it.num_microseconds() as u64))
    };
    let (begin, [user, system]) = (Instant::now(), parts());
    let (time, memory) = (processor_time().unwrap(), peak_memory().unwrap());
    let block = black_box(vec![1_u8; 64 * MIB as usize]);
    let enough = Duration::from_millis(50);
    // Most of the time of such a question is the kernel's, and the program's own count has to have it too.
    while parts()[1] - system < enough && begin.elapsed() < Duration::from_secs(20) {
        black_box(std::fs::metadata("/")).unwrap();
    }
    let used = processor_time().unwrap() - time;
    let sum = parts()[0] - user + parts()[1] - system;
    assert!(
        sum > enough && used <= sum && sum - used < enough / 5,
        "{used:?} of {sum:?}"
    );
    // One thread works, so it cannot have used more time than went by. The other one is the test harness.
    assert!(used < begin.elapsed() * 2, "{used:?}");
    drop(block);
    let more = peak_memory().unwrap() - memory;
    assert!((60 * MIB..200 * MIB).contains(&more), "{more} bytes");
}

#[test]
fn the_time_of_a_thread_has_its_own_work_and_not_that_of_another_thread() {
    let work = Duration::from_millis(200);
    let works = || {
        let begin = processor_time_of_thread().unwrap();
        while processor_time_of_thread().unwrap() < begin + work {}
    };
    let (own, all) = (
        processor_time_of_thread().unwrap(),
        processor_time().unwrap(),
    );
    std::thread::scope(|scope| scope.spawn(works).join().unwrap());
    let own = processor_time_of_thread().unwrap() - own;
    let all = processor_time().unwrap() - all;
    // The system counts the process in ticks of its own.
    assert!(own < work / 4 && all > work * 9 / 10, "{own:?} of {all:?}");
}
