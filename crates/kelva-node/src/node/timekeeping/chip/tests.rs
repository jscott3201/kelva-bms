//! That the chip which counts is the one that the system took its time from, and that a file with anything else in it than a
//! number is no time.

use std::fs;

use kelva_base::clock::SimulatedClock;

use super::*;
use crate::node::tests::building::{Folder, System};

/// When the system clock of a test stands still.
const NOW: u64 = 1_800_000_000;

fn reader(folder: &Folder) -> Reader {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH + Duration::from_secs(NOW));
    Reader::new(folder.0.join("rtc"), clock.clock())
}

/// What the chips in this folder say.
fn read_all(folder: &Folder) -> Chip {
    reader(folder).read(Duration::from_secs(30))
}

fn tells(seconds: u64) -> Chip {
    Chip::Tells {
        chip: UNIX_EPOCH + Duration::from_secs(seconds),
        system: UNIX_EPOCH + Duration::from_secs(NOW),
    }
}

#[test]
fn the_time_is_that_of_the_chip_that_the_system_clock_was_set_from() {
    let folder = Folder::new();
    let system = System::in_folder(&folder);
    assert_eq!(
        read_all(&folder),
        Chip::None,
        "a machine without a clock chip"
    );
    system.chip("rtc1", "0\n", "1800000000\n");
    assert_eq!(
        read_all(&folder),
        Chip::None,
        "the system clock was set from none"
    );
    system.chip("rtc0", "1\n", "77\n");
    assert_eq!(read_all(&folder), tells(77));
    system.chip("rtc2", "x\n", "1800000000\n");
    assert_eq!(read_all(&folder), tells(77), "one that says so is enough");
}

#[test]
fn a_chip_whose_files_hold_no_number_does_not_answer() {
    let too_long = "0".repeat(21) + "7\n";
    for text in [
        "",
        "\n",
        "-5\n",
        "+5\n",
        " 5\n",
        "5 \n",
        "5\n\n",
        "0x5\n",
        "5.0\n",
        "\u{665}\n",
        &too_long,
        "18446744073709551616\n",
        "18446744073709551615\n",
    ] {
        let folder = Folder::new();
        System::in_folder(&folder).chip("rtc0", "1\n", text);
        assert_eq!(read_all(&folder), Chip::Unreadable, "{text:?}");
    }
    let folder = Folder::new();
    System::in_folder(&folder).chip("rtc0", "yes\n", "1800000000\n");
    assert_eq!(read_all(&folder), Chip::Unreadable, "it can be the one");
    System::in_folder(&folder).chip("rtc0", "1\n", "7\n");
    fs::remove_file(folder.0.join("rtc/rtc0/since_epoch")).unwrap();
    assert_eq!(read_all(&folder), Chip::Unreadable);
    fs::write(folder.0.join("rtc/rtc0/since_epoch"), [0xff, 0xfe]).unwrap();
    assert_eq!(read_all(&folder), Chip::Unreadable, "it is no text");
}

/// Whoever opens a pipe waits until somebody writes to it.
#[test]
#[cfg(unix)]
fn a_chip_that_hangs_keeps_nobody_waiting_and_its_answer_is_there_later() {
    let folder = Folder::new();
    System::in_folder(&folder).chip("rtc0", "1\n", "");
    let pipe = folder.0.join("rtc/rtc0/since_epoch");
    fs::remove_file(&pipe).unwrap();
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    let mut reader = reader(&folder);
    for _ in 0..3 {
        assert_eq!(reader.read(Duration::ZERO), Chip::Unreadable);
    }
    fs::write(&pipe, "77\n").unwrap();
    assert_eq!(reader.read(Duration::from_secs(30)), tells(77));
}
