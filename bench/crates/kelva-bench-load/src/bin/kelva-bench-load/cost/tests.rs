//! That the numbers are the system's, in the units that they say. How many files a run may open is tested with the
//! program, because a limit that was lowered stays so for the whole process.

use std::hint::black_box;
use std::time::Instant;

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
    let begin = Instant::now();
    let (time, memory) = (processor_time().unwrap(), peak_memory().unwrap());
    let block = black_box(vec![1_u8; 64 * MIB as usize]);
    let used = || processor_time().unwrap() - time;
    while used() < Duration::from_millis(50) && begin.elapsed() < Duration::from_secs(20) {
        black_box(block[..4096].iter().map(|it| u64::from(*it)).sum::<u64>());
    }
    assert!(used() >= Duration::from_millis(50), "{:?}", used());
    // One thread works, so it cannot have used more time than went by. The other one is the test harness.
    assert!(used() < begin.elapsed() * 2, "{:?}", used());
    let more = peak_memory().unwrap() - memory;
    assert!((60 * MIB..200 * MIB).contains(&more), "{more} bytes");
}
