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
fn a_folder_that_does_not_say_whether_the_clock_was_set_from_it_is_no_chip() {
    let folder = Folder::new();
    fs::create_dir_all(folder.0.join("rtc/rtc0")).unwrap();
    assert_eq!(read_all(&folder), Chip::None);
}

/// A folder that nobody may read is no machine without a chip. Root may read each.
#[test]
#[cfg(unix)]
fn chips_that_the_node_may_not_read_do_not_answer() {
    use std::os::unix::fs::PermissionsExt;

    /// Gives the rights back, also when the read panics. The folder cannot be removed without them.
    struct Open<'a>(&'a dyn Fn(u32) -> std::io::Result<()>);
    impl Drop for Open<'_> {
        fn drop(&mut self) {
            // A second panic here would end the process and hide the first.
            let _ = (self.0)(0o755);
        }
    }

    let folder = Folder::new();
    System::in_folder(&folder).chip("rtc0", "1\n", "77\n");
    let chips = folder.0.join("rtc");
    let may = |mode| fs::set_permissions(&chips, fs::Permissions::from_mode(mode));
    let open = Open(&may);
    may(0).unwrap();
    let is_root = fs::read_dir(&chips).is_ok();
    let says = read_all(&folder);
    drop(open);
    if is_root {
        eprintln!("Root: a folder without rights was not tested");
    } else {
        assert_eq!(says, Chip::Unreadable);
    }
}

/// Only a part of it is read, and what is there is no number.
#[test]
#[cfg(unix)]
fn a_file_without_an_end_is_no_answer_and_keeps_nobody_waiting() {
    let folder = Folder::new();
    System::in_folder(&folder).chip("rtc0", "1\n", "77\n");
    let time = folder.0.join("rtc/rtc0/since_epoch");
    fs::remove_file(&time).unwrap();
    std::os::unix::fs::symlink("/dev/zero", &time).unwrap();
    let mut reader = reader(&folder);
    assert_eq!(reader.read(Duration::from_secs(30)), Chip::Unreadable);
    assert!(reader.asked.is_none(), "the read is over");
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

#[test]
#[cfg(unix)]
fn a_chip_that_hangs_keeps_nobody_waiting_and_its_answer_is_there_later() {
    let folder = Folder::new();
    let pipe = System::in_folder(&folder).chip_that_hangs("rtc0");
    let mut reader = reader(&folder);
    for _ in 0..3 {
        assert_eq!(reader.read(Duration::ZERO), Chip::Unreadable);
    }
    fs::write(&pipe, "77\n").unwrap();
    assert_eq!(reader.read(Duration::from_secs(30)), tells(77));
}
