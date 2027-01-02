//! The longest files of the worst kinds, with how long each takes and how much memory.
//!
//! The high-water mark of a process never falls, so each test needs a process of its own. nextest gives it one.

use std::time::{Duration, Instant};

use rustix::time::{ClockId, clock_gettime};

use super::*;

/// A text of as many entries as fit into the longest file.
fn filled(open: &str, entry: impl Fn(usize) -> String, close: &str) -> String {
    let mut text = open.to_owned() + &entry(0);
    for entry in (1..).map(entry) {
        if text.len() + 1 + entry.len() + close.len() > NODE_FILE.bytes {
            break;
        }
        text = text + "," + &entry;
    }
    text + close
}

/// The most memory that this process has had, in KiB. Only Linux says it, and elsewhere this is 0.
fn high_water_mark() -> u64 {
    if !cfg!(target_os = "linux") {
        return 0;
    }
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let mut lines = status.lines();
    let peak = lines.find_map(|line| line.strip_prefix("VmHWM:")?.strip_suffix("kB"));
    peak.unwrap().trim().parse().unwrap()
}

fn is_read_within_the_limits(what: &str, text: &str) {
    assert!((NODE_FILE.bytes - 20..=NODE_FILE.bytes).contains(&text.len()));
    let before = high_water_mark();
    let begun = Instant::now();
    let is_read = read(text.as_bytes(), NODE_FILE).is_ok();
    let took = begun.elapsed();
    let more = high_water_mark() - before;
    println!("{what}: {took:.1?}, {more} KiB more memory");
    assert!(is_read);
    assert!(took < Duration::from_secs(10), "{took:?}");
    assert!(more < 64 * 1024, "{more} KiB");
}

#[test]
fn the_longest_file_of_many_keys_is_read_within_the_limits() {
    let text = filled("{", |at| format!("\n\"{at:x}\":1"), "}");
    is_read_within_the_limits("many keys", &text);
}

#[test]
fn the_longest_file_of_one_key_again_and_again_is_read_within_the_limits() {
    let text = filled("{", |_| "\n\"a\":1".to_owned(), "}");
    is_read_within_the_limits("one key again and again", &text);
}

#[test]
fn the_longest_file_of_many_small_objects_is_read_within_the_limits() {
    let text = filled("{\"a\":[", |_| "\n{}".to_owned(), "]}");
    is_read_within_the_limits("many small objects", &text);
}

#[test]
fn the_longest_file_of_many_numbers_is_read_within_the_limits() {
    let text = filled("{\"a\":[", |_| "1".to_owned(), "]}");
    is_read_within_the_limits("many numbers", &text);
}

#[test]
fn the_longest_file_of_many_lists_at_the_deepest_level_is_read_within_the_limits() {
    let text = filled("{\"a\":[", |_| "[[[[[[]]]]]]".to_owned(), "]}");
    is_read_within_the_limits("many lists at the deepest level", &text);
}

/// For how long this thread computed to read an object of `count` keys, in nanoseconds. What else the machine does in the
/// meantime is not in it.
fn work_for(count: usize) -> i64 {
    let keys: Vec<_> = (0..count).map(|at| format!("\"{at:05x}\":1")).collect();
    let text = format!("{{{}}}", keys.join(","));
    let bytes = text.len();
    let computed = || {
        let time = clock_gettime(ClockId::ThreadCPUTime);
        time.tv_sec * 1_000_000_000 + time.tv_nsec
    };
    let before = computed();
    assert!(read(text.as_bytes(), Bounds { bytes, ..NODE_FILE }).is_ok());
    computed() - before
}

/// Sixteen times as many keys are sixteen times the work, and would be 256 times if each were compared with all before it.
/// The limit is as far from the one as from the other.
#[test]
fn the_work_for_a_key_does_not_grow_with_the_number_of_keys_before_it() {
    let (few, many) = (work_for(5_000), work_for(80_000));
    println!("80,000 keys are {} times the work of 5,000", many / few);
    assert!(
        many < 64 * few,
        "{many} ns for 80,000 keys, {few} ns for 5,000"
    );
}
