//! Which copy of the zone data answers, and what local time it gives. The operating system's copy is one that the test
//! makes. Its file for a zone holds the rules of Tokyo, so that the offset says which copy a zone comes from.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod choice;
mod conversion;
mod environment;
mod hostile_files;
mod names;
mod words;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::system::{BEGINNING, LONGEST_FILE};
use super::*;

/// The tests make files that are as long as these bounds, so with another value they do not compile.
const _: () = assert!(BEGINNING == 64 && LONGEST_FILE == 64 * 1024);

/// Releases that are later and earlier than any bundled one.
const LATER: &str = "9999a";
const EARLIER: &str = "1996a";

const HOUR: i32 = 3600;

/// The offset by the rules that a file of the made-up copy holds.
const TOKYO: i32 = 9 * HOUR;

/// A copy of the zone data in a folder that is gone when the test ends.
struct MadeUpCopy(PathBuf);

impl MadeUpCopy {
    /// With nothing in it.
    fn empty() -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("kelva-zones-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        // One that a killed test of an earlier process with this number left behind.
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }

    /// Of `release`, as Linux says it, with a file for Chicago, for Paris and for each of `others`.
    fn of(release: &str, others: &[&str]) -> Self {
        let copy = Self::empty();
        copy.put("tzdata.zi", format!("# version {release}\n# a comment\n"));
        for zone in [CHICAGO, PARIS].iter().chain(others) {
            copy.put(zone, bundled_file("Asia/Tokyo"));
        }
        copy
    }

    fn path(&self, file: &str) -> PathBuf {
        self.0.join(file)
    }

    /// Puts a file there, and the folders above it.
    fn put(&self, file: &str, bytes: impl AsRef<[u8]>) {
        let path = self.path(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn remove(&self, file: &str) {
        fs::remove_file(self.path(file)).unwrap();
    }

    fn zones(&self) -> SystemZones {
        SystemZones::at(&self.0)
    }
}

impl Drop for MadeUpCopy {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn bundled_file(zone: &str) -> &'static [u8] {
    jiff_tzdb::get(zone).unwrap().1
}

/// A zone file that is made by hand. The clocks begin with the offset `first`, and `changes` has the instants of the
/// changes and the offset from each on, all in seconds. `rule` is for the time after the last one and has to agree with
/// it: two hours are `BBB` and summer time where the rule has that, and every other offset is `AAA`. The block for
/// readers of the first version of the format has the same changes as the other one, as on Debian, and none of the leap
/// seconds.
fn made_by_hand(first: i32, changes: &[(i64, i32)], leap_seconds: &[i64], rule: &str) -> Vec<u8> {
    let kinds = changes.len() + 1;
    let block = |unused: usize, leap_seconds: &[i64]| {
        let mut bytes = b"TZif2".to_vec();
        bytes.resize(20, 0);
        for count in [kinds, kinds, leap_seconds.len(), changes.len(), kinds, 8] {
            bytes.extend(u32::try_from(count).unwrap().to_be_bytes());
        }
        for (at, _) in changes {
            bytes.extend(&at.to_be_bytes()[unused..]);
        }
        bytes.extend((1..).take(changes.len()));
        for offset in iter::once(first).chain(changes.iter().map(|(_, offset)| *offset)) {
            let is_summer = u8::from(offset == 2 * HOUR && rule.contains("BBB"));
            bytes.extend(
                offset
                    .to_be_bytes()
                    .into_iter()
                    .chain([is_summer, 4 * is_summer]),
            );
        }
        bytes.extend(b"AAA\0BBB\0");
        for (at, total) in leap_seconds.iter().zip(1_i32..) {
            bytes.extend(&at.to_be_bytes()[unused..]);
            bytes.extend(total.to_be_bytes());
        }
        // The marks for standard time and for UTC.
        bytes.resize(bytes.len() + 2 * kinds, 0);
        bytes
    };
    let rule = format!("\n{rule}\n").into_bytes();
    [block(4, &[]), block(0, leap_seconds), rule].concat()
}

/// Two hours more than UTC, but for the hour that begins on 10 April at 00:00 UTC.
const ONE_WINTER_HOUR: &str = "AAA0BBB-2,J100/1,J100/2";

fn name(raw: &str) -> ZoneName {
    ZoneName::new(raw).unwrap()
}

/// `zone` from the bundled copy.
fn bundled(zone: &str) -> TimeZone {
    choose(&name(zone), &SystemZones::at("/no/such/folder")).unwrap()
}

const CHICAGO: &str = "America/Chicago";
const PARIS: &str = "Europe/Paris";

/// Chooses for a site in Chicago, and gives the reason. This checks that both zones come from the copy that the reason
/// speaks for.
fn reason_for(copy: &MadeUpCopy) -> Reason {
    let zone = choose(&name(CHICAGO), &copy.zones()).unwrap();
    let paris = zone.data().zone(&name(PARIS)).unwrap();
    let reason = zone.data().reason();
    let (source, release, offsets) = match reason {
        Reason::SystemIsNewer => (Source::System, LATER, [TOKYO, TOKYO]),
        _ => (Source::Bundled, jiff_tzdb::VERSION, [-6 * HOUR, HOUR]),
    };
    for data in [zone.data(), paris.data()] {
        assert_eq!((data.source(), data.release().as_str()), (source, release));
        assert_eq!(data.reason(), reason);
    }
    assert_eq!([&zone, &paris].map(winter_offset), offsets, "{reason:?}");
    reason
}

/// The instant that `text` names, such as `2026-03-08T08:00:00Z`.
fn utc(text: &str) -> SystemTime {
    text.parse::<Timestamp>().unwrap().try_into().unwrap()
}

/// The offset in `zone` in January 2026, when Chicago is 6 hours behind UTC and Paris 1 hour ahead.
fn winter_offset(zone: &TimeZone) -> i32 {
    let january = zone.local_time(utc("2026-01-15T12:00:00Z")).unwrap();
    january.offset_seconds
}
