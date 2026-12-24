//! A service holds the lock for too long, or somebody else does.

use std::sync::mpsc;
use std::time::Instant;

use rusqlite::types::Value;

use super::*;
use crate::journal::NotAppended;

/// The name of the service of these tests.
pub(super) const PART: &str = "recorder of notes";

/// What its changes may take. A change that does next to nothing can take longer on a machine that stands still.
pub(super) const SHORT: Duration = Duration::from_millis(50);

/// Numbers without an end. Nothing but an interrupt ends a statement that asks for all of them.
const ENDLESS: &str = "WITH RECURSIVE n (x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n)";

pub(super) type Refused = ChangeError<NotAppended>;

pub(super) fn refused(error: StoreError) -> Result<Done, Refused> {
    Err(ChangeError::NotStored(error.into()))
}

pub(super) fn service(store: &Store, limit: Duration) -> ServiceWriter {
    let writer = store.service_writer(PART, &[NOTES], limit).unwrap();
    assert_eq!(writer.has_no_generation(), None);
    writer
}

pub(super) fn text(words: &str) -> Value {
    Value::Text(words.to_owned())
}

/// Stores one note, whose number is the one of the row.
pub(super) fn note(words: &str) -> Statement {
    let sql = "INSERT INTO base_note (words) VALUES (:words) RETURNING number";
    Statement::new(sql, vec![(":words", text(words))])
}

pub(super) fn notes_with(words: &[&str]) -> Prepared {
    let steps = words.iter().map(|words| Step::Run(note(words)));
    Prepared::of(None, steps.collect()).unwrap()
}

/// Statements of each kind that a service has, which go on for ever. The first of them stores rows all the while.
pub(super) fn endless() -> [Statement; 4] {
    static SQL: std::sync::OnceLock<[String; 4]> = std::sync::OnceLock::new();
    let sql = SQL.get_or_init(|| {
        [
            "INSERT INTO base_note (words) {} SELECT 'half' FROM n WHERE x % 1000 = 0",
            "UPDATE base_note SET words = ({} SELECT count(*) FROM n)",
            "DELETE FROM base_note WHERE number = ({} SELECT count(*) FROM n)",
            "INSERT INTO base_note VALUES (1, 'half') ON CONFLICT DO UPDATE SET words = ({} SELECT max(x) FROM n)",
        ]
        .map(|sql| sql.replace("{}", ENDLESS))
    });
    sql.each_ref()
        .map(|sql| Statement::new(sql.as_str(), Vec::new()))
}

/// How many changes the guard has ended, whosever doing it was. A test that has a thread compute cannot say that: on a busy
/// machine the thread may get less than half of the time.
pub(super) fn all(trips: &Trips) -> u64 {
    trips.own() + trips.of_the_disk()
}

/// Tries `change` at once, whatever pause the writer has, and again for as long as the machine is too slow for it. Says how
/// often it was.
pub(super) fn patiently(
    writer: &mut ServiceWriter,
    change: &Prepared,
) -> (Result<Done, Refused>, u64) {
    let wait = Wait::of(PATIENCE);
    let mut ended = 0;
    loop {
        writer.pass_over_the_pause();
        match writer.change(change) {
            Err(ChangeError::NotStored(NotAppended::Store(StoreError::HeldTooLong(_))))
                if !wait.left().is_zero() =>
            {
                ended += 1;
            }
            done => return (done, ended),
        }
    }
}

#[test]
fn a_statement_that_does_not_end_is_ended_with_its_whole_change_and_the_next_one_is_stored() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut service = service(&store, SHORT);
    let trips = service.trips();
    let (done, mut ended) = patiently(&mut service, &notes_with(&["before"]));
    assert_eq!(done, Ok(Done::Stored(Some(1))));
    mark(service.inner());
    for (number, endless) in (2..).zip(endless()) {
        let steps = vec![Step::Run(note("half")), Step::Run(endless.clone())];
        for change in [
            Prepared::of(None, steps),
            Prepared::of(Some(endless), vec![Step::Run(note("half"))]),
        ] {
            service.pass_over_the_pause();
            let too_long = service.change(&change.unwrap());
            assert_eq!(too_long, refused(StoreError::HeldTooLong(SHORT)));
            ended += 1;
            assert_eq!(all(&trips), ended);
        }
        // SQLite is well, so the connection is the same.
        assert!(is_marked(service.inner()));
        let (done, too_slow) = patiently(&mut service, &notes_with(&["after"]));
        assert_eq!(done, Ok(Done::Stored(Some(number))));
        ended += too_slow;
    }
    assert_eq!(all(&trips), ended);
    let expected = ["before", "after", "after", "after", "after"];
    assert_eq!(notes(&folder), expected);
}

/// A statement of a few steps, of which SQLite asks nobody whether it may go on. One of them takes long on any machine.
fn slow_and_never_asked() -> Statement {
    let sql = "INSERT INTO base_note (words) SELECT 'slow' WHERE length(randomblob(20000000)) > 0";
    Statement::new(sql, Vec::new())
}

#[test]
fn a_change_whose_time_runs_out_between_two_statements_does_nothing_more_and_is_not_stored() {
    const TINY: Duration = Duration::from_millis(1);
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut service = service(&store, TINY);
    let slow = || Step::Run(slow_and_never_asked());
    // The table refuses this note, and nobody asks it.
    let refused_note = || Step::Run(note(""));
    for (number, steps) in (1..).zip([
        vec![slow(), refused_note()],
        vec![slow()],
        vec![Step::Run(note("one")), slow()],
    ]) {
        service.pass_over_the_pause();
        let changed = service.change(&Prepared::of(None, steps).unwrap());
        assert_eq!(changed, refused(StoreError::HeldTooLong(TINY)));
        assert_eq!(all(&service.trips()), number);
    }
    assert_eq!(notes(&folder), [""; 0]);
}

#[test]
fn a_statement_that_fails_by_itself_is_no_trip() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut service = service(&store, PATIENCE);
    let failed = service.change(&notes_with(&["one", ""]));
    let Err(ChangeError::NotStored(NotAppended::Store(StoreError::Sqlite(why)))) = failed else {
        panic!("{failed:?}")
    };
    assert!(why.contains("CHECK"), "{why}");
    assert_eq!(all(&service.trips()), 0);
    assert_eq!(notes(&folder), [""; 0]);
}

/// The disk takes its time over the last step.
#[test]
fn a_commit_that_takes_longer_than_the_guard_keeps_its_answer_and_is_no_trip() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut service = service(&store, SHORT);
    let guard = service.guard();
    let (told, was_on) = mpsc::channel();
    store.0.checkpointer.seams.at_a_commit(move || {
        thread::sleep(SHORT * 2);
        told.send(guard.is_on()).unwrap();
    });
    let (stored, ended) = patiently(&mut service, &notes_with(&["one"]));
    assert_eq!(stored, Ok(Done::Stored(Some(1))));
    assert_eq!(was_on.recv(), Ok(false));
    assert_eq!(all(&service.trips()), ended);
    assert_eq!(service.rests_for(), None);
    // Its time is long over, and nothing after it is ended for that.
    let count = format!("{ENDLESS} SELECT count(*) FROM (SELECT x FROM n LIMIT 100000)");
    let read =
        service.read(|moment| Ok::<_, StoreError>(moment.query_row(&count, [], |row| row.get(0))?));
    assert_eq!(read, Ok(100_000));
    assert_eq!(notes(&folder), ["one"]);
}

#[test]
fn a_change_that_another_process_keeps_out_is_no_trip_however_long_it_waits() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut service = service(&store, Duration::ZERO);
    service.wait_at_most(SHORT);
    let process = other(&folder, "BEGIN IMMEDIATE");
    let changed = service.change(&notes_with(&["one"]));
    assert_eq!(changed, refused(StoreError::Busy));
    assert_eq!(all(&service.trips()), 0);
    drop(process);
}

/// The time of a change counts from when it has the lock. So one that waited first has as much as any other.
#[test]
fn the_wait_for_another_process_takes_nothing_from_the_time_of_a_change() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let limit = SHORT * 4;
    let mut service = service(&store, limit);
    let process = other(&folder, "BEGIN IMMEDIATE");
    let [endless, ..] = endless();
    let change = Prepared::of(Some(endless), Vec::new()).unwrap();
    thread::scope(|scope| {
        let changes = scope.spawn(move || (service.change(&change), Instant::now()));
        wait_until("its turn", || store.holder().is_some());
        thread::sleep(limit);
        let let_go = Instant::now();
        process.execute_batch("ROLLBACK").unwrap();
        let (changed, over) = changes.join().unwrap();
        assert_eq!(changed, refused(StoreError::HeldTooLong(limit)));
        assert!(over - let_go >= limit, "{:?}", over - let_go);
    });
}

/// A slow disk would end every change of the core, and with it the node.
#[test]
fn a_change_of_the_core_has_no_guard() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut service = service(&store, SHORT);
    assert!(service.inner().is_guarded());
    for core in [store.writer(&[NOTES]), store.command_writer(&[NOTES])] {
        let mut core = core.unwrap();
        assert!(!core.is_guarded());
        // Longer than the service of the same tables may.
        let changed = core.change(|transaction| {
            thread::sleep(SHORT * 2);
            let more =
                format!("INSERT INTO base_note (words) {ENDLESS} SELECT 'core' FROM n LIMIT 10000");
            transaction.execute_batch(&more)?;
            Ok::<_, StoreError>(())
        });
        assert_eq!(changed, Ok(()));
    }
    assert_eq!(notes(&folder).len(), 20_000);
}

#[test]
fn a_full_disk_keeps_a_change_of_a_service_out_and_is_no_trip() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut service = service(&store, PATIENCE);
    mark(service.inner());
    let room = |service: &mut ServiceWriter, pages: i64| {
        service.read(|moment| {
            Ok::<_, StoreError>(moment.pragma_update_and_check(
                None,
                "max_page_count",
                pages,
                |_| Ok(()),
            )?)
        })
    };
    assert_eq!(room(&mut service, 1), Ok(()));
    let long = "long ".repeat(10_000);
    let change = notes_with(&["one", &long]);
    assert_eq!(service.change(&change), refused(StoreError::Full));
    assert!(is_marked(service.inner()));
    assert_eq!(room(&mut service, 10_000), Ok(()));
    assert_eq!(service.change(&change), Ok(Done::Stored(Some(2))));
    assert_eq!(notes(&folder), ["one", &long]);
    assert_eq!(all(&service.trips()), 0);
}

/// Even the change that takes no time is refused by its generation or its files first, and that is no trip either.
#[test]
fn a_store_that_is_gone_refuses_a_change_of_a_service_and_is_no_trip() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut service = service(&store, SHORT);
    fs::rename(folder.file(), folder.0.join("away")).unwrap();
    assert!(!service.has_its_files());
    let gone = service.change(&notes_with(&["one"]));
    assert_eq!(gone, refused(StoreError::Gone));
    let none = store.service_writer("another", &[NOTES], SHORT);
    assert_eq!(none.map(drop), Err(StoreError::Gone));
    fs::rename(folder.0.join("away"), folder.file()).unwrap();
    let (stored, ended) = patiently(&mut service, &notes_with(&["two"]));
    assert_eq!(stored, Ok(Done::Stored(Some(1))));
    assert_eq!(all(&service.trips()), ended);
}
