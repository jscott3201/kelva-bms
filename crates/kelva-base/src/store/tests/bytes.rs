//! What the store says that it has written, beside what is in its files.

use std::panic::{AssertUnwindSafe, catch_unwind};

use proptest::prelude::*;
use rusqlite::types::Value;

use super::checkpoint::{before, ended, fill_the_log, pages};
use super::disk_errors::{Cut, insert_with_no_room, is_io_error, read_a_cut_log};
use super::guard::{PART, SHORT, endless, note, notes_with, patiently, refused, service};
use super::*;
use crate::clock::Clock;
use crate::meter::{PartReading, Reading, Reason, Said, Written};
use crate::store::bytes::{Bytes, IN_MEMORY};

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
        let mut found = Found::Counted;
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
                    found = Found::Estimated;
                }
                Happens::Checkpoint => move_the_log(&folder),
            }
            expected += log.written();
            prop_assert_eq!(into_the_log(&store), Reading::Known(expected, found));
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
        Said::Answered(_) | Said::Memory(_) => None,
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

/// This one has moved every page before it fails, which is the most that one can. The file of the log is as long as the log
/// ever was, and that is no sign of what is in it.
#[test]
fn a_checkpoint_that_fails_with_a_short_log_in_a_long_file_counts_the_log_and_that_is_still_at_most()
 {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    fill_the_log(&mut writer);
    assert_eq!(ended(&store).failed, None);
    let (first, _) = pages(&folder);
    assert_eq!(into_the_database(&store), at_most(first));
    let old = fs::read(folder.file()).unwrap();
    let full = ffi::Error::new(ffi::SQLITE_FULL);
    let mut fails = Some(rusqlite::Error::SqliteFailure(full, None));
    before(&store, move |connection| {
        let Some(error) = fails.take() else {
            return Ok(());
        };
        connection.query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |_| Ok(()))?;
        Err(error)
    });
    store_rows(&mut writer, 1_200);
    wait_until("it has failed", || store.checkpoints().failed.is_some());
    let (in_log, moved) = pages(&folder);
    assert!(
        moved == in_log && in_log < first,
        "{moved}, {in_log}, {first}"
    );
    assert_eq!(into_the_database(&store), at_most(first + in_log));
    let new = fs::read(folder.file()).unwrap();
    let is_new = |(place, page): &(usize, &[u8])| old.chunks(4_096).nth(*place) != Some(*page);
    let written = new.chunks(4_096).enumerate().filter(is_new).count();
    assert!(written > 0 && written <= usize::try_from(in_log).unwrap());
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

/// SQLite only grows a log before it begins it anew, so a shorter one is another, whatever its header says.
#[test]
fn a_log_that_is_shorter_after_a_checkpoint_than_it_was_counts_with_all_the_pages_that_it_had() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    store_rows(&mut writer, 5);
    let bytes = &store.0.checkpointer.bytes;
    let more = pages(&folder).0 + 1;
    let looks = other(&folder, "");
    let had = (more.unsigned_abs(), 0);
    bytes.moved(&looks, bytes.salts(), had, &mut None);
    assert_eq!(into_the_database(&store), at_most(more));
}

const NOT_READ: Reading = Reading::Unknown(Reason::NotRead);

/// The other way would be a number that has missed some, and nobody would see that. The header is there again for the
/// second commit, and nobody knows then how long the log was before it.
#[test]
fn a_header_that_cannot_be_read_makes_its_writer_and_the_next_one_unknown_and_no_other() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    store_rows(&mut writer, 5);
    let bytes = &store.0.checkpointer.bytes;
    let now = pages(&folder).0.unsigned_abs();
    let whole = fs::read(folder.log()).unwrap();
    let of_a_commit = |added| {
        let own = Written::of(Found::Counted);
        bytes.committed(now + added, Some(&own));
        own.total()
    };
    assert_eq!(of_a_commit(1), counted(4_120));
    cut_the_log(&folder);
    assert_eq!(of_a_commit(100), NOT_READ);
    fs::write(folder.log(), whole).unwrap();
    let after = [101, 102, 104].map(of_a_commit);
    assert_eq!(after, [NOT_READ, counted(4_120), counted(2 * 4_120)]);
    assert_eq!(into_the_log(&store), NOT_READ);
}

/// Leaves less of the log than its header, for as long as SQLite does not need it.
fn cut_the_log(folder: &Folder) {
    let log = fs::OpenOptions::new().write(true).open(folder.log());
    log.unwrap().set_len(10).unwrap();
}

/// Whoever opens the store gets no error for that: this makes the numbers as the opening does.
#[test]
fn a_log_that_cannot_be_read_when_the_store_opens_takes_its_numbers_away_and_nothing_else() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    store_rows(&mut writer, 5);
    let [log, aside] = [folder.log(), folder.log().with_extension("aside")];
    let opened_with = |pages| {
        let bytes = Bytes::of(&store.0.files, pages, 4_096);
        let first = bytes.into_the_log.total();
        bytes.committed(pages + 1, None);
        [first, bytes.into_the_log.total()]
    };
    assert_eq!(opened_with(7), [counted(0), counted(4_120)]);
    let looks = other(&folder, "SELECT count(*) FROM base_note");
    fs::rename(&log, &aside).unwrap();
    assert_eq!([opened_with(7), opened_with(0)], [[NOT_READ; 2]; 2]);
    let gone = Bytes::of(&store.0.files, 7, 4_096);
    gone.has_failed_to_move(&looks, gone.salts());
    assert_eq!(gone.into_the_database.total(), NOT_READ);
    // Another file with the same bytes.
    fs::copy(&aside, &log).unwrap();
    assert_eq!(opened_with(7), [NOT_READ; 2]);
    fs::rename(&aside, &log).unwrap();
    cut_the_log(&folder);
    assert_eq!(opened_with(7), [NOT_READ; 2]);
    // The log of a new store has no header yet.
    assert_eq!(opened_with(0)[0], counted(0));
}

/// It has no index, so a row changes one page.
const PAGES: Shape = Shape {
    name: "base_page",
    table: "CREATE TABLE base_page (number INTEGER PRIMARY KEY, words TEXT NOT NULL, turn INTEGER NOT NULL) STRICT",
    indexes: &[],
};

/// A store that has 600 rows, each on a page of its own, from changes that are not large.
fn open_with_600_pages(folder: &Folder) -> (Store, Writer) {
    let store = Store::open(&folder.file()).unwrap();
    let mut writer = store.writer(&[PAGES]).unwrap();
    let row = "x".repeat(3_000);
    for _ in 0..600 / 100 {
        let changed = writer.change(|change| {
            let sql = "INSERT INTO base_page (words, turn) VALUES (?, 1)";
            let mut rows = 0..100;
            rows.try_for_each(|_| change.execute(sql, [&row]).map(drop))?;
            Ok::<_, StoreError>(())
        });
        changed.unwrap();
    }
    (store, writer)
}

/// Changes the first so many of these pages. One whose bytes stay the same would not be written.
const CHANGE: &str = "UPDATE base_page SET turn = turn + 1 WHERE number <= :pages";

/// It is SQLite that decides how many, so this fails when that changes. The last change shows that the log is looked at
/// before the commit.
#[test]
fn a_change_of_400_pages_is_not_in_the_log_before_its_commit_however_often_it_changes_them() {
    let folder = Folder::new();
    let (store, mut writer) = open_with_600_pages(&folder);
    let mut log = LogFile::of(&folder);
    let mut change = |pages: u64| {
        let mut early = 0;
        let changed = writer.change(|change| {
            for _ in 0..3 {
                change.execute(CHANGE, [pages.cast_signed()])?;
            }
            early = log.written();
            Ok::<_, StoreError>(())
        });
        changed.unwrap();
        [early, log.written()]
    };
    let before = bytes_of(into_the_log(&store));
    assert_eq!(change(IN_MEMORY), [0, IN_MEMORY * 4_120]);
    assert_eq!(into_the_log(&store), counted(before + IN_MEMORY * 4_120));
    assert!(change(600)[0] > 0);
}

fn found_of(reading: Reading) -> Found {
    match reading {
        Reading::Known(_, found) => found,
        Reading::Unknown(_) => panic!("{reading}"),
    }
}

/// The other way would be a number that is told as counted and is several times too low.
#[test]
fn a_change_of_more_pages_makes_the_numbers_of_its_writer_and_of_the_log_estimated_until_the_next_start()
 {
    let folder = Folder::new();
    let (store, mut core) = open_with_600_pages(&folder);
    let mut log = LogFile::of(&folder);
    let parts = [PART, "another part"];
    let writers = parts.map(|part| store.service_writer(part, &[PAGES], PATIENCE).unwrap());
    let [mut large, mut another] = writers;
    let of = parts.map(|part| store.written_by(part));
    let in_all = || [into_the_log(&store), of[0].total(), of[1].total()];
    let found = || in_all().map(found_of);
    let change = |pages: u64| {
        let pages = Value::Integer(pages.cast_signed());
        let change = Statement::new(CHANGE, vec![(":pages", pages)]);
        Prepared::of(None, vec![Step::Run(change)]).unwrap()
    };
    let small = change(1);
    assert!(patiently(&mut large, &change(IN_MEMORY)).0.is_ok());
    assert_eq!(found(), [Found::Counted; 3]);
    let before = in_all().map(bytes_of);
    log.written();
    assert!(patiently(&mut large, &change(IN_MEMORY + 1)).0.is_ok());
    let expected = [Found::Estimated, Found::Estimated, Found::Counted];
    assert_eq!(found(), expected);
    let after = in_all().map(bytes_of);
    let added = log.written();
    assert!(added > IN_MEMORY * 4_120);
    assert_eq!(after, [before[0] + added, before[1] + added, before[2]]);
    // It stays so with small changes, and when the log begins anew.
    for _ in 0..2 {
        assert!(patiently(&mut large, &small).0.is_ok());
        assert!(patiently(&mut another, &small).0.is_ok());
        let of_the_core = core.change(|it| Ok::<_, StoreError>(it.execute(CHANGE, [1])?));
        assert_eq!(of_the_core, Ok(1));
        assert_eq!(found(), expected);
        move_the_log(&folder);
    }
    drop((large, another, core, store));
    let store = Store::open(&folder.file()).unwrap();
    assert_eq!(into_the_log(&store), counted(0));
}

/// What a service tries, and what ends it.
type Tries = fn(&Folder, &mut ServiceWriter);

const BUSY: Tries = |folder, service| {
    let _process = other(folder, "BEGIN IMMEDIATE");
    service.wait_at_most(Duration::ZERO);
    let busy = service.change(&notes_with(&["one"]));
    assert_eq!(busy, refused(StoreError::Busy));
};

const CONDITION: Tries = |_, service| {
    let nothing = Statement::new("DELETE FROM base_note WHERE number = 0", Vec::new());
    let change = Prepared::of(Some(nothing), vec![Step::Run(note("one"))]);
    assert_eq!(service.change(&change.unwrap()), Ok(Done::AlreadyThere));
};

const NO_TABLE: Tries = |_, service| {
    let nowhere = Statement::new("DELETE FROM base_nowhere", Vec::new());
    let change = Prepared::of(None, vec![Step::Run(nowhere)]);
    assert!(service.change(&change.unwrap()).is_err());
};

const AFTER_A_ROW: Tries = |_, service| {
    let nowhere = Statement::new("DELETE FROM base_nowhere", Vec::new());
    let change = Prepared::of(None, vec![Step::Run(note("one")), Step::Run(nowhere)]);
    assert!(service.change(&change.unwrap()).is_err());
};

/// It has changed no row when the guard ends it.
const GUARD: Tries = |_, service| {
    let [_, endless, ..] = endless();
    let too_long = service.change(&Prepared::of(Some(endless), Vec::new()).unwrap());
    assert_eq!(too_long, refused(StoreError::HeldTooLong(SHORT)));
};

/// It has changed no row either: the disk fails while it reads.
const DISK: Tries = |folder, service| {
    let failed = service
        .inner()
        .change(|change| read_a_cut_log(folder, change));
    assert!(matches!(failed, Err(ChangeError::NotStored(error)) if is_io_error(&error)));
};

/// The only row is the one that finds no room.
const FULL_DISK: Tries = |_, service| {
    let full = |change: &Transaction<'_>| Ok::<_, StoreError>(insert_with_no_room(change)?);
    let full = service.inner().change(full);
    assert_eq!(full, Err(ChangeError::NotStored(StoreError::Full)));
};

/// The closure keeps the error to itself, as in the next one, and says that all is well.
const DISK_UNTOLD: Tries = |folder, service| {
    let untold = service.inner().change(|change| {
        let _cut = Cut::of(folder);
        change.execute_batch("PRAGMA shrink_memory")?;
        let read = change.query_row("SELECT max(words) FROM base_note", [], |_| Ok(()));
        assert!(read.is_err());
        Ok::<_, StoreError>(())
    });
    assert!(matches!(untold, Err(ChangeError::NotStored(_))));
};

const FULL_DISK_UNTOLD: Tries = |_, service| {
    let untold = service.inner().change(|change| {
        assert!(insert_with_no_room(change).is_err());
        Ok::<_, StoreError>(())
    });
    assert!(matches!(untold, Err(ChangeError::NotStored(_))));
};

const PANIC: Tries = |_, service| {
    let mut panics = || {
        service
            .inner()
            .change(|_| -> Result<(), StoreError> { panic!("a bug") })
    };
    assert!(catch_unwind(AssertUnwindSafe(&mut panics)).is_err());
};

/// Nobody can say of these how much they have written, and it is in no commit. The last step of a change is with the other
/// tests of a disk that fails.
#[test]
fn a_change_that_is_taken_back_makes_its_numbers_estimated_unless_it_has_changed_nothing() {
    let cases: [(Found, Duration, Tries); 10] = [
        (Found::Counted, PATIENCE, BUSY),
        (Found::Counted, PATIENCE, CONDITION),
        (Found::Counted, PATIENCE, NO_TABLE),
        (Found::Estimated, PATIENCE, AFTER_A_ROW),
        (Found::Estimated, SHORT, GUARD),
        (Found::Estimated, PATIENCE, DISK),
        (Found::Estimated, PATIENCE, FULL_DISK),
        (Found::Estimated, PATIENCE, DISK_UNTOLD),
        (Found::Estimated, PATIENCE, FULL_DISK_UNTOLD),
        (Found::Estimated, PATIENCE, PANIC),
    ];
    for (at, (expected, limit, tries)) in cases.into_iter().enumerate() {
        let folder = Folder::new();
        let (store, mut core) = open(&folder);
        let mut service = service(&store, limit);
        write(&mut core, "to read").unwrap();
        let [own, another] = [PART, "another part"].map(|part| store.written_by(part));
        let all = || [into_the_log(&store), own.total(), another.total()];
        let before = all().map(bytes_of);
        tries(&folder, &mut service);
        let [log, own, another] = before;
        let expected = [
            Reading::Known(log, expected),
            Reading::Known(own, expected),
            counted(another),
        ];
        assert_eq!(all(), expected, "{at}");
    }
}

#[test]
fn what_the_writers_of_a_service_store_has_a_number_of_its_own_and_is_in_that_of_the_store_too() {
    let folder = Folder::new();
    let (store, mut core) = open(&folder);
    let own = store.written_by(PART);
    assert_eq!(own.total(), counted(0));
    let mut log = LogFile::of(&folder);
    let mut first = service(&store, PATIENCE);
    let mut bytes = log.written();
    assert_eq!(own.total(), counted(bytes));
    let mut stores = |service: &mut ServiceWriter| {
        assert!(patiently(service, &notes_with(&["one"])).0.is_ok());
        bytes += log.written();
        assert_eq!(own.total(), counted(bytes));
    };
    stores(&mut first);
    // The one that takes its place goes on with the same number.
    stores(&mut service(&store, PATIENCE));
    let before = [own.total(), into_the_log(&store)];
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
        Said::Written { .. } | Said::Memory(_) => None,
    });
    let expected = [
        Answer::Held(times, Found::Counted),
        Answer::Waited(waits, Found::Counted),
    ];
    assert_eq!(answers.collect::<Vec<_>>(), expected);
}
