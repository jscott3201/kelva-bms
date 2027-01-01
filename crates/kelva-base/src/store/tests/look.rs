//! What somebody finds who only looks at a store, and that it stays as it was.

use std::os::unix::fs::symlink;

use super::*;
use crate::store::files::{LOG_HEADER, found_at, number_of};

/// The notes that a look finds, and how many letters.
fn seen(look: &Look) -> Result<(Vec<String>, i64), StoreError> {
    look.read_tables(&[LETTERS, NOTES], |moment| {
        let letters = "SELECT count(*) FROM base_letter";
        let letters = moment.query_row(letters, [], |row| row.get(0))?;
        Ok((notes_of(moment)?, letters))
    })
}

fn words(notes: &[&str]) -> Vec<String> {
    notes.iter().map(|it| (*it).to_owned()).collect()
}

#[test]
fn a_table_that_is_missing_is_empty_for_a_look_and_is_still_missing_after_it() {
    let folder = Folder::new();
    let look = Look::at(&folder.file());
    let nothing = Ok((Vec::new(), 0));
    assert_eq!(look.check(&[LETTERS, NOTES], &["base_old"]), Ok(()));
    assert_eq!(seen(&look), nothing);
    assert!(fs::read_dir(&folder.0).unwrap().next().is_none());
    // A start that was killed at once has left an empty file.
    fs::write(folder.file(), "").unwrap();
    assert_eq!(seen(&look), nothing);
    assert_eq!(fs::metadata(folder.file()).unwrap().len(), 0);

    fs::remove_file(folder.file()).unwrap();
    let (store, mut writer) = open(&folder);
    write(&mut writer, "one").unwrap();
    drop((store, writer));
    let before = folder.files();
    assert_eq!(seen(&look), Ok((words(&["one"]), 0)));
    assert_eq!(look.check(&[LETTERS, NOTES], &["base_old"]), Ok(()));
    assert!(folder.files() == before, "the file changed");
    let missing = open_to_read(&folder.file(), "base", &[LETTERS]).map(drop);
    assert_eq!(missing, Err(StoreError::NoTable));
    assert_eq!(look.in_the_way(), None);
    // The next one who writes takes what the look has left beside the file.
    let (_store, mut writer) = open(&folder);
    write(&mut writer, "two").unwrap();
    assert_eq!(notes(&folder), ["one", "two"]);
}

/// The last changes of a killed node are in the log alone. Whoever moved that into the database would write to the store.
#[test]
fn a_look_sees_what_a_killed_node_has_left_in_the_log_and_leaves_it_there() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    write(&mut writer, "one").unwrap();
    let left = folder.as_after_a_kill();
    let before = left.files();
    assert!(before.iter().any(|(name, _)| name.ends_with("-wal")));
    for _ in 0..2 {
        assert_eq!(seen(&Look::at(&left.file())), Ok((words(&["one"]), 0)));
        assert!(left.files() == before, "the files changed");
    }
    let (_store, mut writer) = open(&left);
    write(&mut writer, "two").unwrap();
    assert_eq!(notes(&left), ["one", "two"]);
}

/// SQLite deletes a log beside an empty file at the first read, also when it only reads. The writer still has its log open, or
/// was killed.
#[test]
fn a_look_leaves_a_log_that_lies_alone_and_says_that_it_does() {
    // One byte is nothing for SQLite.
    for (left_in_it, is_running, is_linked) in [
        (Some(""), true, false),
        (Some("\n"), false, false),
        (Some("\n"), false, true),
        (None, true, false),
        (None, false, false),
        (None, false, true),
    ] {
        let is_there = left_in_it.is_some();
        let case = format!("there {left_in_it:?}, running {is_running}, linked {is_linked}");
        let folder = Folder::new();
        let (store, mut writer) = open(&folder);
        write(&mut writer, "one").unwrap();
        let left = match is_running {
            true => &folder,
            false => &folder.as_after_a_kill(),
        };
        let links = Folder::new();
        let elsewhere = links.0.join("taken away");
        match left_in_it {
            Some(text) => fs::write(left.file(), text).unwrap(),
            None => fs::rename(left.file(), &elsewhere).unwrap(),
        }
        let path = if is_linked {
            // One of them says where it leads from its own folder.
            symlink("second", links.file()).unwrap();
            symlink(left.file(), links.0.join("second")).unwrap();
            links.file()
        } else {
            left.file()
        };
        let before = left.files();
        let bytes = fs::metadata(left.log()).unwrap().len();
        assert!(bytes > LOG_HEADER, "{case}");
        let look = Look::at(&path);
        assert_eq!(look.place(), Ok(left.file()), "{case}");
        assert_eq!(look.check(&[NOTES], &[]), Err(StoreError::Gone), "{case}");
        let alone = InTheWay::LogAlone { bytes, is_there };
        assert_eq!(look.in_the_way(), Some(alone), "{case}");
        let refused = open_to_read(&path, "base", &[NOTES]).map(drop);
        assert_eq!(refused, Err(StoreError::Gone), "{case}");
        seen(&look).unwrap_err();
        assert!(left.files() == before, "the files changed: {case}");

        // The one that runs has everything in its log, and puts it into the empty file when it ends.
        if is_there && is_running {
            write(&mut writer, "two").unwrap();
            drop((store, writer));
            assert_eq!(notes(&folder), ["one", "two"], "{case}");
        }
        // The very file from beside this log.
        if !is_there {
            fs::rename(&elsewhere, left.file()).unwrap();
            assert_eq!(seen(&look), Ok((words(&["one"]), 0)), "{case}");
        }
    }
}

/// The header is the first that SQLite writes into a log. A look leaves it there all the same.
#[test]
fn a_log_with_nothing_but_its_header_is_as_none_and_one_byte_more_is_not() {
    for is_there in [true, false] {
        let folder = Folder::new();
        if is_there {
            fs::write(folder.file(), "").unwrap();
        }
        for (bytes, is_as_none) in [(0, true), (32, true), (33, false)] {
            let case = format!("there {is_there}, {bytes} bytes");
            fs::write(folder.log(), vec![7; bytes]).unwrap();
            let before = folder.files();
            let look = Look::at(&folder.file());
            assert_eq!(look.check(&[NOTES], &[]).is_ok(), is_as_none, "{case}");
            assert_eq!(look.in_the_way().is_none(), is_as_none, "{case}");
            let has_no_table =
                open_to_read(&folder.file(), "base", &[NOTES]).unwrap_err() == StoreError::NoTable;
            assert_eq!(has_no_table, is_there && is_as_none, "{case}");
            assert!(folder.files() == before, "the files changed: {case}");
        }
    }
}

/// Nobody can say what is in it then. So it is not as in an empty folder.
#[test]
fn a_log_that_cannot_be_looked_at_is_not_taken_for_none() {
    for is_there in [true, false] {
        let folder = Folder::new();
        if is_there {
            fs::write(folder.file(), "").unwrap();
        }
        // It leads to itself.
        symlink(folder.log(), folder.log()).unwrap();
        let look = Look::at(&folder.file());
        let refused = look.check(&[NOTES], &[]);
        assert!(matches!(refused, Err(StoreError::Sqlite(_))), "{refused:?}");
        assert_eq!(look.in_the_way(), None);
        assert_eq!(folder.file().exists(), is_there);
    }
}

/// Whoever saw no file yet, and then its log, would keep a person from starting a node that is well.
#[test]
fn a_store_that_is_made_between_the_two_looks_has_no_log_that_lies_alone() {
    let folder = Folder::new();
    let look = Look::at(&folder.file());
    let mut first_start = None;
    let found = look.number_unless_empty(&folder.file(), |path| {
        let found = found_at(path);
        first_start.get_or_insert_with(|| open(&folder));
        found
    });
    assert!(fs::metadata(folder.log()).unwrap().len() > LOG_HEADER);
    assert_eq!(found, Ok(number_of(&folder.file()).unwrap()));
    assert_eq!(look.in_the_way(), None);
}

/// Whoever opens the file to write plays the journal back into it. A start does so.
#[test]
fn a_look_does_not_take_back_what_a_killed_program_had_begun() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    write(&mut writer, "one").unwrap();
    drop((store, writer));
    // More than the cache takes, so that a part of it is in the file before the change is stored.
    let begins = "PRAGMA journal_mode = DELETE; PRAGMA cache_size = 2; BEGIN IMMEDIATE;
                  WITH RECURSIVE n (i) AS (SELECT 2 UNION ALL SELECT i + 1 FROM n WHERE i < 200)
                  INSERT INTO base_note SELECT i, hex(zeroblob(500)) || i FROM n;";
    let killed = other(&folder, begins);
    let left = folder.as_after_a_kill();
    drop(killed);
    let before = left.files();
    assert!(
        before
            .iter()
            .any(|(name, bytes)| name.ends_with("-journal") && bytes.len() > 512)
    );
    let look = Look::at(&left.file());
    seen(&look).unwrap_err();
    assert_eq!(look.in_the_way(), Some(InTheWay::Journal));
    assert!(left.files() == before, "the files changed");
    drop(open(&left));
    assert_eq!(notes(&left), ["one"]);
}

/// Both see one moment, and nobody waits for anybody.
#[test]
fn a_look_beside_a_change_that_goes_on_sees_what_was_stored_before_it() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    write(&mut writer, "one").unwrap();
    let look = Look::at(&folder.file());
    let changed = writer.change(|change| {
        insert(change, "two")?;
        assert_eq!(seen(&look), Ok((words(&["one"]), 0)));
        Ok::<_, StoreError>(())
    });
    assert_eq!(changed, Ok(()));
    let both = look.read_tables(&[NOTES], |moment| {
        write(&mut writer, "three").unwrap();
        notes_of(moment)
    });
    assert_eq!(both, Ok(words(&["one", "two"])));
}

/// `VACUUM INTO` makes such a copy. A start gives it a log, and a look does not.
#[test]
fn a_look_reads_a_copy_that_has_no_log_and_gives_it_none() {
    let (folder, copy) = (Folder::new(), Folder::new());
    let (store, mut writer) = open(&folder);
    write(&mut writer, "one").unwrap();
    drop((store, writer));
    let into = format!("VACUUM INTO '{}'", copy.file().display());
    drop(other(&folder, &into));
    let before = copy.files();
    assert_eq!(seen(&Look::at(&copy.file())), Ok((words(&["one"]), 0)));
    assert!(copy.files() == before);
    assert!(!copy.log().exists());
}

/// A store with a table that is missing as well: whoever asks for all of them at once must not get that as the answer.
#[test]
fn a_look_refuses_what_a_start_refuses_and_with_the_same_error() {
    let of_the_node = the_nodes();
    for (does, is_refused) in [
        ("CREATE TABLE recipe (x)".to_owned(), true),
        (of_the_node.clone() + "CREATE TABLE base_note (x)", true),
        (
            of_the_node.clone() + "CREATE TABLE Base_Old (x); CREATE TABLE base_note (x)",
            true,
        ),
        (of_the_node + "CREATE TABLE unknown (x)", false),
    ] {
        let folder = Folder::new();
        drop(other(&folder, &does));
        let before = folder.files();
        let look = Look::at(&folder.file());
        let shapes = [LETTERS, NOTES];
        let looked = look.check(&shapes, &["base_old"]);
        assert!(folder.files() == before, "the file changed: {does}");
        let started = Store::open(&folder.file()).and_then(|store| {
            store.refuse_tables(&["base_old"])?;
            store.check(&shapes)
        });
        assert_eq!(looked, started, "{does}");
        assert_eq!(looked.is_err(), is_refused, "{does}");
        assert_eq!(look.in_the_way(), None, "{does}");
    }
}

/// SQLite has the same word for both: that the file can only be read.
#[test]
fn a_look_that_cannot_write_does_not_blame_the_journal_of_a_killed_program() {
    let folder = Folder::new();
    drop(open(&folder));
    let look = Look::at(&folder.file());
    let refused = look.read_tables(&[NOTES], |moment| insert(moment, "one"));
    assert_eq!(refused, Err(StoreError::ReadOnly));
    assert_eq!(look.in_the_way(), None);
}

/// Only a damaged file stays as it is. Another error can be gone the next time.
#[test]
fn a_look_tells_a_damaged_file_from_one_that_it_cannot_read() {
    let folder = Folder::new();
    fs::write(folder.file(), "a letter that somebody wrote ".repeat(100)).unwrap();
    let look = Look::at(&folder.file());
    let again = look.clone();
    look.check(&[NOTES], &[]).unwrap_err();
    assert_eq!(look.in_the_way(), Some(InTheWay::Damage));
    assert_eq!(again.in_the_way(), look.in_the_way());

    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let long = "long ".repeat(10_000);
    writer.change(|change| insert(change, &long)).unwrap();
    drop((store, writer));
    let mut bytes = fs::read(folder.file()).unwrap();
    let page = usize::from(u16::from_be_bytes([bytes[16], bytes[17]]));
    bytes[page..].fill(0xFF);
    fs::write(folder.file(), bytes).unwrap();
    let look = Look::at(&folder.file());
    // The first page has the shapes, and is as it was.
    assert_eq!(look.check(&[NOTES], &[]), Ok(()));
    assert_eq!(look.in_the_way(), None);
    seen(&look).unwrap_err();
    assert_eq!(look.in_the_way(), Some(InTheWay::Damage));

    for path in [folder.0.clone(), folder.file()] {
        let look = Look::at(&path);
        let refused = look.read_tables(&[], |moment| {
            moment.query_row("SELECT 1 FROM nowhere", [], |_| Ok(()))?;
            Ok::<_, StoreError>(())
        });
        assert!(matches!(refused, Err(StoreError::Sqlite(_))), "{refused:?}");
        assert_eq!(look.in_the_way(), None, "{path:?}");
    }
}

/// Root may look at the store of the node, and the folder belongs to the node's user. So a link that this user has put there
/// must not have root write to a file that is not theirs.
#[test]
fn a_look_follows_no_link_in_the_place_of_the_log_or_its_index() {
    let places: [fn(&Folder) -> PathBuf; 2] = [Folder::log, Folder::index];
    for place in places {
        let folder = Folder::new();
        let (store, mut writer) = open(&folder);
        write(&mut writer, "one").unwrap();
        drop((store, writer));
        let theirs = folder.0.join("of somebody else");
        fs::write(&theirs, "").unwrap();
        let link = place(&folder);
        let _ = fs::remove_file(&link);
        symlink(&theirs, &link).unwrap();
        seen(&Look::at(&folder.file())).unwrap_err();
        assert_eq!(fs::read(&theirs).unwrap(), b"", "{link:?}");
    }
}

/// What was read is not of the store then that is at the path.
#[test]
fn a_look_gives_nothing_out_of_a_file_that_was_taken_away_meanwhile() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    write(&mut writer, "one").unwrap();
    let look = Look::at(&folder.file());
    let found = look.read_tables(&[NOTES], |moment| {
        fs::rename(folder.log(), folder.0.join("elsewhere")).unwrap();
        notes_of(moment)
    });
    assert_eq!(found, Err(StoreError::Gone));
}
