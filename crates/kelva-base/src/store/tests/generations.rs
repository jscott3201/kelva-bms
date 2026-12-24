//! A service that gets another writer, and one whose generation the store does not take yet.

use std::sync::mpsc;
use std::time::Instant;

use super::disk_errors::{Cut, is_io_error};
use super::guard::{PART, all, notes_with, refused, service};
use super::*;

/// The generation that the store has for a service.
fn stored(folder: &Folder, part: &str) -> Option<i64> {
    let connection = open_to_read(&folder.file(), &[WRITER_SHAPE]).unwrap();
    let generation = "SELECT generation FROM base_writer WHERE part = ?";
    let found = connection.query_row(generation, [part], |row| row.get(0));
    found.optional().unwrap()
}

/// One that gives up soon when the store is busy, where the node waits for five seconds.
fn hasty(store: &Store) -> Result<ServiceWriter, StoreError> {
    let wait = Wait::of(Duration::from_millis(20));
    let mut writer = ServiceWriter::open(store, PART, &[NOTES], PATIENCE, &wait)?;
    writer.wait_at_most(Duration::from_millis(20));
    Ok(writer)
}

fn no_generation(why: StoreError) -> StoreError {
    StoreError::NoGeneration(Box::new(why))
}

fn read_notes(writer: &mut ServiceWriter) -> Result<Vec<String>, StoreError> {
    writer.read(|moment| notes_of(moment))
}

#[test]
fn a_writer_that_was_replaced_stores_nothing_and_each_service_counts_for_itself() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut first = service(&store, PATIENCE);
    let mut other = store.service_writer("another", &[NOTES], PATIENCE).unwrap();
    assert_eq!(
        first.change(&notes_with(&["one"])),
        Ok(Done::Stored(Some(1)))
    );
    let mut second = service(&store, PATIENCE);
    let late = first.change(&notes_with(&["late"]));
    assert_eq!(late, refused(StoreError::Replaced));
    for writer in [&mut second, &mut other] {
        assert!(matches!(
            writer.change(&notes_with(&["more"])),
            Ok(Done::Stored(_))
        ));
    }
    assert_eq!(notes(&folder), ["one", "more", "more"]);
    assert_eq!(
        [PART, "another"].map(|part| stored(&folder, part)),
        [Some(2), Some(1)]
    );

    // The generation outlives the process, and so does the refusal.
    drop((first, second, other, store));
    let store = Store::open(&folder.file()).unwrap();
    let _third = service(&store, PATIENCE);
    assert_eq!(stored(&folder, PART), Some(3));
}

/// The one that takes the place gets the lock while the change of the first waits for its turn.
#[test]
fn a_change_that_waited_while_its_writer_was_replaced_is_refused_when_its_turn_comes() {
    let folder = Folder::new();
    let (store, mut core) = open(&folder);
    let mut first = service(&store, PATIENCE);
    let waits = |count| wait_until("they wait", || store.0.queue.who_waits().1 == count);
    thread::scope(|scope| {
        let (goes, may_go) = mpsc::channel();
        scope.spawn(move || {
            core.change(|_| {
                may_go.recv().unwrap();
                Ok::<_, StoreError>(())
            })
            .unwrap();
        });
        wait_until("the lock is held", || store.holder().is_some());
        let second = scope.spawn(|| service(&store, PATIENCE));
        waits(1);
        let late = scope.spawn(|| first.change(&notes_with(&["late"])));
        waits(2);
        goes.send(()).unwrap();
        assert_eq!(late.join().unwrap(), refused(StoreError::Replaced));
        drop(second.join().unwrap());
    });
    assert_eq!(notes(&folder), [""; 0]);
}

#[test]
fn two_writers_of_core_parts_do_not_refuse_each_other() {
    let folder = Folder::new();
    let (store, mut first) = open(&folder);
    let mut second = store.writer(&[NOTES]).unwrap();
    let _service = service(&store, PATIENCE);
    for _ in 0..2 {
        write(&mut first, "first").unwrap();
        write(&mut second, "second").unwrap();
    }
    assert_eq!(notes(&folder), ["first", "second", "first", "second"]);
}

/// The service may be new, so its tables are not there either.
#[test]
fn a_writer_that_meets_a_store_which_is_held_reads_and_stores_nothing_until_it_has_its_generation()
{
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let process = other(&folder, "BEGIN IMMEDIATE");
    let began = Instant::now();
    let mut writer = hasty(&store).unwrap();
    let busy = no_generation(StoreError::Busy);
    assert_eq!(writer.has_no_generation(), Some(&StoreError::Busy));
    assert_eq!(
        writer.change(&notes_with(&["early"])),
        refused(busy.clone())
    );
    assert_eq!(read_notes(&mut writer), Err(busy));
    drop(process);
    let change = notes_with(&["one"]);
    wait_until("it goes on", || writer.change(&change).is_ok());
    // It was not tried again before that.
    assert!(began.elapsed() >= Duration::from_secs(1));
    assert_eq!(writer.has_no_generation(), None);
    assert_eq!(read_notes(&mut writer), Ok(vec!["one".to_owned()]));
    assert_eq!(notes(&folder), ["one"]);
    assert_eq!(stored(&folder, PART), Some(1));
    assert_eq!(all(&writer.trips()), 0);
}

#[test]
fn a_reading_raises_the_generation_as_well() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let process = other(&folder, "BEGIN IMMEDIATE");
    let mut writer = hasty(&store).unwrap();
    drop(process);
    writer.pass_over_the_pause();
    assert_eq!(read_notes(&mut writer), Ok(Vec::new()));
    assert_eq!(stored(&folder, PART), Some(1));
}

/// The node is not told by that whether to start: it looks at the reason.
#[test]
fn a_writer_is_there_with_its_reason_when_the_disk_fails_at_its_first_try() {
    let folder = Folder::new();
    let (store, mut core) = open(&folder);
    write(&mut core, "one").unwrap();
    let cut = Cut::of(&folder);
    let mut writer = hasty(&store).unwrap();
    let why = writer.has_no_generation().cloned();
    assert!(why.as_ref().is_some_and(is_io_error), "{why:?}");
    assert_eq!(read_notes(&mut writer), Err(no_generation(why.unwrap())));
    drop(cut);
    writer.pass_over_the_pause();
    assert_eq!(read_notes(&mut writer), Ok(vec!["one".to_owned()]));
    assert_eq!(
        writer.change(&notes_with(&["two"])),
        Ok(Done::Stored(Some(2)))
    );
    assert_eq!(stored(&folder, PART), Some(1));
}

#[test]
fn a_disk_without_room_for_the_generation_is_the_reason_until_there_is_room() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let process = other(&folder, "BEGIN IMMEDIATE");
    let mut writer = hasty(&store).unwrap();
    drop(process);
    for (pages, expected) in [
        (1, Err(no_generation(StoreError::Full))),
        (1_000, Ok(Vec::new())),
    ] {
        let room = writer.inner().read(|moment| {
            Ok::<_, StoreError>(moment.pragma_update_and_check(
                None,
                "max_page_count",
                pages,
                |_| Ok(()),
            )?)
        });
        assert_eq!(room, Ok(()));
        writer.pass_over_the_pause();
        assert_eq!(read_notes(&mut writer), expected);
    }
}

/// Two writers with one generation would both store. One that nobody has does no harm.
#[test]
fn a_generation_of_which_nobody_knows_whether_it_is_stored_is_raised_once_more() {
    let folder = Folder::new();
    let (store, _core) = open(&folder);
    let process = other(&folder, "BEGIN IMMEDIATE");
    let mut writer = hasty(&store).unwrap();
    drop(process);
    let (log, away) = (folder.log(), folder.0.join("away"));
    let (from, to) = (log.clone(), away.clone());
    store.0.checkpointer.seams.at_a_commit(move || {
        let _ = fs::rename(&from, &to);
    });
    writer.pass_over_the_pause();
    let change = notes_with(&["one"]);
    assert_eq!(
        writer.change(&change),
        refused(no_generation(StoreError::Gone))
    );
    store.0.checkpointer.seams.at_a_commit(|| ());
    fs::rename(&away, &log).unwrap();
    writer.pass_over_the_pause();
    assert_eq!(writer.change(&change), Ok(Done::Stored(Some(1))));
    assert_eq!(stored(&folder, PART), Some(2));
}

/// Ends the connection of `writer`, with an error of the disk in the next change.
fn end(folder: &Folder, core: &mut Writer, writer: &mut ServiceWriter) {
    // What it has not read yet, so it has to ask the disk.
    write(core, "core").unwrap();
    let cut = Cut::of(folder);
    let failed = writer.change(&notes_with(&["lost"]));
    assert!(
        matches!(failed, Err(ChangeError::NotStored(_))),
        "{failed:?}"
    );
    drop(cut);
}

#[test]
fn a_connection_that_is_opened_again_keeps_the_generation_and_so_the_refusal() {
    let folder = Folder::new();
    let (store, mut core) = open(&folder);
    let mut first = service(&store, PATIENCE);
    mark(first.inner());
    end(&folder, &mut core, &mut first);
    assert_eq!(
        first.change(&notes_with(&["first"])),
        Ok(Done::Stored(Some(2)))
    );
    assert!(!is_marked(first.inner()));
    assert_eq!(stored(&folder, PART), Some(1));

    end(&folder, &mut core, &mut first);
    let mut second = service(&store, PATIENCE);
    let late = first.change(&notes_with(&["late"]));
    assert_eq!(late, refused(StoreError::Replaced));
    assert_eq!(
        second.change(&notes_with(&["second"])),
        Ok(Done::Stored(Some(4)))
    );
    assert_eq!(stored(&folder, PART), Some(2));
    assert_eq!(notes(&folder), ["core", "first", "core", "second"]);
}

/// The one that takes its place comes while the first waits for the lock, and gets no generation itself. If the first
/// raised one all the same, it would store.
#[test]
fn a_writer_that_is_given_up_while_it_waits_for_the_lock_raises_no_generation() {
    let folder = Folder::new();
    let (store, mut core) = open(&folder);
    // It makes the tables.
    drop(store.service_writer("another", &[NOTES], PATIENCE).unwrap());
    let process = other(&folder, "BEGIN IMMEDIATE");
    let wait = Wait::of(Duration::from_millis(20));
    let mut first = ServiceWriter::open(&store, PART, &[NOTES], PATIENCE, &wait).unwrap();
    drop(process);
    first.pass_over_the_pause();
    thread::scope(|scope| {
        let (goes, may_go) = mpsc::channel();
        scope.spawn(move || {
            core.change(|_| {
                may_go.recv().unwrap();
                Ok::<_, StoreError>(())
            })
            .unwrap();
        });
        wait_until("the lock is held", || {
            store.holder().is_some_and(|holder| holder.by.is_some())
        });
        let late = scope.spawn(|| first.change(&notes_with(&["late"])));
        wait_until("it waits", || store.0.queue.who_waits().1 == 1);
        let second = hasty(&store).unwrap();
        assert_eq!(second.has_no_generation(), Some(&StoreError::Busy));
        goes.send(()).unwrap();
        let replaced = no_generation(StoreError::Replaced);
        assert_eq!(late.join().unwrap(), refused(replaced));
    });
    assert_eq!(stored(&folder, PART), None);
    assert_eq!(notes(&folder), [""; 0]);
}

/// The disk holds up its first connection, and it is given up before it has begun to ask for a generation.
#[cfg(feature = "fault-injection")]
#[test]
fn a_writer_that_is_late_to_open_does_not_take_the_place_of_one_that_came_after_it() {
    use crate::store::faults::At;

    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let second = Arc::new(Mutex::new(None));
    let (is_there, same) = (Arc::clone(&second), store.clone());
    store.put_in(At::TheOpening, move || {
        same.put_in(At::TheOpening, || ());
        *is_there.lock().unwrap() = Some(service(&same, PATIENCE));
    });
    let first = hasty(&store).unwrap();
    let mut second = second.lock().unwrap().take().unwrap();
    assert_eq!(first.has_no_generation(), Some(&StoreError::Replaced));
    let changed = second.change(&notes_with(&["second"]));
    assert_eq!(changed, Ok(Done::Stored(Some(1))));
}

/// It has its generation, and its connection has ended.
#[test]
fn a_service_that_ends_opens_a_connection_at_once_although_the_last_try_has_just_failed() {
    let folder = Folder::new();
    let (store, mut core) = open(&folder);
    let mut writer = service(&store, PATIENCE);
    end(&folder, &mut core, &mut writer);
    // No connection is opened to a table that has one.
    let trigger = "CREATE TRIGGER more AFTER INSERT ON base_note BEGIN SELECT 1; END";
    let process = other(&folder, trigger);
    let is_other = StoreError::OtherShape("base_note");
    let not_open = refused(StoreError::NotOpen(Box::new(is_other)));
    let change = notes_with(&["last"]);
    assert_eq!(writer.change(&change), not_open);
    process.execute_batch("DROP TRIGGER more").unwrap();
    assert_eq!(writer.change(&change), not_open);
    writer.pass_over_the_pause();
    assert_eq!(writer.change(&change), Ok(Done::Stored(Some(2))));
}

/// Its pause ends after the other one has taken its place.
#[test]
fn a_writer_that_was_given_up_before_it_had_a_generation_does_not_shut_out_the_next() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    // It makes the tables.
    drop(store.service_writer("another", &[NOTES], PATIENCE).unwrap());
    let process = other(&folder, "BEGIN IMMEDIATE");
    let mut first = hasty(&store).unwrap();
    let mut second = hasty(&store).unwrap();
    drop(process);
    let replaced = no_generation(StoreError::Replaced);
    // Also before the other one has raised it.
    for expected in [None, Some(1)] {
        assert_eq!(stored(&folder, PART), expected);
        first.pass_over_the_pause();
        assert_eq!(
            first.change(&notes_with(&["late"])),
            refused(replaced.clone())
        );
        assert_eq!(read_notes(&mut first), Err(replaced.clone()));
        second.pass_over_the_pause();
        let changed = second.change(&notes_with(&["second"]));
        assert!(matches!(changed, Ok(Done::Stored(_))), "{changed:?}");
    }
    assert_eq!(stored(&folder, PART), Some(1));
    assert_eq!(notes(&folder), ["second", "second"]);
}

#[test]
fn a_reading_of_a_service_cannot_take_the_lock() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut writer = service(&store, PATIENCE);
    let wrote = writer.read(|moment| Ok::<_, StoreError>(insert(moment, "one")));
    // It is the statement that is refused, and not only the reading at its end.
    assert_eq!(wrote, Ok(Err(StoreError::ReadOnly)));
    assert_eq!(
        writer.change(&notes_with(&["two"])),
        Ok(Done::Stored(Some(1)))
    );
}

#[test]
fn a_table_of_a_service_that_has_another_shape_gives_no_writer() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let process = other(&folder, "CREATE TABLE base_writer (part TEXT)");
    let none = store.service_writer(PART, &[NOTES], PATIENCE);
    assert_eq!(none.map(drop), Err(StoreError::OtherShape("base_writer")));
    process
        .execute_batch("DROP TABLE base_writer; CREATE TABLE base_note (x)")
        .unwrap();
    let none = store.service_writer(PART, &[NOTES], PATIENCE);
    assert_eq!(none.map(drop), Err(StoreError::OtherShape("base_note")));
}
