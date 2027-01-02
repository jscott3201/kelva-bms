//! A death, a disk that fails and input that is wrong.

use std::path::Path;
use std::sync::mpsc;

use super::*;

/// A table with a thousand rows, and the wanted ones with which each of them is changed, goes or is joined by a new one.
fn many(writer: &mut Writer, table: Table) -> Wanted {
    let rows = |numbers: std::ops::Range<u32>, name: &str| -> Vec<_> {
        let rows = numbers.map(|number| row(&format!("{number:05}"), name, "on"));
        rows.collect()
    };
    follow(writer, table, &rows(0..1_000, "One"), 1).unwrap();
    wanted(table, &rows(500..1_500, &"Long ".repeat(50)))
}

#[test]
fn a_death_after_any_write_of_the_change_leaves_the_table_as_it_was() {
    for table in BOTH {
        let (folder, _store, mut writer) = made();
        let all = ["a", "b", "c", "d"].map(|id| row(id, "One", "on"));
        follow(&mut writer, table, &all, 1).unwrap();
        follow(&mut writer, table, &all[1..], 2).unwrap();
        // One comes back or is new, one is changed, one goes and one is new.
        let next =
            ["a", "b", "c", "e"].map(|id| row(id, if id == "b" { "New" } else { "One" }, "on"));
        let before = stored(&folder, table);
        let folder = Arc::new(folder);
        let (dies, deaths) = mpsc::channel();
        let dying = Arc::clone(&folder);
        writer.at_each_row(move || dies.send(dying.as_after_a_kill()).unwrap());
        let wanted = wanted(table, &next);
        let difference = wanted.compare(&mut writer).unwrap();
        let changed = writer.change(|change| {
            // With no memory to spare, SQLite writes into the log before the last step.
            change.pragma_update(None, "cache_size", 1).unwrap();
            difference.apply(change, 3)
        });
        assert_eq!(changed, Ok(()));
        let deaths: Vec<_> = deaths.try_iter().collect();
        assert_eq!(deaths.len(), 4);
        for left in deaths {
            assert_eq!(stored(&left, table), before);
            // The next start goes on from there.
            let store = Store::open(&left.file()).unwrap();
            let mut writer = store.writer(&[table.shape]).unwrap();
            assert_eq!(
                follow(&mut writer, table, &next, 3)
                    .unwrap()
                    .iter()
                    .sum::<usize>(),
                4
            );
            assert_eq!(stored(&left, table), stored(&folder, table));
        }
    }
}

#[test]
fn when_another_one_writes_for_too_long_or_the_disk_is_full_nothing_is_stored() {
    for table in BOTH {
        let (folder, _store, mut writer) = made();
        let wanted = many(&mut writer, table);
        let before = stored(&folder, table);
        // The comparison waits for nobody.
        let lock = other(&folder, "BEGIN IMMEDIATE");
        let difference = wanted.compare(&mut writer).unwrap();
        writer.wait_at_most(Duration::ZERO);
        let busy = writer.change(|change| difference.apply(change, 2));
        let not_stored = |why| Err(ChangeError::NotStored(NotFollowed::Store(why)));
        assert_eq!(busy, not_stored(StoreError::Busy));
        lock.execute_batch("ROLLBACK").unwrap();
        let pages = |change: &Transaction<'_>, most: i64| {
            let set = change.pragma_update_and_check(None, "max_page_count", most, |_| Ok(()));
            set.unwrap();
        };
        let full = writer.change(|change| {
            let has: i64 = change
                .pragma_query_value(None, "page_count", |row| row.get(0))
                .unwrap();
            pages(change, has);
            difference.apply(change, 2)
        });
        assert_eq!(full, not_stored(StoreError::Full));
        assert_eq!(stored(&folder, table), before);
        // The same difference is right when there is room again.
        let changed = writer.change(|change| {
            pages(change, 1_000_000);
            difference.apply(change, 2)
        });
        assert_eq!(changed, Ok(()));
        assert_eq!(wanted.compare(&mut writer).unwrap().rows(), 0);
    }
}

/// The answer is the same, and the change is there after a kill or is not. The next comparison says which.
#[test]
fn after_a_change_of_which_nobody_knows_the_next_comparison_finds_what_is_there() {
    for is_there in [true, false] {
        let (folder, _store, mut writer) = made();
        let wanted = many(&mut writer, PUMPS);
        drop(other(&folder, "PRAGMA wal_checkpoint(PASSIVE)"));
        let difference = wanted.compare(&mut writer).unwrap();
        let away = folder.0.join("away");
        let changed = writer.change(|change| {
            difference.apply(change, 2)?;
            fs::rename(folder.log(), &away).unwrap();
            Ok(())
        });
        let gone = ChangeError::<NotFollowed>::NotKnown(StoreError::Gone);
        assert_eq!(changed, Err(gone));
        if is_there {
            fs::rename(&away, folder.log()).unwrap();
        } else {
            fs::remove_file(&away).unwrap();
        }
        let left = folder.as_after_a_kill();
        let store = Store::open(&left.file()).unwrap();
        let mut next = store.writer(&[PUMPS.shape]).unwrap();
        let difference = wanted.compare(&mut next).unwrap();
        assert_eq!(difference.rows(), if is_there { 0 } else { 2_000 - 500 });
        let changed = next.change(|change| difference.apply(change, 2));
        assert_eq!(changed, Ok(()));
        assert_eq!(wanted.compare(&mut next).unwrap().rows(), 0);
    }
}

#[test]
fn a_table_that_somebody_altered_since_it_was_opened_is_named() {
    let (folder, _store, mut writer) = made();
    let one = [row("a", "One", "on")];
    let wanted = wanted(PUMPS, &one);
    let difference = wanted.compare(&mut writer).unwrap();
    drop(other(
        &folder,
        "ALTER TABLE made_pump RENAME COLUMN name TO label",
    ));
    let altered = NotFollowed::Store(StoreError::OtherShape("made_pump"));
    assert_eq!(wanted.compare(&mut writer).map(drop), Err(altered.clone()));
    let changed = writer.change(|change| difference.apply(change, 1));
    assert_eq!(changed, Err(ChangeError::NotStored(altered)));
}

/// Of the value there is not a word in it, and nothing of the change is stored.
#[test]
fn a_value_that_the_table_does_not_take_is_refused_without_saying_it() {
    for table in BOTH {
        let (folder, _store, mut writer) = made();
        let fine = row("a", "One", "on");
        let text = Value::Text("secret".to_owned());
        let wrong = [
            row("b", "One", "secret"),
            (
                "b".to_owned(),
                vec![text.clone(), text.clone(), "on".to_owned().into()],
            ),
            ("b".to_owned(), vec![Value::Null, Value::Null, text]),
        ];
        for wrong in wrong {
            let refused = follow(&mut writer, table, &[fine.clone(), wrong], 1).unwrap_err();
            let ChangeError::NotStored(NotFollowed::Store(StoreError::Sqlite(why))) = &refused
            else {
                panic!("{refused:?}");
            };
            let why = [why.clone(), refused.to_string(), format!("{refused:?}")].concat();
            assert!(!why.contains("secret"), "{why}");
            assert_eq!(stored(&folder, table), BTreeMap::new());
        }
    }
}

/// What one flipped bit in the file does to a row: its name has the same bytes and is no text any more.
const FLIPPED: &str = "UPDATE {t} SET name = CAST(name AS BLOB) WHERE id <> 'a'";

/// SQLite looks at every value of a row that it writes to, also at those that stay.
#[test]
fn a_row_with_a_text_made_a_blob_is_put_right_or_deleted_and_not_retired() {
    // The id comes from the file too, so it can be any text.
    let long = format!("b\n{}", "é".repeat(200));
    let cut = format!("b\u{FFFD}{}", "é".repeat(127));
    for (id, told) in [("b", "b"), (&long, &cut)] {
        for table in [PUMPS, ALL_OURS, ZONES, DELETING] {
            let (folder, _store, mut writer) = made();
            let both = [row("a", "One", "on"), row(id, "Two", "on")];
            follow(&mut writer, table, &both, 1).unwrap();
            let right = stored(&folder, table);
            tamper(&folder, table, FLIPPED);
            let damaged = stored(&folder, table);
            assert_ne!(damaged, right);
            let followed = follow(&mut writer, table, &[], 2);
            if table.gone == Gone::Deleted {
                assert_eq!(followed, Ok([2, 0, 0, 0]));
                assert_eq!(stored(&folder, table), BTreeMap::new());
                continue;
            }
            let refused = NotFollowed::NotRetired {
                table: "made_pump",
                id: told.to_owned(),
            };
            let says = "a row of the table made_pump has a value of the wrong type and cannot be retired: ";
            assert_eq!(refused.to_string(), format!("{says}{told}"));
            assert_eq!(followed, Err(ChangeError::NotStored(refused)));
            // Also the other row, which was retired before it, is as it was.
            assert_eq!(stored(&folder, table), damaged);
            assert_eq!(follow(&mut writer, table, &both, 3), Ok([0, 1, 0, 0]));
            assert_eq!(stored(&folder, table), right);
            assert_eq!(follow(&mut writer, table, &[], 4), Ok([2, 0, 0, 0]));
        }
    }
}

/// Not a number that breaks another rule, not a wanted value of the wrong type, and not a table that somebody has altered.
#[test]
fn no_other_error_is_taken_for_a_row_that_cannot_be_retired() {
    let (folder, _store, mut writer) = made();
    let both = [row("a", "One", "on"), row("b", "Two", "on")];
    let mut wrong = both.clone();
    wrong[1].1[0] = Value::Blob(vec![0]);
    // The last one is of a row that is brought back.
    for (there, wanted, revision, rule) in [
        (&both[..], &both[..1], 0, "CHECK"),
        (&both, &wrong, 2, "BLOB"),
        (&both[..1], &wrong, 2, "BLOB"),
    ] {
        follow(&mut writer, PUMPS, &both, 1).unwrap();
        follow(&mut writer, PUMPS, there, 1).unwrap();
        let refused = follow(&mut writer, PUMPS, wanted, revision);
        assert!(
            matches!(&refused, Err(ChangeError::NotStored(NotFollowed::Store(StoreError::Sqlite(why)))) if why.contains(rule)),
            "{refused:?}"
        );
    }
    follow(&mut writer, PUMPS, &both, 3).unwrap();
    tamper(&folder, PUMPS, FLIPPED);
    drop(other(
        &folder,
        "ALTER TABLE made_pump RENAME COLUMN mark TO note",
    ));
    let altered = NotFollowed::Store(StoreError::OtherShape("made_pump"));
    let refused = follow(&mut writer, PUMPS, &both[..1], 4);
    assert_eq!(refused, Err(ChangeError::NotStored(altered)));
}

/// A number of a revision that no column holds. It is not for the table to find out.
#[test]
fn a_number_that_does_not_fit_is_refused() {
    let (folder, _store, mut writer) = made();
    follow(&mut writer, PUMPS, &[row("a", "One", "on")], 1).unwrap();
    let before = stored(&folder, PUMPS);
    let highest = u64::try_from(i64::MAX).unwrap();
    let refused = follow(&mut writer, PUMPS, &[], highest + 1);
    assert!(
        matches!(&refused, Err(ChangeError::NotStored(NotFollowed::Store(StoreError::Sqlite(why)))) if !why.contains("CHECK")),
        "{refused:?}"
    );
    assert_eq!(stored(&folder, PUMPS), before);
    assert_eq!(follow(&mut writer, PUMPS, &[], highest), Ok([1, 0, 0, 0]));
}

/// The pumps under another name.
fn named(name: &'static str) -> Table {
    Table {
        shape: Shape {
            name,
            ..PUMPS.shape
        },
        ..PUMPS
    }
}

fn refused(table: Table) -> Option<Misuse> {
    Wanted::of(table, [row("a", "One", "on")]).err()
}

/// The name of each table that a file of this folder makes, but for those of the tests.
fn tables_in(folder: &Path) -> Vec<String> {
    let inside = fs::read_dir(folder).unwrap().map(|it| it.unwrap().path());
    let inside = inside.filter(|path| path.file_stem().is_some_and(|name| name != "tests"));
    let tables = inside.flat_map(|path| {
        if path.is_dir() {
            return tables_in(&path);
        }
        let text = fs::read_to_string(&path).unwrap();
        let lines = text
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"));
        let made = lines.filter_map(|line| line.split_once("CREATE TABLE "));
        made.map(|(_, name)| name.split(' ').next().unwrap().to_owned())
            .collect()
    });
    tables.collect()
}

/// They are read from the sources of the crate, so one that is added later is among them.
#[test]
fn no_table_of_this_crate_and_none_of_sqlite_is_followed_whatever_it_is_called() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let shapes = [
        journal::SHAPE,
        journal::SUBJECT_SHAPE,
        crate::store::start::SHAPE,
        WRITER_SHAPE,
    ];
    let _writer = store.writer(&shapes).unwrap();
    let files = folder.files();
    let tables = tables_in(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    for shape in shapes {
        assert!(tables.iter().any(|name| name == shape.name), "{tables:?}");
    }
    let of_sqlite = ["sqlite_sequence", "sqlite_schema"].map(str::to_owned);
    for name in tables.into_iter().chain(of_sqlite) {
        let other_ways = [
            name.to_uppercase(),
            format!("\"{name}\""),
            format!("[{name}]"),
            format!("main.{name}"),
            format!(" {name}"),
        ];
        let name: &str = name.leak();
        assert_eq!(refused(named(name)), Some(Misuse::OfTheStore(name)));
        for other in other_ways {
            let other: &str = other.leak();
            assert_eq!(refused(named(other)), Some(Misuse::NotPlain(other)));
        }
    }
    assert!(folder.files() == files);
}

#[test]
fn a_name_that_is_not_plain_is_refused_for_the_table_and_for_each_column() {
    for name in [
        "", "Pump", "pumP", "a.b", "a\"b", "a b", "a-b", "a;b", "a'b", "1a", "_a", "é", "aé", "a\0",
    ] {
        let wrong = Some(Misuse::NotPlain(name));
        let of_a_column: &'static [&'static str] = vec!["speed", name].leak();
        for table in [
            named(name),
            Table { id: name, ..PUMPS },
            Table {
                only: Some((name, "field")),
                ..PUMPS
            },
            Table {
                gone: Gone::Retired(name),
                ..PUMPS
            },
            Table {
                columns: of_a_column,
                ..PUMPS
            },
        ] {
            assert_eq!(refused(table), wrong, "{table:?}");
        }
    }
    // These are names. The two beginnings are only those of a table.
    let columns = &["a", "z9_", "base_name", "sqlite_name"];
    let wanted = Wanted::of(Table { columns, ..PUMPS }, []);
    assert!(wanted.is_ok());
}

#[test]
fn a_table_that_cannot_be_followed_is_refused_before_anything_is_read() {
    let indexed = |indexes| Table {
        shape: Shape {
            indexes,
            ..PUMPS.shape
        },
        ..PUMPS
    };
    let with = |columns| Table { columns, ..PUMPS };
    let pump = "made_pump";
    for (table, misuse) in [
        (indexed(&[]), Misuse::NoIndexById(pump)),
        (
            indexed(&[("i", "CREATE INDEX i ON made_pump (id)")]),
            Misuse::NoIndexById(pump),
        ),
        (
            indexed(&[("i", "CREATE UNIQUE INDEX i ON made_pump (id, name)")]),
            Misuse::NoIndexById(pump),
        ),
        (with(&[]), Misuse::NoColumn(pump)),
        (with(&["name", "name"]), Misuse::ColumnTwice("name")),
        (with(&["name", "id"]), Misuse::ColumnTwice("id")),
        (with(&["source"]), Misuse::ColumnTwice("source")),
        (with(&["retired_in"]), Misuse::ColumnTwice("retired_in")),
    ] {
        assert_eq!(refused(table), Some(misuse), "{table:?}");
    }
    assert_eq!(BOTH.map(refused), [None, None]);
}

#[test]
fn a_column_that_the_table_does_not_have_is_an_error_of_the_store() {
    let (_folder, _store, mut writer) = made();
    let table = Table {
        columns: &["colour"],
        ..PUMPS
    };
    let wanted = Wanted::of(table, []).unwrap_or_else(|misuse| panic!("{misuse}"));
    let refused = wanted.compare(&mut writer).map(drop);
    assert!(
        matches!(&refused, Err(NotFollowed::Store(StoreError::Sqlite(why))) if why.contains("colour")),
        "{refused:?}"
    );
}

#[test]
fn rows_that_cannot_be_wanted_are_refused_by_their_id() {
    let (id, values) = row("b", "secret", "on");
    let fine = row("a", "One", "on");
    let with =
        |values: Vec<Value>| Wanted::of(PUMPS, [fine.clone(), (id.clone(), values)]).map(drop);
    let none = [values[0].clone(), Value::Real(f64::NAN), values[2].clone()];
    let more = [values.clone(), vec![Value::Null]].concat();
    for (values, misuse) in [
        (values[..2].to_vec(), Misuse::WrongCount(id.clone())),
        (more, Misuse::WrongCount(id.clone())),
        (vec![], Misuse::WrongCount(id.clone())),
        (none.to_vec(), Misuse::NotANumber(id.clone())),
    ] {
        assert!(!misuse.to_string().contains("secret"));
        assert_eq!(with(values), Err(misuse));
    }
    let twice = [fine.clone(), (id.clone(), values.clone()), fine.clone()];
    let twice = Wanted::of(PUMPS, twice).map(drop);
    assert_eq!(twice, Err(Misuse::WantedTwice(fine.0.clone())));
    assert_eq!(with(values), Ok(()));
}

/// It can be any text, of a document or of a file that somebody has altered.
#[test]
fn an_id_in_the_words_of_an_error_is_on_one_short_line() {
    let long = format!("\n{}", "x".repeat(999));
    let cut = format!("\u{FFFD}{}", "x".repeat(255));
    for (error, says) in [
        (
            Misuse::WantedTwice(long.clone()).to_string(),
            format!("two rows have the id {cut}"),
        ),
        (
            Misuse::WrongCount(long.clone()).to_string(),
            format!("the row {cut} has not one value for each column"),
        ),
        (
            Misuse::NotANumber(long.clone()).to_string(),
            format!("the row {cut} has a value that is not a number"),
        ),
        (
            NotFollowed::Taken(vec![long, "b".to_owned()]).to_string(),
            format!("2 ids belong to other rows, the first is {cut}"),
        ),
    ] {
        assert_eq!(error, says);
    }
}
