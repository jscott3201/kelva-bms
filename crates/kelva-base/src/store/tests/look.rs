//! What somebody finds who only looks at a store, and that it stays as it was.

use std::os::unix::fs::symlink;

use super::*;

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
    // A start that was killed at once has left this.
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
    let missing = open_to_read(&folder.file(), &[LETTERS]).map(drop);
    assert_eq!(missing, Err(StoreError::NoTable));
    assert!(!look.has_found_damage());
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
        assert!(!look.has_found_damage(), "{does}");
    }
}

/// Only a damaged file stays as it is. Another error can be gone the next time.
#[test]
fn a_look_tells_a_damaged_file_from_one_that_it_cannot_read() {
    let folder = Folder::new();
    fs::write(folder.file(), "a letter that somebody wrote ".repeat(100)).unwrap();
    let look = Look::at(&folder.file());
    let again = look.clone();
    look.check(&[NOTES], &[]).unwrap_err();
    assert!(look.has_found_damage() && again.has_found_damage());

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
    assert!(!look.has_found_damage());
    seen(&look).unwrap_err();
    assert!(look.has_found_damage());

    for path in [folder.0.clone(), folder.file()] {
        let look = Look::at(&path);
        let refused = look.read_tables(&[], |moment| {
            moment.query_row("SELECT 1 FROM nowhere", [], |_| Ok(()))?;
            Ok::<_, StoreError>(())
        });
        assert!(matches!(refused, Err(StoreError::Sqlite(_))), "{refused:?}");
        assert!(!look.has_found_damage(), "{path:?}");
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
