//! What the store says that it has written, beside what is in its files.

use proptest::prelude::*;

use super::checkpoint::{before, ended, fill_the_log, pages};
use super::guard::{PART, SHORT, endless, notes_with, patiently, service};
use super::*;
use crate::clock::Clock;
use crate::meter::{PartReading, Reading, Reason, Said, Written};

/// Reads the log as the format of SQLite has it, and knows nothing of the store.
struct LogFile {
    path: PathBuf,
    header: Vec<u8>,
    /// The header of each page. It has a sum over everything before it, so it changes with whatever is written there.
    pages: Vec<Vec<u8>>,
}

impl LogFile {
    /// What was written before this does not count.
    fn of(folder: &Folder) -> Self {
        let mut log = Self {
            path: folder.log(),
            header: Vec::new(),
            pages: Vec::new(),
        };
        log.written();
        log
    }

    /// How many bytes were written since this was asked last, when that was before the last change.
    fn written(&mut self) -> u64 {
        let bytes = fs::read(&self.path).unwrap();
        if bytes.is_empty() {
            return 0;
        }
        let (header, pages) = bytes.split_at(32);
        let size = u32::from_be_bytes(header[8..12].try_into().unwrap()) as usize;
        let pages = pages
            .chunks_exact(24 + size)
            .map(|page| page[..24].to_vec());
        let pages: Vec<_> = pages.collect();
        let is_new = |(place, page): &(usize, &Vec<u8>)| self.pages.get(*place) != Some(*page);
        let new = pages.iter().enumerate().filter(is_new).count();
        let its_header = if self.header == header { 0 } else { 32 };
        self.header = header.to_vec();
        self.pages = pages;
        (its_header + new * (24 + size)) as u64
    }
}

fn into_the_log(store: &Store) -> Reading {
    store.0.checkpointer.bytes.into_the_log.total()
}

fn into_the_database(store: &Store) -> Reading {
    store.0.checkpointer.bytes.into_the_database.total()
}

fn counted(bytes: u64) -> Reading {
    Reading::Known(bytes, Found::Counted)
}

fn bytes_of(reading: Reading) -> u64 {
    match reading {
        Reading::Known(bytes, _) => bytes,
        Reading::Unknown(_) => panic!("{reading}"),
    }
}

/// `pages` of the database.
fn at_most(pages: i64) -> Reading {
    Reading::Known(pages.unsigned_abs() * 4096, Found::AtMost)
}

/// Stores `rows` notes of 1 KB.
fn store_rows(writer: &mut Writer, rows: usize) {
    let long = "x".repeat(1_000);
    let changed =
        writer.change(|transaction| (0..rows).try_for_each(|_| insert(transaction, &long)));
    changed.unwrap();
}

/// Another process moves the log into the database, as far as nobody is in the way.
fn move_the_log(folder: &Folder) {
    let process = other(folder, "");
    let moves = "PRAGMA wal_checkpoint(PASSIVE)";
    // It is busy while the store does the same, as after a commit with which the log has a thousand pages.
    wait_until("it is moved", || {
        process.query_row(moves, [], |row| row.get(0)) == Ok(false)
    });
}

#[derive(Clone, Debug)]
enum Happens {
    Change(usize),
    TakenBack(usize),
    Checkpoint,
}

fn any_happens() -> impl Strategy<Value = Happens> {
    prop_oneof![
        5 => (1..150_usize).prop_map(Happens::Change),
        1 => (1..150_usize).prop_map(Happens::TakenBack),
        2 => Just(Happens::Checkpoint),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn whatever_is_stored_and_moved_the_store_counts_the_bytes_that_the_log_file_got(
        happens in proptest::collection::vec(any_happens(), 1..25)
    ) {
        let folder = Folder::new();
        let (store, mut writer) = open(&folder);
        let mut log = LogFile::of(&folder);
        // Nobody has moved the log yet, so each of its bytes was written once.
        let mut expected = fs::metadata(folder.log()).unwrap().len();
        prop_assert_eq!(into_the_log(&store), counted(expected));
        for happens in happens {
            match happens {
                Happens::Change(rows) => store_rows(&mut writer, rows),
                Happens::TakenBack(rows) => {
                    let taken_back = writer.change(|transaction| {
                        (0..rows).try_for_each(|_| insert(transaction, "taken back"))?;
                        Err::<(), _>(StoreError::TooMuch)
                    });
                    prop_assert!(taken_back.is_err());
                }
                Happens::Checkpoint => move_the_log(&folder),
            }
            expected += log.written();
            prop_assert_eq!(into_the_log(&store), counted(expected));
        }
    }
}

/// The number of the pages alone does not show it: it only grows.
#[test]
fn a_change_that_begins_the_log_anew_and_is_longer_than_all_that_was_there_counts_as_a_whole() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let mut log = LogFile::of(&folder);
    let before = bytes_of(into_the_log(&store));
    let (in_log, _) = pages(&folder);
    move_the_log(&folder);
    store_rows(&mut writer, 100);
    let (now, _) = pages(&folder);
    assert!(now > in_log, "{now} of {in_log}");
    let written = now.unsigned_abs() * 4_120 + 32;
    assert_eq!(log.written(), written);
    assert_eq!(into_the_log(&store), counted(before + written));
}

/// After a kill the next start goes on in the same log, and has not written what is in it.
#[test]
fn a_store_counts_from_when_it_was_opened_and_not_what_the_log_had_before() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    store_rows(&mut writer, 10);
    let folder = folder.as_after_a_kill();
    let mut log = LogFile::of(&folder);
    let (store, mut writer) = open(&folder);
    assert!(pages(&folder).0 > 0);
    assert_eq!(into_the_log(&store), counted(0));
    store_rows(&mut writer, 1);
    assert_eq!(into_the_log(&store), counted(log.written()));
}

#[expect(
    clippy::disallowed_methods,
    reason = "no hour of these tests matters, so they have the clock of the system"
)]
fn meter_of(store: &Store) -> Meter {
    let meter = Meter::new(Clock::system());
    store.add_to(&meter);
    meter
}

/// What a meter has of the log and of the database.
fn written_of(meter: &Meter) -> [Reading; 2] {
    let total = |part: PartReading| match part.said {
        Said::Written { total, .. } => Some(total),
        Said::Answered(_) => None,
    };
    let parts = meter.readings(PATIENCE).parts.into_iter();
    let totals: Vec<_> = parts.filter_map(total).collect();
    totals.try_into().unwrap()
}

#[test]
fn a_page_that_is_written_fifty_times_and_moved_once_is_told_as_at_most_and_not_as_counted() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    write(&mut writer, "0").unwrap();
    move_the_log(&folder);
    let meter = meter_of(&store);
    for number in 1..=50 {
        let changes = |transaction: &Transaction<'_>| {
            let sql = "UPDATE base_note SET words = ?";
            Ok::<_, StoreError>(transaction.execute(sql, [number])?)
        };
        assert_eq!(writer.change(changes), Ok(1));
    }
    let (in_log, moved) = pages(&folder);
    assert!(in_log >= 50 && moved == 0, "{in_log}, {moved}");
    drop((store, writer));
    assert!(!folder.log().exists(), "the meter keeps the store open");
    let size = fs::metadata(folder.file()).unwrap().len();
    assert!(size < 50 * 4096, "{size}");
    let [log, database] = written_of(&meter);
    assert_eq!(database, at_most(in_log));
    assert!(matches!(log, Reading::Known(_, Found::Counted)), "{log}");
}

/// A reader keeps the pages behind its moment in the log. The next checkpoint goes on from there.
#[test]
fn a_page_that_one_checkpoint_has_moved_does_not_count_again_with_the_next_one_of_the_same_log() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    store_rows(&mut writer, 10);
    let reader = open_to_read(&folder.file(), &[NOTES]).unwrap();
    let moment = reader.unchecked_transaction().unwrap();
    assert_eq!(notes_of(&moment).unwrap().len(), 10);
    fill_the_log(&mut writer);
    assert_eq!(ended(&store).failed, None);
    let (in_log, moved) = pages(&folder);
    assert!(0 < moved && moved < in_log, "{moved} of {in_log}");
    assert_eq!(into_the_database(&store), at_most(moved));
    drop(moment);
    write(&mut writer, "after it").unwrap();
    let first = pages(&folder).0;
    assert!(first > in_log);
    let is_counted =
        |pages| wait_until("it counts", || into_the_database(&store) == at_most(pages));
    is_counted(first);
    // The next one begins the log anew, and each of its pages counts.
    fill_the_log(&mut writer);
    is_counted(first + pages(&folder).0);
}

#[test]
fn a_checkpoint_that_fails_counts_as_if_it_had_moved_the_whole_log_and_so_does_the_next_one() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let full = ffi::Error::new(ffi::SQLITE_FULL);
    let mut fails = Some(rusqlite::Error::SqliteFailure(full, None));
    before(&store, move |_| fails.take().map_or(Ok(()), Err));
    fill_the_log(&mut writer);
    assert_eq!(ended(&store).failed, Some(StoreError::Full));
    let (in_log, _) = pages(&folder);
    assert_eq!(into_the_database(&store), at_most(in_log));
    write(&mut writer, "after it").unwrap();
    wait_until("it is moved", || store.checkpoints().failed.is_none());
    let (now, _) = pages(&folder);
    assert_eq!(into_the_database(&store), at_most(in_log + now));
}

/// SQLite says then that it has moved nothing: the number that it gives is that of the new log.
#[test]
fn a_log_that_begins_anew_before_the_checkpoint_has_read_its_numbers_counts_with_all_its_pages() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let bytes = &store.0.checkpointer.bytes;
    let looks = other(&folder, "");
    let salts = bytes.salts();
    let mut last = None;
    // Nothing was moved, and the log goes on.
    bytes.moved(&looks, salts, (3, 0), &mut last);
    store_rows(&mut writer, 100);
    bytes.moved(&looks, salts, (3, 0), &mut last);
    assert_eq!(into_the_database(&store), at_most(0));
    // A shorter log, and one that is longer than the one before.
    let mut expected = 0;
    for rows in [1, 200] {
        let salts = bytes.salts();
        let (in_log, _) = pages(&folder);
        move_the_log(&folder);
        store_rows(&mut writer, rows);
        bytes.moved(&looks, salts, (in_log.unsigned_abs(), 0), &mut last);
        expected += in_log;
        assert_eq!(into_the_database(&store), at_most(expected));
    }
}

/// The other way would be a number that has missed some, and nobody would see that.
#[test]
fn a_log_whose_header_cannot_be_read_makes_its_number_unknown_and_not_smaller() {
    let folder = Folder::new();
    let (store, _writer) = open(&folder);
    let own = Written::of(Found::Counted);
    let log = fs::OpenOptions::new().write(true).open(folder.log());
    log.unwrap().set_len(10).unwrap();
    store.0.checkpointer.committed(5, Some(&own));
    let unknown = Reading::Unknown(Reason::NotRead);
    assert_eq!([into_the_log(&store), own.total()], [unknown; 2]);
}

#[test]
fn what_the_writers_of_a_service_store_has_a_number_of_its_own_and_is_in_that_of_the_store_too() {
    let folder = Folder::new();
    let (store, mut core) = open(&folder);
    let own = store.written_by(PART);
    assert_eq!(own.total(), counted(0));
    let mut log = LogFile::of(&folder);
    let mut first = service(&store, SHORT);
    let mut bytes = log.written();
    assert_eq!(own.total(), counted(bytes));
    let mut stores = |service: &mut ServiceWriter| {
        assert!(patiently(service, &notes_with(&["one"])).0.is_ok());
        bytes += log.written();
        assert_eq!(own.total(), counted(bytes));
    };
    stores(&mut first);
    // The one that takes its place goes on with the same number.
    let mut next = service(&store, SHORT);
    stores(&mut next);
    let before = [own.total(), into_the_log(&store)];
    // One that the guard has ended is in no log.
    let [endless, ..] = endless();
    let endless = Prepared::of(Some(endless), Vec::new()).unwrap();
    assert!(next.change(&endless).is_err());
    assert_eq!([own.total(), into_the_log(&store)], before);
    write(&mut core, "of the core").unwrap();
    assert_eq!(own.total(), before[0]);
    assert_ne!(into_the_log(&store), before[1]);
}

#[test]
fn a_store_that_has_closed_still_says_who_held_its_lock_and_how_long_changes_waited() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let meter = meter_of(&store);
    write(&mut writer, "one").unwrap();
    let (times, waits) = (store.lock_times(), store.longest_waits());
    drop((store, writer));
    assert!(!folder.log().exists(), "the meter keeps the store open");
    let parts = meter.readings(PATIENCE).parts.into_iter();
    let answers = parts.filter_map(|part| match part.said {
        Said::Answered(answer) => Some(answer.unwrap()),
        Said::Written { .. } => None,
    });
    let expected = [
        Answer::Held(times, Found::Counted),
        Answer::Waited(waits, Found::Counted),
    ];
    assert_eq!(answers.collect::<Vec<_>>(), expected);
}
