//! One bit of the file that is another one than it was. The index and the table then say different things of a row.

use std::fs;
use std::path::Path;

use DeviceState::{Offline, Online, Replaced};
use kelva_base::id::ID_LEN;

use super::*;

/// Everything is closed, this is done to the file, and the node starts.
fn starts_after(mut site: Site, does: impl FnOnce(&Path)) -> Site {
    let Kept {
        writer,
        store,
        folder,
    } = site.store.kept;
    drop((writer, store));
    let other = Connection::open(folder.store()).unwrap();
    let emptied = other.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0));
    assert_eq!(emptied, Ok(0));
    drop(other);
    does(&folder.store());
    site.store.kept = Kept::open(folder);
    site.starts_again();
    site
}

/// Flips the bits of `mask` in the byte that is `from_subject` after the begin of the subject of device 0 in the table.
fn flips(path: &Path, from_subject: isize, mask: u8) {
    let mut bytes = fs::read(path).unwrap();
    let row = format!("{}offline", device_id(0));
    let mut places = (0..bytes.len()).filter(|at| bytes[*at..].starts_with(row.as_bytes()));
    let (Some(place), None) = (places.next(), places.next()) else {
        panic!("one row");
    };
    // The record of a row begins with its own length and the types of the three values, in one byte each. Each type
    // of a text is 13 and twice its bytes.
    let types = [4, 13 + 2 * ID_LEN, 13 + 2 * "offline".len()].map(|it| u8::try_from(it).unwrap());
    assert_eq!(bytes[place - 4..place - 1], types);
    bytes[place.checked_add_signed(from_subject).unwrap()] ^= mask;
    fs::write(path, bytes).unwrap();
}

/// Device 0 has the damaged row. Device 1 was lost too and is back with the start, and device 2 is replaced ten minutes later.
#[test]
fn a_damaged_row_of_one_device_takes_nothing_from_what_is_told_of_the_others() {
    let last_letter = ID_LEN.cast_signed() - 1;
    for (what, place, mask, is_read, was) in [
        ("another valid id", last_letter, 1, true, "online"),
        // So that one goes on from this row.
        ("the id of device 2", 15, 1, true, "offline"),
        ("no id any more", last_letter, 0x80, false, "online"),
        ("the type of the subject", -3, 1, false, "online"),
        ("the type of the state", -2, 1, false, "online"),
    ] {
        for state in [Offline, Online] {
            let log = Log::new();
            let mut site = Site::new(3);
            site.says(1, Offline);
            site.becomes(Offline);
            let mut site = starts_after(site, |path| flips(path, place, mask));
            site.says(0, state);
            site.says(1, Online);
            site.run(11 * MINUTE, 30 * SECOND);
            site.says(2, Replaced);
            site.run(11 * MINUTE, 30 * SECOND);
            let what = format!("{what}, {state:?}: {:?}", site.store.kept.told());
            let of = |device| site.says_of(&device_id(device).to_string());
            let back = [("online", "offline", 30, 1), ("offline", "online", 690, 1)];
            assert_eq!(of(1), says(&back), "{what}");
            assert_eq!(of(2), says(&[(was, "replaced", 1350, 1)]), "{what}");
            // Nobody has changed anything by hand, and the log does not say so each second.
            assert_eq!(log.with("somebody has changed the row").len(), 0, "{what}");
            let unreadable = log.with("cannot be read and is taken away");
            assert_eq!(unreadable.len(), usize::from(!is_read), "{what}");
            // The line has what stands there, of whatever type it is.
            let there = [&device_id(0).to_string()[..ID_LEN - 1], "offline"];
            let has_it = |line: &String| there.iter().all(|it| line.contains(it));
            assert!(unreadable.iter().all(has_it), "{unreadable:?}");
        }
    }
}
