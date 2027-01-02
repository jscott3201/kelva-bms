//! A death, a disk that fails and input that is wrong.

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

/// SQLite looks at every value of a row that it writes, also at those that stay. So the row of a damaged file that is not
/// wanted any more is not retired while it has a value of another type. It is put right when it is wanted, and deleted.
#[test]
fn a_row_with_a_value_of_another_type_is_not_retired_and_the_error_says_so() {
    let (folder, _store, mut writer) = made();
    let both = [row("a", "One", "on"), row("b", "Two", "on")];
    for table in BOTH {
        follow(&mut writer, table, &both, 1).unwrap();
        tamper(&folder, table, "UPDATE {t} SET name = x'00' WHERE id = 'b'");
    }
    let before = stored(&folder, PUMPS);
    let refused = follow(&mut writer, PUMPS, &both[..1], 2);
    assert!(
        matches!(&refused, Err(ChangeError::NotStored(NotFollowed::Store(StoreError::Sqlite(why)))) if why.contains("made_pump.name")),
        "{refused:?}"
    );
    assert_eq!(stored(&folder, PUMPS), before);
    assert_eq!(follow(&mut writer, PUMPS, &both, 2), Ok([0, 1, 0, 0]));
    assert_eq!(follow(&mut writer, PUMPS, &both[..1], 3), Ok([1, 0, 0, 0]));
    assert_eq!(follow(&mut writer, ZONES, &both[..1], 2), Ok([1, 0, 0, 0]));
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

#[test]
fn a_table_that_cannot_be_followed_is_refused_before_anything_is_read() {
    let of = |table: Table| Wanted::of(table, []).map(drop);
    let named = |name, indexes| Table {
        shape: Shape {
            name,
            indexes,
            ..PUMPS.shape
        },
        ..PUMPS
    };
    let journal = Table {
        shape: journal::SHAPE,
        ..ZONES
    };
    let subjects = Table {
        shape: journal::SUBJECT_SHAPE,
        ..ZONES
    };
    let pump = "made_pump";
    for (table, misuse) in [
        (journal, Misuse::OfTheBase("base_journal")),
        (subjects, Misuse::OfTheBase("base_journal_subject")),
        (
            named("BASE_Journal", &[]),
            Misuse::OfTheBase("BASE_Journal"),
        ),
        (named(pump, &[]), Misuse::NoIndexById(pump)),
        (
            named(pump, &[("i", "CREATE INDEX i ON made_pump (id)")]),
            Misuse::NoIndexById(pump),
        ),
        (
            named(
                pump,
                &[("i", "CREATE UNIQUE INDEX i ON made_pump (id, name)")],
            ),
            Misuse::NoIndexById(pump),
        ),
        (
            Table {
                columns: &[],
                ..PUMPS
            },
            Misuse::NoColumn(pump),
        ),
        (
            Table {
                columns: &["name", "Name"],
                ..PUMPS
            },
            Misuse::ColumnTwice("Name"),
        ),
        (
            Table {
                columns: &["name", "id"],
                ..ZONES
            },
            Misuse::ColumnTwice("id"),
        ),
        (
            Table {
                columns: &["source"],
                ..PUMPS
            },
            Misuse::ColumnTwice("source"),
        ),
        (
            Table {
                columns: &["retired_in"],
                ..PUMPS
            },
            Misuse::ColumnTwice("retired_in"),
        ),
    ] {
        assert_eq!(of(table), Err(misuse), "{table:?}");
    }
    assert_eq!(BOTH.map(of), [Ok(()), Ok(())]);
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
