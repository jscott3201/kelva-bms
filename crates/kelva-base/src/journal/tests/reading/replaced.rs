//! That no entry of one journal is taken for one of another.

use std::sync::{Arc, Mutex};

use super::*;

/// The journal with this number, with so many entries. Its table of the id was made by the same steps.
fn another(number: u8, entries: usize) -> Folder {
    let folder = stored(&vec![bare(); entries]);
    let new = id::<kind::Journal>(number);
    let set = format!("UPDATE base_journal_identity SET id = '{new}'");
    drop(other(&folder, &set));
    folder
}

/// Three entries are read, and then something is done to the store.
fn asked_after(does: impl FnOnce(&Folder)) -> Result<Page, NoPage> {
    let folder = stored(&vec![bare(); 5]);
    let reader = reader(&folder);
    let page = reader.page(after(0), at_most(3)).unwrap();
    does(&folder);
    reader.page(page.cursor, at_most(3))
}

const GONE: NoPage = NoPage::Store(StoreError::Gone);

#[test]
fn a_cursor_of_another_journal_is_refused_also_when_its_number_is_there() {
    let folder = another(8, 5);
    for sequence in [0, 3, 5, 6] {
        let refused = reader(&folder).page(after(sequence), at_most(9));
        let (journal, found) = (id(9), id(8));
        assert_eq!(refused, Err(NoPage::OtherJournal { journal, found }));
    }
    assert_eq!(reader(&folder).beginning().unwrap().journal, id(8));
}

/// It would get nothing until the journal has caught up, and then the entries from there on.
#[test]
fn a_cursor_that_is_ahead_of_the_newest_entry_is_refused() {
    for (entries, after_it) in [(0, 1), (3, 4), (3, u64::MAX)] {
        let folder = stored(&vec![bare(); entries]);
        let newest = entries as u64;
        let refused = reader(&folder).page(after(after_it), at_most(9));
        let expected = NoPage::Ahead {
            after: after_it,
            newest,
        };
        assert_eq!(refused, Err(expected));
        let at_the_end = reader(&folder).page(after(newest), at_most(9)).unwrap();
        assert_eq!(
            (at_the_end.entries, at_the_end.end),
            (vec![], PageEnd::Newest)
        );
    }
}

/// The table is there and has no row, or was not there when the last node ran.
#[test]
fn a_journal_without_an_id_is_not_read_and_the_next_start_gives_it_one() {
    let folder = stored(&[bare()]);
    drop(other(&folder, "DELETE FROM base_journal_identity"));
    let without = reader(&folder);
    assert_eq!(without.page(after(0), at_most(9)), Err(NoPage::NoId));
    assert_eq!(without.beginning(), Err(NoPage::NoId));

    let from_before = folder.as_after_a_kill();
    drop(other(&from_before, "DROP TABLE base_journal_identity"));
    let refused = Reader::open(&from_before.file(), "base").map(drop);
    assert_eq!(refused, Err(StoreError::NoTable));

    for folder in [folder, from_before] {
        let (_store, mut writer) = open(&folder);
        let minted = writer.change(|change| journal_id(change, id(5)));
        assert_eq!(minted, Ok(id(5)));
        let reader = reader(&folder);
        let page = reader.page(reader.beginning().unwrap(), at_most(9));
        assert_eq!(numbers(&page.unwrap().entries), [1]);
        // It is no longer the journal of the cursors from before.
        let (journal, found) = (id(9), id(5));
        let refused = reader.page(after(0), at_most(9));
        assert_eq!(refused, Err(NoPage::OtherJournal { journal, found }));
    }
}

#[test]
fn a_journal_keeps_its_id_and_has_no_second_one() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let given_up = writer.change(|change| {
        assert_eq!(journal_id(change, id(1)), Ok(id(1)));
        // Asked for twice in one change it is the same.
        assert_eq!(journal_id(change, id(2)), Ok(id(1)));
        Err::<(), _>(StoreError::NoTable)
    });
    assert!(given_up.is_err());
    for number in 3..6 {
        let kept = writer.change(|change| journal_id(change, id(number)));
        assert_eq!(kept, Ok(id(3)));
    }
    for row in ["(2, 'x')", "(1, 'x')", "(NULL, 'x')"] {
        let insert = format!("INSERT INTO base_journal_identity VALUES {row}");
        let refused = writer.change(|change| Ok::<_, StoreError>(change.execute_batch(&insert)?));
        assert!(refused.is_err(), "{row}");
    }
}

/// It gets no other one in its place, and no entry is given without one. A node does not start then, so the message says
/// where to look, and does not repeat what is there.
#[test]
fn an_id_that_is_none_is_an_error_that_names_its_table() {
    let point: PointId = id(1);
    for garbage in [
        format!("'{point}'"),
        "'jn_garbage'".to_owned(),
        "''".to_owned(),
        "CAST(x'ff' AS TEXT)".to_owned(),
    ] {
        let folder = stored(&[bare()]);
        let set = format!("UPDATE base_journal_identity SET id = {garbage}");
        drop(other(&folder, &set));
        let refused = reader(&folder).page(after(0), at_most(9)).unwrap_err();
        let (_store, mut writer) = open(&folder);
        let not_started = writer.change(|change| journal_id(change, id(2)));
        let Err(ChangeError::NotStored(error)) = not_started else {
            panic!("{not_started:?}");
        };
        let words = error.to_string();
        let names = "the table base_journal_identity has no id of a journal: ";
        assert!(words.contains(names), "{words}");
        assert!(!words.contains("garbage"), "{words}");
        assert_eq!(refused, NoPage::Store(error));
    }
}

/// Another journal, an older copy of this one, or nothing. The reader has the old files open and could go on.
#[test]
fn a_reader_whose_file_was_moved_or_replaced_gets_nothing_more_from_it() {
    let (theirs, ours) = (another(8, 9), stored(&vec![bare(); 9]));
    let put = |from: &Folder, to: &Folder| fs::rename(from.file(), to.file()).unwrap();
    let away = Folder::new();
    assert_eq!(asked_after(|folder| put(&theirs, folder)), Err(GONE));
    assert_eq!(asked_after(|folder| put(&ours, folder)), Err(GONE));
    assert_eq!(asked_after(|folder| put(folder, &away)), Err(GONE));
    let without_its_log = asked_after(|folder| fs::remove_file(folder.log()).unwrap());
    assert_eq!(without_its_log, Err(GONE));

    // When the very same file comes back the reader goes on.
    let page = asked_after(|folder| {
        put(folder, &away);
        put(&away, folder);
    });
    assert_eq!(numbers(&page.unwrap().entries), [4, 5]);
}

/// The first look is over then. What was read is of the old file, and nobody gets it.
#[test]
fn a_file_that_is_replaced_while_a_page_is_read_is_noticed() {
    let (folder, theirs) = (stored(&vec![bare(); 5]), another(8, 9));
    let mut reader = reader(&folder);
    let (from, to) = (theirs.file(), folder.file());
    let replace = move || {
        let _ = fs::rename(&from, &to);
        false
    };
    reader
        .connection()
        .progress_handler(20, Some(replace))
        .unwrap();
    assert_eq!(reader.page(after(3), at_most(9)), Err(GONE));
    assert!(!theirs.file().exists());

    // From then on it is not even read.
    let is_read = Arc::new(Mutex::new(false));
    let seen = Arc::clone(&is_read);
    let see = move || {
        *seen.lock().unwrap() = true;
        false
    };
    reader.connection().progress_handler(1, Some(see)).unwrap();
    assert_eq!(reader.page(after(3), at_most(9)), Err(GONE));
    assert!(!*is_read.lock().unwrap());
}

/// The log and its index stay for as long as somebody has them open.
#[test]
fn a_reader_goes_on_while_the_node_stops_and_starts_again() {
    let folder = stored(&[bare()]);
    let reader = reader(&folder);
    for number in 1..=3 {
        let page = reader.page(after(number - 1), at_most(9)).unwrap();
        assert_eq!(numbers(&page.entries), [number]);
        let (_store, mut writer) = open(&folder);
        store_both(&mut writer, "of the next start").unwrap();
    }
}

/// It keeps its number, and SQLite does not notice either. The reader still has pages of the old one in its memory: the
/// one with the id among them.
#[test]
fn a_file_that_was_written_over_by_another_journal_is_not_taken_for_the_old_one() {
    let theirs = fs::read(another(8, 9).file()).unwrap();
    let asked = asked_after(|folder| fs::write(folder.file(), &theirs).unwrap());
    let (journal, found) = (id(9), id(8));
    assert_eq!(asked, Err(NoPage::OtherJournal { journal, found }));
}

/// The log belongs to a process that has lost it. Nobody knows which pages the index tells of.
#[test]
fn a_reader_does_not_open_beside_a_process_that_has_lost_its_log() {
    let folder = stored(&vec![bare(); 5]);
    let (_store, mut writer) = open(&folder);
    store_both(&mut writer, "in the log").unwrap();
    fs::remove_file(folder.log()).unwrap();
    let refused = Reader::open(&folder.file(), "base").map(drop);
    assert_eq!(refused, Err(StoreError::Gone));
}

/// Another store takes the place of this one within the same files, at each step that SQLite takes for a page. Its
/// entries are never given with the id of the journal that was here before.
#[test]
fn the_id_and_the_entries_of_a_page_are_of_one_moment() {
    let one = stored(&[bare()]);
    let new = id::<kind::Journal>(8);
    let set = format!("UPDATE base_journal_identity SET id = '{new}'");
    let mut answers = (0, 0);
    for step in 1.. {
        let folder = one.as_after_a_kill();
        let (_store, mut writer) = open(&folder);
        let mut reader = reader(&folder);
        let taken = Arc::new(Mutex::new(0));
        let (count, set, entry) = (Arc::clone(&taken), set.clone(), full());
        let swap_then = move || {
            let mut count = count.lock().unwrap();
            *count += 1;
            if *count == step {
                let swap = |change: &Transaction<'_>| {
                    change.execute_batch(&set).map_err(StoreError::from)?;
                    append(change, &entry)
                };
                writer.change(swap).unwrap();
            }
            false
        };
        reader
            .connection()
            .progress_handler(1, Some(swap_then))
            .unwrap();
        match reader.page(after(0), at_most(9)) {
            Ok(page) => {
                assert_eq!(numbers(&page.entries), [1], "swapped at the step {step}");
                assert_eq!((page.newest, page.end), (1, PageEnd::Newest));
                answers.0 += 1;
            }
            Err(error) => {
                let (journal, found) = (id(9), new);
                assert_eq!(error, NoPage::OtherJournal { journal, found });
                answers.1 += 1;
            }
        }
        if *taken.lock().unwrap() < step {
            break;
        }
    }
    assert!(answers.0 > 1 && answers.1 > 0, "{answers:?}");
}
