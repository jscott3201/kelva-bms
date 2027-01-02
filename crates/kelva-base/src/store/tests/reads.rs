//! Who reads the store, and what the store says of it.

use std::os::unix::fs::symlink;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Sender, channel};

use super::super::reads::{KEPT, LONG, Reads};
use super::disk_errors::{Cut, is_io_error};
use super::guard::{SHORT, service};
use super::*;

/// A reader of this store for the crate `by`.
fn reader(folder: &Folder, by: &'static str) -> Reader {
    open_to_read(&folder.file(), by, &[NOTES]).unwrap()
}

/// The store with every reading that lasts any time at all as a long one from now on.
fn all_are_long() -> (Folder, Store, Writer) {
    let folder = Folder::new();
    let (store, writer) = open(&folder);
    store.0.reads.long_is(Duration::ZERO);
    (folder, store, writer)
}

/// Who has read for the longest time of those that read now.
fn oldest(store: &Store) -> Option<&'static str> {
    store.read_times().oldest.map(|read| read.by)
}

/// Who is told as a long reader.
fn told(store: &Store) -> Vec<&'static str> {
    let long = store.read_times().long.into_iter();
    long.map(|read| read.by).collect()
}

fn nothing(_: &Transaction<'_>) -> Result<(), StoreError> {
    Ok(())
}

#[test]
fn a_reading_is_long_after_five_seconds_and_the_last_thirty_two_are_named() {
    assert_eq!((LONG, KEPT), (Duration::from_secs(5), 32));
    let folder = Folder::new();
    let (store, _writer) = open(&folder);
    reader(&folder, "model").read(nothing).unwrap();
    assert_eq!(store.read_times(), ReadTimes::default());
}

#[test]
fn whoever_reads_is_listed_by_the_name_of_its_crate_for_as_long_as_it_reads() {
    const OF_THE_MODEL: Shape = Shape {
        name: "model_note",
        table: "CREATE TABLE model_note (words TEXT) STRICT",
        indexes: &[],
    };
    let (folder, store, writer) = all_are_long();
    let of_the_model = store.writer(&[NOTES, OF_THE_MODEL]).unwrap();
    let (history, mut service) = (reader(&folder, "history"), service(&store, SHORT));
    // That was the look at the tables with which a reader opens.
    assert_eq!(told(&store), ["history"]);
    let is_by = |by| {
        assert_eq!(oldest(&store), Some(by));
        Ok::<_, StoreError>(())
    };
    let [mut base, mut model] = [writer, of_the_model];
    history.read(|_| is_by("history")).unwrap();
    assert_eq!(oldest(&store), None);
    base.read(|_| is_by("base")).unwrap();
    assert_eq!(oldest(&store), None);
    model.read(|_| is_by("model")).unwrap();
    assert_eq!(oldest(&store), None);
    service.read(|_| is_by("base")).unwrap();
    assert_eq!(oldest(&store), None);
    let all = ["history", "history", "base", "model", "base"];
    assert_eq!(told(&store), all);
}

#[test]
fn a_long_reading_keeps_its_number_when_it_ends_and_its_time_stands_still_from_then_on() {
    let (folder, store, mut writer) = all_are_long();
    let reads = |writer: &mut Writer| writer.read(|_| Ok::<_, StoreError>(store.read_times()));
    let during = reads(&mut writer).unwrap();
    let after = store.read_times();
    let ([open], [over]) = (&during.long[..], &after.long[..]) else {
        panic!("{during:?}, {after:?}");
    };
    assert_eq!((open.number, open.by), (over.number, over.by));
    assert!(open.lasts < over.lasts, "{during:?}, {after:?}");
    assert_eq!(
        (during.oldest.map(|it| it.number), after.oldest),
        (Some(open.number), None)
    );
    thread::sleep(SHORT);
    assert_eq!(store.read_times(), after);
    // Another one has another number.
    drop(reader(&folder, "base"));
    assert!(store.read_times().long[1].number > over.number);
}

#[test]
fn of_thirty_three_long_readings_the_one_that_ended_first_is_named_no_more() {
    let (_folder, store, mut writer) = all_are_long();
    let numbers = || -> Vec<u64> { store.read_times().long.iter().map(|it| it.number).collect() };
    for _ in 0..32 {
        writer.read(nothing).unwrap();
    }
    assert_eq!(numbers(), (1..=32).collect::<Vec<_>>());
    writer.read(nothing).unwrap();
    assert_eq!(numbers(), (2..=33).collect::<Vec<_>>());
}

#[test]
fn one_that_reads_for_long_on_purpose_is_listed_and_never_told_and_takes_no_place_of_another() {
    let (folder, store, mut writer) = all_are_long();
    writer.read(nothing).unwrap();
    let check = open_to_read_for_long(&folder.file(), "check", &[NOTES]).unwrap();
    for _ in 0..32 {
        let during = check.read(|_| Ok::<_, StoreError>((oldest(&store), told(&store))));
        assert_eq!(during, Ok((Some("check"), vec!["base"])));
    }
    assert_eq!((oldest(&store), told(&store)), (None, vec!["base"]));
}

#[test]
fn two_long_readings_at_once_are_named_each_and_the_value_has_the_one_that_began_first() {
    let (folder, store, _writer) = all_are_long();
    let [first, second] = ["model", "history"].map(|by| reader(&folder, by));
    let before = told(&store).len();
    let now = || (oldest(&store).unwrap(), told(&store).split_off(before));
    let read = first.read(|_| {
        let both = second.read(|_| Ok::<_, StoreError>(now()))?;
        Ok::<_, StoreError>((both, now()))
    });
    let (both, one_is_over) = read.unwrap();
    assert_eq!(both, ("model", vec!["model", "history"]));
    // First those that are over.
    assert_eq!(one_is_over, ("model", vec!["history", "model"]));
    assert_eq!(told(&store).split_off(before), ["history", "model"]);
}

/// The transaction itself can be over before.
#[test]
fn a_reading_is_listed_until_its_closure_is_over_however_either_of_them_ends() {
    let (folder, store, mut writer) = all_are_long();
    let model = reader(&folder, "model");
    let refused = model.read(|_| Err::<(), _>(StoreError::Busy));
    assert_eq!((refused, oldest(&store)), (Err(StoreError::Busy), None));
    let fails = |_: &Transaction<'_>| -> Result<(), StoreError> { panic!("as a test has it") };
    catch_unwind(AssertUnwindSafe(|| model.read(fails))).unwrap_err();
    assert_eq!(oldest(&store), None);
    catch_unwind(AssertUnwindSafe(|| writer.read(fails))).unwrap_err();
    assert_eq!(oldest(&store), None);

    let ends_it = |moment: &Transaction<'_>| {
        moment.execute_batch("COMMIT")?;
        Ok::<_, StoreError>((moment.is_autocommit(), oldest(&store)))
    };
    assert_eq!(model.read(ends_it), Ok((true, Some("model"))));
    assert_eq!(oldest(&store), None);

    write(&mut writer, "one").unwrap();
    let cut = Cut::of(&folder);
    let fails = model.read(|moment| {
        let error = notes_of(moment).unwrap_err();
        Ok::<_, StoreError>((is_io_error(&error), moment.is_autocommit(), oldest(&store)))
    });
    assert_eq!(fails, Ok((true, true, Some("model"))));
    assert_eq!(oldest(&store), None);
    drop(cut);
    assert_eq!(
        model.read(|moment| notes_of(moment)),
        Ok(vec!["one".to_owned()])
    );
}

/// As after a restart in this process, with something of the node before it that still reads.
#[test]
fn a_store_that_is_opened_again_does_not_list_the_readers_of_the_one_before() {
    let (folder, store, writer) = all_are_long();
    let old = reader(&folder, "history");
    drop((store, writer));
    let (store, _writer) = open(&folder);
    store.0.reads.long_is(Duration::ZERO);
    let new = reader(&folder, "model");
    let during = old.read(|_| Ok::<_, StoreError>(oldest(&store)));
    assert_eq!(during, Ok(None));
    assert_eq!(
        new.read(|_| Ok::<_, StoreError>(oldest(&store))),
        Ok(Some("model"))
    );
    assert_eq!(told(&store), ["model", "model"]);
}

#[test]
fn of_two_stores_that_are_open_each_lists_its_own_readers() {
    let [(one, first, _one), (two, second, _two)] = [all_are_long(), all_are_long()];
    let now = || (oldest(&first), oldest(&second));
    let of_one = reader(&one, "model").read(|_| Ok::<_, StoreError>(now()));
    assert_eq!(of_one, Ok((Some("model"), None)));
    let of_two = reader(&two, "history").read(|_| Ok::<_, StoreError>(now()));
    assert_eq!(of_two, Ok((None, Some("history"))));
    assert_eq!(told(&first), ["model", "model"]);
    assert_eq!(told(&second), ["history", "history"]);
}

/// The path is still that of the store which was opened there.
#[test]
fn a_reader_of_a_file_that_was_put_in_the_place_of_another_is_not_listed_by_the_store_of_that_one()
{
    let (folder, store, _writer) = all_are_long();
    let new = Folder::new();
    drop(open(&new));
    fs::rename(&folder.0, new.0.join("away")).unwrap();
    fs::create_dir(&folder.0).unwrap();
    fs::rename(new.file(), folder.file()).unwrap();
    let during = reader(&folder, "model").read(|_| Ok::<_, StoreError>(oldest(&store)));
    assert_eq!((during, told(&store)), (Ok(None), vec![]));
}

#[test]
fn a_reader_is_listed_by_the_store_to_which_a_link_leads_now_and_not_by_the_one_before() {
    let (one, two) = (Folder::new(), Folder::new());
    let link = one.0.join("link.db");
    symlink(one.file(), &link).unwrap();
    drop(open(&one));
    let (first, second) = (Store::open(&link).unwrap(), open(&two).0);
    for store in [&first, &second] {
        store.0.reads.long_is(Duration::ZERO);
    }
    fs::remove_file(&link).unwrap();
    symlink(two.file(), &link).unwrap();
    drop(open_to_read(&link, "model", &[NOTES]).unwrap());
    assert_eq!((told(&first), told(&second)), (vec![], vec!["model"]));
}

#[test]
fn a_reading_inside_another_one_of_the_same_reader_is_refused_and_the_outer_one_goes_on() {
    let (folder, store, mut writer) = all_are_long();
    write(&mut writer, "one").unwrap();
    let reader = reader(&folder, "model");
    let read = reader.read(|moment| {
        let refused = reader.read(nothing).unwrap_err().to_string();
        Ok::<_, StoreError>((refused, notes_of(moment)?, oldest(&store)))
    });
    let (refused, notes, during) = read.unwrap();
    let expected = "cannot start a transaction within a transaction";
    assert!(refused.contains(expected), "{refused}");
    assert_eq!((notes, during), (vec!["one".to_owned()], Some("model")));
    assert_eq!(oldest(&store), None);
}

/// Whoever waits for the last reader goes by the list, and has the files to itself then.
#[test]
fn a_reader_has_closed_its_connection_when_it_lets_go_of_the_list() {
    /// It goes with the connection, and says how many have the list then.
    struct Closes(Weak<Reads>, Sender<usize>);

    impl Drop for Closes {
        fn drop(&mut self) {
            self.1.send(self.0.strong_count()).unwrap();
        }
    }
    let (folder, store, writer) = all_are_long();
    let mut reader = reader(&folder, "model");
    let (says, said) = channel();
    let closes = Closes(Arc::downgrade(&store.0.reads), says);
    drop((store, writer));
    reader.at_each_step(move || _ = &closes).unwrap();
    drop(reader);
    assert_eq!(said.try_recv(), Ok(1));
}

/// Another process may have it open, or nobody.
#[test]
fn a_reader_reads_all_the_same_when_this_process_has_no_store_open_there() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    write(&mut writer, "one").unwrap();
    drop((store, writer));
    let reader = reader(&folder, "model");
    assert_eq!(
        reader.read(|moment| notes_of(moment)),
        Ok(vec!["one".to_owned()])
    );
}

/// SQLite moves the log when the last connection closes, and the reader has one. So nothing is lost, and the next store does it.
#[test]
fn a_reader_does_not_keep_the_store_open_and_the_next_one_finds_what_the_log_has() {
    let (folder, store, mut writer) = all_are_long();
    write(&mut writer, "one").unwrap();
    let reader = reader(&folder, "model");
    let of_the_store = Arc::downgrade(&store.0);
    drop((store, writer));
    assert_eq!(of_the_store.strong_count(), 0);
    drop(reader);
    drop(open(&folder));
    assert!(!folder.log().exists());
    assert_eq!(notes(&folder), ["one"]);
}
