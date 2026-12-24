//! What somebody does to the file while the node runs, or before it starts.

use std::fs::{self, OpenOptions, Permissions};
use std::os::unix::fs::{FileExt, PermissionsExt};

use super::log::Log;
use super::*;

/// Takes the right to write to the file away. False for a user who may write to anything all the same.
fn forbid_to_write(folder: &Folder) -> bool {
    fs::set_permissions(folder.file(), Permissions::from_mode(0o444)).unwrap();
    OpenOptions::new().write(true).open(folder.file()).is_err()
}

fn open(folder: &Folder) -> Result<(), StoreError> {
    let store = Store::open(&folder.file())?;
    super::open(&store).map(drop)
}

#[test]
fn a_file_that_may_not_be_written_to_is_refused_at_open() {
    let folder = Folder::new();
    assert_eq!(open(&folder), Ok(()));
    if !forbid_to_write(&folder) {
        return;
    }
    let before = fs::read(folder.file()).unwrap();
    assert_eq!(open(&folder), Err(StoreError::ReadOnly));
    assert_eq!(fs::read(folder.file()).unwrap(), before);
    // What is in it can still be read.
    assert_eq!(stored(&folder), []);

    // The reading has made a log with the rights of the file.
    for file in fs::read_dir(folder.file().parent().unwrap()).unwrap() {
        fs::set_permissions(file.unwrap().path(), Permissions::from_mode(0o644)).unwrap();
    }
    assert_eq!(open(&folder), Ok(()));
}

#[test]
fn an_empty_file_that_may_not_be_written_to_is_refused_as_well() {
    let folder = Folder::new();
    fs::write(folder.file(), "").unwrap();
    if forbid_to_write(&folder) {
        assert_eq!(open(&folder), Err(StoreError::ReadOnly));
        assert_eq!(fs::read(folder.file()).unwrap(), b"");
    }
}

/// The right is taken away between the opening of the store and that of the recorder, which has a connection of its own.
#[test]
fn an_event_that_may_not_be_written_waits_and_the_error_is_named() {
    let folder = Folder::new();
    let store = folder.store();
    if !forbid_to_write(&folder) {
        return;
    }
    let mut recorder = super::open(&store).unwrap();
    assert_eq!(recorder.cannot_store(), Some(StoreError::ReadOnly));
    let change = recorder
        .held()
        .changes
        .take(Fan::new().frame_as_is())
        .unwrap();
    recorder.held().keep(change);
    let read_only = StoreError::NoGeneration(Box::new(StoreError::ReadOnly));
    assert_eq!(recorder.store_next(), Some(Err(read_only)));
    assert_eq!(recorder.held().waiting.len(), 1);
}

/// Its events would have the session of others. The first one of the node is refused for that.
#[test]
fn a_recorder_that_cannot_read_the_sessions_before_says_so() {
    let folder = Folder::new();
    assert_eq!(open(&folder), Ok(()));
    let connection = other(&folder);
    let pages = "SELECT (rootpage - 1) * page_size FROM sqlite_schema, pragma_page_size \
                 WHERE tbl_name = 'faults_newest_event'";
    let mut pages = connection.prepare(pages).unwrap();
    let file = OpenOptions::new().write(true).open(folder.file()).unwrap();
    for at in pages.query_map([], |row| row.get::<_, u32>(0)).unwrap() {
        file.write_all_at(&[0xff; 100], at.unwrap().into()).unwrap();
    }
    let why = super::open(&folder.store()).unwrap().cannot_store();
    assert!(matches!(why, Some(StoreError::Sqlite(_))), "{why:?}");
}

#[test]
fn a_recorder_that_has_the_file_open_goes_on_when_the_right_to_write_is_taken_away() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, mut worker, stop) = worker(recorder(&folder), ROOM, fan.clock());
    forbid_to_write(&folder);
    deliver(&mut queue, fan.until_clear());
    catch_up(&mut worker);
    assert_eq!(stored(&folder).len(), 3);
    drop((queue, stop));
    assert_eq!(ends(worker), Stopped::default());
}

#[test]
fn events_do_not_count_as_stored_when_the_file_is_deleted() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, mut worker, stop) = worker(recorder(&folder), ROOM, fan.clock());
    let monitor = worker.monitor();
    deliver(&mut queue, fan.until_clear());
    catch_up(&mut worker);
    assert!(!monitor.status().file_is_gone);

    fs::remove_file(folder.file()).unwrap();
    // It is known before there is an event to lose.
    assert!(worker.goes_on());
    let status = monitor.status();
    assert!(status.file_is_gone);
    assert_eq!((status.events_waiting, status.last_error), (0, None));

    deliver(&mut queue, fan.frames(4, true, false));
    assert!(worker.goes_on());
    let status = monitor.status();
    assert_eq!(status.events_waiting, 1);
    assert_eq!(status.last_error.unwrap().error, StoreError::Gone);
    assert!(matches!(status.now, Now::Says { answer, .. } if answer == Answer::Fault));
    // It makes no new file either: that would have no events and look as if there were none.
    assert!(!folder.file().exists());
    drop((queue, stop));
    assert_eq!(ends(worker).unstored, 1);
}

/// The events are in the log until SQLite moves them into the file. Without it they are nowhere.
#[test]
fn events_do_not_count_as_stored_when_the_log_is_deleted() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, mut worker, stop) = worker(recorder(&folder), ROOM, fan.clock());
    let monitor = worker.monitor();
    deliver(&mut queue, fan.until_clear());
    catch_up(&mut worker);

    fs::remove_file(folder.path().join("node.db-wal")).unwrap();
    deliver(&mut queue, fan.frames(4, true, false));
    assert!(worker.goes_on());
    let status = monitor.status();
    assert!(status.file_is_gone);
    assert_eq!(status.events_waiting, 1);
    assert_eq!(status.last_error.unwrap().error, StoreError::Gone);
    drop((queue, stop));
    assert_eq!(ends(worker).unstored, 1);
}

/// The file went away right after the oldest event that waits was stored, and is back.
fn store_and_leave_in_doubt(recorder: &mut Recorder) {
    recorder.held().waiting[0].may_be_stored = true;
    let insertion = change_of_the_oldest(recorder);
    let stores = recorder
        .writer
        .at_the_store(|store| store.change(&insertion));
    assert!(matches!(stores, Ok(Done::Stored(Some(_)))), "{stores:?}");
}

#[test]
fn an_event_of_which_nobody_knows_waits_and_is_not_stored_twice() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut recorder = recorder(&folder);
    let mut take = |recorder: &mut Recorder| {
        let frame = each_an_event(&mut fan, 1).pop().unwrap();
        let change = recorder.held().changes.take(frame).unwrap();
        recorder.held().keep(change);
    };
    take(&mut recorder);
    assert_eq!(recorder.store_next(), Some(Ok(())));

    // The last step of SQLite fails: something in the file still points nowhere.
    other(&folder)
        .execute_batch(
            "CREATE TABLE one (x INTEGER PRIMARY KEY);
             CREATE TABLE two (x REFERENCES one (x) DEFERRABLE INITIALLY DEFERRED);
             CREATE TRIGGER fails AFTER INSERT ON base_journal BEGIN INSERT INTO two VALUES (7); END",
        )
        .unwrap();
    take(&mut recorder);
    let failed = recorder.store_next();
    assert!(
        matches!(failed, Some(Err(StoreError::Sqlite(_)))),
        "{failed:?}"
    );
    assert!(recorder.held().waiting[0].may_be_stored);
    other(&folder).execute_batch("DROP TRIGGER fails").unwrap();
    // It is not there, so it is stored now.
    assert_eq!(recorder.store_next(), Some(Ok(())));
    assert_eq!(stored(&folder).len(), 2);

    // And once it is there.
    take(&mut recorder);
    store_and_leave_in_doubt(&mut recorder);
    assert_eq!(recorder.store_next(), Some(Ok(())));
    assert_eq!(recorder.store_next(), None);
    take(&mut recorder);
    assert_eq!(recorder.store_next(), Some(Ok(())));
    assert_eq!(stored(&folder).len(), 4);
}

#[test]
fn an_event_waits_and_the_table_is_named_when_somebody_alters_it_while_the_node_runs() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut recorder = recorder(&folder);
    let frame = each_an_event(&mut fan, 1).pop().unwrap();
    let change = recorder.held().changes.take(frame).unwrap();
    recorder.held().keep(change);
    let alters = "ALTER TABLE faults_newest_event RENAME COLUMN session TO meeting";
    other(&folder).execute_batch(alters).unwrap();
    let altered = StoreError::OtherShape("faults_newest_event");
    assert_eq!(recorder.store_next(), Some(Err(altered)));
    assert_eq!(recorder.held().waiting.len(), 1);
}

/// The events wait as for a full disk, and nobody is told that they are stored.
#[test]
fn no_event_counts_as_stored_when_somebody_raises_the_row_and_the_next_start_gets_over_it() {
    for raises in ["session = session + 1", "due_ns = due_ns + 3600000000000"] {
        let (log, _guard) = Log::new();
        let folder = Folder::new();
        let mut fan = Fan::new();
        let (mut queue, mut worker, stop) = worker(recorder(&folder), ROOM, fan.clock());
        deliver(&mut queue, each_an_event(&mut fan, 1));
        catch_up(&mut worker);
        let raises = format!("UPDATE faults_newest_event SET {raises}");
        assert_eq!(other(&folder).execute(&raises, []), Ok(1));
        deliver(&mut queue, each_an_event(&mut fan, 3));
        assert!(worker.goes_on());
        let status = worker.monitor().status();
        let row = StoreError::Unreadable {
            sequence: 1,
            what: "row",
        };
        assert_eq!(status.last_error.unwrap().error, row);
        assert_eq!(status.events_waiting, 3);
        drop((queue, stop));
        assert_eq!(ends(worker).unstored, 3);
        assert_eq!((stored(&folder).len(), log.lines().len()), (1, 1));

        let (mut queue, mut worker, _stop) = self::worker(recorder(&folder), ROOM, fan.clock());
        deliver(&mut queue, each_an_event(&mut fan, 2));
        catch_up(&mut worker);
        assert_eq!((stored(&folder).len(), log.lines().len()), (3, 3));
    }
}

/// It is the second try, and the first had stored the event.
#[test]
fn an_event_waits_while_nobody_can_read_whether_the_row_is_about_it() {
    let folder = Folder::new();
    let mut recorder = recorder(&folder);
    let change = recorder
        .held()
        .changes
        .take(Fan::new().frame_as_is())
        .unwrap();
    recorder.held().keep(change);
    store_and_leave_in_doubt(&mut recorder);
    let alters = "PRAGMA writable_schema = ON; \
        UPDATE sqlite_schema SET sql = replace(sql, 'entry INTEGER', 'entry ANY') WHERE name = 'faults_newest_event'; \
        PRAGMA writable_schema = RESET; UPDATE faults_newest_event SET entry = 'one'";
    other(&folder).execute_batch(alters).unwrap();
    let altered = StoreError::OtherShape("faults_newest_event");
    assert_eq!(recorder.store_next(), Some(Err(altered)));
    assert_eq!(recorder.held().waiting.len(), 1);
}

#[test]
fn a_gap_of_which_nobody_knows_is_not_told_again_by_the_next_one() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut recorder = recorder(&folder);
    let mut take_after = |recorder: &mut Recorder, dropped| {
        let _dropped = fan.frames(dropped, false, false);
        let change = recorder
            .held()
            .changes
            .take(fan.frame(false, false))
            .unwrap();
        let is_only_a_gap = change.is_only_a_gap;
        recorder.held().keep(change);
        is_only_a_gap
    };
    take_after(&mut recorder, 4);
    assert_eq!(recorder.store_next(), Some(Ok(())));
    assert!(take_after(&mut recorder, 5));
    store_and_leave_in_doubt(&mut recorder);
    assert!(take_after(&mut recorder, 6));
    while recorder.store_next().is_some() {}
    let events = stored(&folder).into_iter();
    let lost: Vec<u64> = events.map(|stored| stored.event.lost.frames).collect();
    assert_eq!(lost, [0, 5, 6]);
}

#[test]
fn a_file_that_comes_back_has_every_event_once() {
    let folder = Folder::new();
    let away = folder.path().join("away.db");
    let mut fan = Fan::new();
    let (mut queue, mut worker, stop) = worker(recorder(&folder), ROOM, fan.clock());
    let monitor = worker.monitor();
    deliver(&mut queue, each_an_event(&mut fan, 2));
    catch_up(&mut worker);
    fs::rename(folder.file(), &away).unwrap();
    deliver(&mut queue, each_an_event(&mut fan, 3));
    assert!(worker.goes_on());
    assert_eq!(monitor.status().events_waiting, 3);

    // Another file at the path is not the one that it knows, and nothing is written into it.
    fs::write(folder.file(), "").unwrap();
    assert!(worker.goes_on());
    assert!(monitor.status().file_is_gone);
    assert_eq!(fs::read(folder.file()).unwrap(), b"");

    fs::rename(&away, folder.file()).unwrap();
    catch_up(&mut worker);
    assert!(!monitor.status().file_is_gone);
    drop((queue, stop));
    assert_eq!(ends(worker), Stopped::default());
    assert_eq!(stored(&folder).len(), 5);
}

#[test]
fn what_the_rule_says_now_has_the_mark_of_an_out_of_service_value() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, mut worker, _stop) = worker(recorder(&folder), ROOM, fan.clock());
    let monitor = worker.monitor();
    let mark = || match monitor.status().now {
        Now::Says {
            answer: Answer::Clear,
            out_of_service_input,
            ..
        } => out_of_service_input,
        other => panic!("{other:?}"),
    };
    deliver(&mut queue, fan.until_clear());
    catch_up(&mut worker);
    assert!(!mark());
    let flags = DeviceFlags {
        out_of_service: true,
        ..DeviceFlags::default()
    };
    fan.take(STATUS, false, Some(flags));
    queue.deliver(fan.frame_with_status_as_is(false));
    catch_up(&mut worker);
    assert!(mark());
    queue.deliver(fan.frame(false, false));
    catch_up(&mut worker);
    assert!(!mark());
}
