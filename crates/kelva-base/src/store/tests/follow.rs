//! That a table follows what is wanted of it, tried on two that are made up: one that retires a row and has rows of
//! somebody else, and one that deletes.

mod between;
mod failures;
mod histories;

use std::collections::BTreeMap;
use std::sync::mpsc;

use rusqlite::types::Value;

use crate::journal;
use crate::store::follow::{Gone, Misuse, NotFollowed, Table, Wanted, What};

use super::*;

const PUMPS: Table = Table {
    shape: Shape {
        name: "made_pump",
        table: "\
CREATE TABLE made_pump (
    number INTEGER PRIMARY KEY,
    id TEXT NOT NULL,
    source TEXT CHECK (source IN ('field', 'published')),
    name TEXT NOT NULL CHECK (name <> ''),
    speed REAL,
    mode TEXT NOT NULL CHECK (mode IN ('on', 'off')),
    mark TEXT,
    retired_in INTEGER CHECK (retired_in > 0)
) STRICT",
        indexes: &[(
            "made_pump_by_id",
            "CREATE UNIQUE INDEX made_pump_by_id ON made_pump (id)",
        )],
    },
    id: "id",
    columns: &["name", "speed", "mode"],
    only: Some(("source", "field")),
    gone: Gone::Retired("retired_in"),
};

const ZONES: Table = Table {
    shape: Shape {
        name: "made_zone",
        table: "\
CREATE TABLE made_zone (
    number INTEGER PRIMARY KEY,
    id TEXT NOT NULL,
    name TEXT NOT NULL CHECK (name <> ''),
    speed REAL,
    mode TEXT NOT NULL CHECK (mode IN ('on', 'off')),
    mark TEXT
) STRICT",
        indexes: &[(
            "made_zone_by_id",
            "CREATE UNIQUE INDEX made_zone_by_id ON made_zone (id)",
        )],
    },
    only: None,
    gone: Gone::Deleted,
    ..PUMPS
};

const BOTH: [Table; 2] = [PUMPS, ZONES];

/// The pumps in the other two ways: one that deletes and has rows of somebody else, and one that retires and has none.
const DELETING: Table = Table {
    gone: Gone::Deleted,
    ..PUMPS
};
const ALL_OURS: Table = Table {
    only: None,
    ..PUMPS
};

fn made() -> (Folder, Store, Writer) {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let shapes = [PUMPS.shape, ZONES.shape];
    let writer = store.writer(&shapes).unwrap();
    (folder, store, writer)
}

/// A wanted row. Its speed is the length of its name.
fn row(id: &str, name: &str, mode: &str) -> (String, Vec<Value>) {
    #[expect(clippy::cast_precision_loss, reason = "the names are short")]
    let speed = name.len() as f64;
    let text = |text: &str| Value::Text(text.to_owned());
    (id.to_owned(), vec![text(name), speed.into(), text(mode)])
}

fn wanted(table: Table, rows: &[(String, Vec<Value>)]) -> Wanted {
    let wanted = Wanted::of(table, rows.iter().cloned());
    wanted.unwrap_or_else(|misuse| panic!("{misuse}"))
}

/// How many rows were taken away, changed, brought back and added.
type Counts = [usize; 4];

const ALL: [What; 4] = [
    What::TakenAway,
    What::Changed,
    What::BroughtBack,
    What::Added,
];

/// Has the table follow these rows.
fn follow(
    writer: &mut Writer,
    table: Table,
    rows: &[(String, Vec<Value>)],
    revision: u64,
) -> Result<Counts, ChangeError<NotFollowed>> {
    let wanted = wanted(table, rows);
    let difference = wanted.compare(writer).map_err(ChangeError::NotStored)?;
    writer.change(|change| difference.apply(change, revision))?;
    let counts = ALL.map(|what| difference.count(what));
    assert_eq!(difference.rows(), counts.iter().sum::<usize>());
    Ok(counts)
}

/// Every row of the table as SQLite has it, by its id: its number, whose it is, its three values, its mark and the revision
/// that took it away.
fn stored(folder: &Folder, table: Table) -> BTreeMap<String, String> {
    let is_zone = table.shape.name == ZONES.shape.name;
    let (source, retired) = if is_zone {
        ("'-'", "NULL")
    } else {
        ("quote(source)", "retired_in")
    };
    let values = "quote(name), quote(speed), quote(mode), quote(mark)";
    let select = format!(
        "SELECT quote(id), concat_ws(' ', number, {source}, {values}, quote({retired})) FROM {}",
        table.shape.name
    );
    let connection = plain(folder, &[table.shape]);
    let mut statement = connection.prepare(&select).unwrap();
    let rows = statement.query_map([], |row| {
        // What somebody has altered can be no text at all.
        let words =
            |place| Ok(String::from_utf8_lossy(row.get_ref(place)?.as_bytes()?).into_owned());
        let id: rusqlite::Result<_> = words(0);
        Ok((id?.trim_matches('\'').to_owned(), words(1)?))
    });
    rows.unwrap().map(Result::unwrap).collect()
}

/// The same for what a test expects.
fn rows<const N: usize>(rows: [(&str, &str); N]) -> BTreeMap<String, String> {
    let owned = |(id, row): (&str, &str)| (id.to_owned(), row.to_owned());
    rows.map(owned).into()
}

/// Somebody does this with the table, in which `{t}` is its name. Nothing keeps to its rules meanwhile.
fn tamper(folder: &Folder, table: Table, does: &str) {
    let (name, rules) = (table.shape.name, table.shape.table.replace('\'', "''"));
    let no_rules = rules.replace(" NOT NULL", "").replace(") STRICT", ")");
    let has = |text: &str| {
        format!(
            "PRAGMA writable_schema = ON; UPDATE sqlite_schema SET sql = '{text}' WHERE name = '{name}'; \
             PRAGMA writable_schema = RESET;"
        )
    };
    let (before, after) = (has(&no_rules), has(&rules));
    let does = does.replace("{t}", name);
    drop(other(
        folder,
        &format!("PRAGMA ignore_check_constraints = ON; {before} {does}; {after}"),
    ));
}

#[test]
fn a_table_that_is_equal_is_not_written_to() {
    for table in BOTH {
        let (folder, _store, mut writer) = made();
        let rows = [row("a", "One", "on"), row("b", "Two", "off")];
        let wanted = wanted(table, &rows);
        let difference = wanted.compare(&mut writer).unwrap();
        assert!(difference.table_was_empty());
        assert_eq!(follow(&mut writer, table, &rows, 1), Ok([0, 0, 0, 2]));
        let files = folder.files();
        let difference = wanted.compare(&mut writer).unwrap();
        assert_eq!((difference.rows(), difference.first()), (0, None));
        assert!(!difference.table_was_empty());
        assert_eq!(follow(&mut writer, table, &rows, 2), Ok([0; 4]));
        assert!(folder.files() == files);
    }
}

/// The mark stands for a column that the node itself writes.
#[test]
fn a_row_that_is_changed_retired_and_wanted_again_stays_the_same_row_and_keeps_its_mark() {
    let (folder, _store, mut writer) = made();
    let both = [row("a", "One", "on"), row("b", "Two", "off")];
    let changed = [row("a", "One", "on"), row("b", "Second", "off")];
    assert_eq!(follow(&mut writer, PUMPS, &both, 1), Ok([0, 0, 0, 2]));
    drop(other(&folder, "UPDATE made_pump SET mark = 'seen'"));
    let one = ("a", "1 'field' 'One' 3.0 'on' 'seen' NULL");
    for (wanted, revision, counts, second) in [
        (&both[..], 2, [0, 0, 0, 0], "'Two' 3.0 'off' 'seen' NULL"),
        (&changed, 3, [0, 1, 0, 0], "'Second' 6.0 'off' 'seen' NULL"),
        (&both[..1], 4, [1, 0, 0, 0], "'Second' 6.0 'off' 'seen' 4"),
        // It keeps the number of the revision that took it away.
        (&both[..1], 5, [0, 0, 0, 0], "'Second' 6.0 'off' 'seen' 4"),
        (&changed, 6, [0, 0, 1, 0], "'Second' 6.0 'off' 'seen' NULL"),
        (&both[..1], 7, [1, 0, 0, 0], "'Second' 6.0 'off' 'seen' 7"),
        // Once more, and it says something else too.
        (&both, 8, [0, 0, 1, 0], "'Two' 3.0 'off' 'seen' NULL"),
    ] {
        let followed = follow(&mut writer, PUMPS, wanted, revision);
        assert_eq!(followed, Ok(counts), "{revision}");
        let second = format!("2 'field' {second}");
        assert_eq!(stored(&folder, PUMPS), rows([one, ("b", &second)]));
    }
    assert_eq!(follow(&mut writer, PUMPS, &[], 9), Ok([2, 0, 0, 0]));
    assert_eq!(stored(&folder, PUMPS).len(), 2);
}

#[test]
fn a_row_that_is_deleted_and_wanted_again_is_a_new_one_with_the_old_id() {
    let (folder, _store, mut writer) = made();
    let both = [row("a", "One", "on"), row("b", "Two", "off")];
    assert_eq!(follow(&mut writer, ZONES, &both, 1), Ok([0, 0, 0, 2]));
    drop(other(&folder, "UPDATE made_zone SET mark = 'seen'"));
    let changed = [row("a", "First", "on"), row("b", "Two", "off")];
    assert_eq!(follow(&mut writer, ZONES, &changed, 2), Ok([0, 1, 0, 0]));
    let one = ("a", "1 - 'First' 5.0 'on' 'seen' NULL");
    let two = ("b", "2 - 'Two' 3.0 'off' 'seen' NULL");
    assert_eq!(stored(&folder, ZONES), rows([one, two]));
    assert_eq!(
        follow(&mut writer, ZONES, &changed[..1], 3),
        Ok([1, 0, 0, 0])
    );
    assert_eq!(stored(&folder, ZONES), rows([one]));
    assert_eq!(follow(&mut writer, ZONES, &changed, 4), Ok([0, 0, 0, 1]));
    let again = ("b", "2 - 'Two' 3.0 'off' NULL NULL");
    assert_eq!(stored(&folder, ZONES), rows([one, again]));
}

/// No index holds the names unique.
#[test]
fn two_rows_can_swap_what_they_say() {
    for table in BOTH {
        let (folder, _store, mut writer) = made();
        let before = [row("a", "One", "on"), row("b", "Second", "off")];
        let after = [row("a", "Second", "off"), row("b", "One", "on")];
        follow(&mut writer, table, &before, 1).unwrap();
        let [one, second] = ["a", "b"].map(|id| stored(&folder, table)[id].clone());
        assert_eq!(follow(&mut writer, table, &after, 2), Ok([0, 2, 0, 0]));
        let swapped = [("a", "1", &second), ("b", "2", &one)];
        let swapped = swapped.map(|(id, number, other)| (id, format!("{number}{}", &other[1..])));
        let found = stored(&folder, table);
        assert_eq!(found, swapped.map(|(id, row)| (id.to_owned(), row)).into());
    }
}

/// With an index that holds the names unique. Two rows that swap theirs are refused then, and nothing is stored.
#[test]
fn what_goes_and_what_changes_makes_room_for_what_comes() {
    const NAMED: Table = Table {
        shape: Shape {
            indexes: &[
                ZONES.shape.indexes[0],
                (
                    "made_zone_by_name",
                    "CREATE UNIQUE INDEX made_zone_by_name ON made_zone (name)",
                ),
            ],
            ..ZONES.shape
        },
        ..ZONES
    };
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut writer = store.writer(&[NAMED.shape]).unwrap();
    let before = [row("b", "One", "on"), row("c", "Two", "on")];
    let after = [row("a", "One", "on"), row("b", "Two", "on")];
    let swapped = [row("a", "Two", "on"), row("b", "One", "on")];
    follow(&mut writer, NAMED, &before, 1).unwrap();
    assert_eq!(follow(&mut writer, NAMED, &after, 2), Ok([1, 1, 0, 1]));
    let stays = stored(&folder, NAMED);
    let refused = follow(&mut writer, NAMED, &swapped, 3);
    assert!(
        matches!(&refused, Err(ChangeError::NotStored(NotFollowed::Store(StoreError::Sqlite(why)))) if why.contains("UNIQUE")),
        "{refused:?}"
    );
    assert_eq!(stored(&folder, NAMED), stays);
}

/// What somebody does to the second of three rows, and how many rows are written then.
const ALTERED: [(&str, Counts); 12] = [
    ("UPDATE {t} SET name = 'Wrong' WHERE id = 'b'", [0, 1, 0, 0]),
    ("UPDATE {t} SET speed = 3.5 WHERE id = 'b'", [0, 1, 0, 0]),
    ("UPDATE {t} SET speed = NULL WHERE id = 'b'", [0, 1, 0, 0]),
    // A word of no list, a text that is empty, and one that is no text.
    (
        "UPDATE {t} SET mode = 'sideways' WHERE id = 'b'",
        [0, 1, 0, 0],
    ),
    ("UPDATE {t} SET name = '' WHERE id = 'b'", [0, 1, 0, 0]),
    (
        "UPDATE {t} SET name = CAST(x'ff' AS TEXT) WHERE id = 'b'",
        [0, 1, 0, 0],
    ),
    // Values of another type. The first one has the bytes of the right one.
    (
        "UPDATE {t} SET name = CAST(name AS BLOB) WHERE id = 'b'",
        [0, 1, 0, 0],
    ),
    ("UPDATE {t} SET speed = 'fast' WHERE id = 'b'", [0, 1, 0, 0]),
    (
        "UPDATE {t} SET mode = NULL, name = x'00' WHERE id = 'b'",
        [0, 1, 0, 0],
    ),
    ("DELETE FROM {t} WHERE id = 'b'", [0, 0, 0, 1]),
    ("DELETE FROM {t}", [0, 0, 0, 3]),
    ("UPDATE {t} SET name = 'Wrong'", [0, 3, 0, 0]),
];

#[test]
fn whatever_somebody_has_altered_is_put_right() {
    for table in BOTH {
        for (does, counts) in ALTERED {
            let (folder, _store, mut writer) = made();
            let three = [
                row("a", "One", "on"),
                row("b", "Two", "on"),
                row("c", "Three", "off"),
            ];
            follow(&mut writer, table, &three, 1).unwrap();
            drop(other(&folder, "UPDATE made_pump SET mark = 'seen'"));
            let before = stored(&folder, table);
            tamper(&folder, table, does);
            assert_ne!(stored(&folder, table), before, "{does}");
            assert_eq!(
                follow(&mut writer, table, &three, 1),
                Ok(counts),
                "{table:?} {does}"
            );
            let after = stored(&folder, table);
            if counts[3] == 0 {
                assert_eq!(after, before, "{does}");
            } else {
                // A new row has a new number and no mark.
                let says = |row: &String| row[1..].replace("'seen'", "NULL");
                let says = |rows: BTreeMap<_, _>| rows.values().map(says).collect::<Vec<_>>();
                assert_eq!(says(after), says(before), "{does}");
            }
            assert_eq!(follow(&mut writer, table, &three, 1), Ok([0; 4]), "{does}");
        }
    }
}

/// Of a row that is wanted, and of one that is not. What is there instead of a number is no number of a revision.
#[test]
fn a_wrong_word_for_a_retired_row_is_put_right_too() {
    let (folder, _store, mut writer) = made();
    let both = [row("a", "One", "on"), row("b", "Two", "on")];
    follow(&mut writer, PUMPS, &both, 1).unwrap();
    for (retired, written) in [("7", 0), ("-7", 0), ("'seven'", 1), ("x'07'", 1)] {
        let does = format!("UPDATE {{t}} SET retired_in = {retired}");
        tamper(&folder, PUMPS, &does);
        let counts = [written, 0, 1, 0];
        assert_eq!(
            follow(&mut writer, PUMPS, &both[..1], 9),
            Ok(counts),
            "{retired}"
        );
        let number = if written == 0 { retired } else { "9" };
        let two = format!("2 'field' 'Two' 3.0 'on' NULL {number}");
        let one = ("a", "1 'field' 'One' 3.0 'on' NULL NULL");
        assert_eq!(stored(&folder, PUMPS), rows([one, ("b", &two)]));
    }
}

/// The row with the altered id is one that nobody wants, whatever is in it.
#[test]
fn a_row_whose_id_was_altered_goes_and_the_wanted_one_comes() {
    for (table, id) in [
        (PUMPS, "'x'"),
        (PUMPS, "CAST(x'ff41' AS TEXT)"),
        (PUMPS, "''"),
        (ZONES, "'x'"),
        (ZONES, "CAST(x'ff41' AS TEXT)"),
        (ZONES, "''"),
    ] {
        let (folder, _store, mut writer) = made();
        let both = [row("a", "One", "on"), row("b", "Two", "on")];
        follow(&mut writer, table, &both, 1).unwrap();
        let does = format!("UPDATE {{t}} SET id = {id} WHERE id = 'b'");
        tamper(&folder, table, &does);
        assert_eq!(
            follow(&mut writer, table, &both, 2),
            Ok([1, 0, 0, 1]),
            "{id}"
        );
        assert_eq!(follow(&mut writer, table, &both, 3), Ok([0; 4]), "{id}");
        let found = stored(&folder, table);
        assert!(found["b"].contains("'Two' 3.0 'on' NULL NULL"), "{found:?}");
        let retired = found.values().filter(|row| row.ends_with(" 2")).count();
        let is_retiring = usize::from(table.gone != Gone::Deleted);
        assert_eq!((found.len(), retired), (2 + is_retiring, is_retiring));
    }
}

#[test]
fn a_row_without_a_text_as_its_id_is_refused_and_everything_stays() {
    for table in BOTH {
        for id in ["NULL", "x'62'"] {
            let (folder, _store, mut writer) = made();
            let both = [row("a", "One", "on"), row("b", "Two", "on")];
            follow(&mut writer, table, &both, 1).unwrap();
            let does = format!("UPDATE {{t}} SET id = {id} WHERE id = 'b'");
            tamper(&folder, table, &does);
            let files = folder.files();
            let refused = Err(ChangeError::NotStored(NotFollowed::WrongId(
                table.shape.name,
            )));
            assert_eq!(follow(&mut writer, table, &both, 2), refused, "{id}");
            assert!(folder.files() == files);
        }
    }
}

/// One bit of the file, in the id of the row itself or in the one that the index has for it. With 1,100 rows before it, the
/// second reading meets it.
#[test]
fn a_row_with_another_id_than_its_index_is_refused_and_everything_stays() {
    for (table, before) in [(PUMPS, 1), (ZONES, 1), (PUMPS, 1_100), (ZONES, 1_100)] {
        let (folder, store, mut writer) = made();
        let others = (0..before).map(|it| row(&format!("a{it:04}"), "One", "on"));
        let others: Vec<_> = others.collect();
        let with = |name| [&others[..], &[row("id_b", name, "on")]].concat();
        let (all, changed) = (with("Two"), with("New"));
        follow(&mut writer, table, &all, 1).unwrap();
        drop((store, writer));
        let sound = fs::read(folder.file()).unwrap();
        let ids = sound.windows(4).enumerate();
        let places: Vec<_> = ids
            .filter(|(_, it)| it == b"id_b")
            .map(|(at, _)| at)
            .collect();
        assert_eq!(places.len(), 2);
        for at in places {
            for rows in [&all, &changed, &others] {
                let mut bytes = sound.clone();
                bytes[at + 3] ^= 1;
                fs::write(folder.file(), bytes).unwrap();
                let before = stored(&folder, table);
                let store = Store::open(&folder.file()).unwrap();
                let mut writer = store.writer(&[table.shape]).unwrap();
                let refused = NotFollowed::WrongId(table.shape.name);
                let refused = Err(ChangeError::NotStored(refused));
                assert_eq!(follow(&mut writer, table, rows, 2), refused, "{at}");
                assert_eq!(stored(&folder, table), before);
            }
        }
    }
}

/// The reading of a row's own id has a name for the table and one for the place of a row, and neither is one of these.
#[test]
fn a_table_called_own_with_a_column_called_rowid_is_followed() {
    let own = Table {
        shape: Shape {
            name: "own",
            table: "CREATE TABLE own (id TEXT NOT NULL, rowid TEXT) STRICT",
            indexes: &[("own_by_id", "CREATE UNIQUE INDEX own_by_id ON own (id)")],
        },
        columns: &["rowid"],
        ..ZONES
    };
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut writer = store.writer(&[own.shape]).unwrap();
    let same = ["a", "b"].map(|id| (id.to_owned(), vec![Value::Text("same".to_owned())]));
    assert_eq!(follow(&mut writer, own, &same, 1), Ok([0, 0, 0, 2]));
    assert_eq!(follow(&mut writer, own, &same, 2), Ok([0; 4]));
}

#[test]
fn a_row_of_somebody_else_stays_and_an_id_that_it_has_is_named() {
    for whose in [
        "'published'",
        "'pirate'",
        "'FIELD'",
        "NULL",
        "x'6669656c64'",
    ] {
        let (folder, _store, mut writer) = made();
        let all = ["a", "b", "c", "d"].map(|id| row(id, "One", "on"));
        follow(&mut writer, PUMPS, &all, 1).unwrap();
        let does = format!("UPDATE {{t}} SET source = {whose}, name = 'Theirs' WHERE id > 'b'");
        tamper(&folder, PUMPS, &does);
        let theirs = stored(&folder, PUMPS);
        let changes = [row("a", "New", "on")];
        assert_eq!(
            follow(&mut writer, PUMPS, &changes, 2),
            Ok([1, 1, 0, 0]),
            "{whose}"
        );
        let after = stored(&folder, PUMPS);
        for id in ["c", "d"] {
            assert_eq!(after[id], theirs[id], "{whose}");
        }
        // Every one of them is named, and nothing else is done then.
        let files = folder.files();
        let taken = NotFollowed::Taken(vec!["c".to_owned(), "d".to_owned()]);
        assert_eq!(
            follow(&mut writer, PUMPS, &all, 3),
            Err(ChangeError::NotStored(taken)),
            "{whose}"
        );
        assert!(folder.files() == files);
        // Without any other row the table is not one that was never filled.
        drop(other(&folder, "DELETE FROM made_pump WHERE id < 'c'"));
        let wanted = wanted(PUMPS, &changes);
        assert!(!wanted.compare(&mut writer).unwrap().table_was_empty());
    }
}

/// One reading has 1,000 rows. The last row of a full one, the first of the next and the last of all are changed.
#[test]
fn no_row_is_left_out_where_one_reading_ends_and_the_next_begins() {
    for (table, count) in [
        (PUMPS, 999),
        (PUMPS, 1_000),
        (PUMPS, 1_001),
        (ZONES, 1_000),
        (ZONES, 2_001),
    ] {
        let (folder, store, mut writer) = made();
        let id = |number: usize| format!("{number:05}");
        let all: Vec<_> = (1..=count).map(|it| row(&id(it), "One", "on")).collect();
        assert_eq!(follow(&mut writer, table, &all, 1), Ok([0, 0, 0, count]));
        // Every reading is a long one from now on, so that the store names it.
        store.0.reads.long_is(Duration::ZERO);
        assert_eq!(follow(&mut writer, table, &all, 1), Ok([0; 4]));
        assert_eq!(store.read_times().long.len(), count / 1_000 + 1, "{count}");
        let places = [1, 999, 1_000, 1_001, 2_000, count];
        let mut places: Vec<_> = places.into_iter().filter(|it| *it <= count).collect();
        places.dedup();
        let ids: Vec<_> = places.iter().map(|it| format!("'{}'", id(*it))).collect();
        let name = table.shape.name;
        let wrong = format!(
            "UPDATE {name} SET name = 'Wrong' WHERE id IN ({})",
            ids.join(", ")
        );
        drop(other(&folder, &wrong));
        let counts = [0, places.len(), 0, 0];
        assert_eq!(follow(&mut writer, table, &all, 1), Ok(counts), "{count}");
        // The last one gets an id that is no text, which the next reading begins with when this one is full.
        let altered = format!("UPDATE {name} SET id = CAST(x'ff' AS TEXT) WHERE number = {count}");
        drop(other(&folder, &altered));
        assert_eq!(follow(&mut writer, table, &all, 2), Ok([1, 0, 0, 1]));
        assert_eq!(follow(&mut writer, table, &[], 3), Ok([count, 0, 0, 0]));
        assert_eq!(
            follow(&mut writer, table, &all, 4)
                .unwrap()
                .iter()
                .sum::<usize>(),
            count
        );
        assert_eq!(follow(&mut writer, table, &all, 5), Ok([0; 4]));
    }
}

/// Each value is the one that the table gives back, or a start would write the same row again for ever.
#[test]
fn a_value_that_was_stored_is_equal_to_the_wanted_one() {
    let (_folder, _store, mut writer) = made();
    let speeds = [-0.0, 0.1 + 0.2, f64::MIN_POSITIVE, f64::MAX, f64::INFINITY];
    let long = "long ".repeat(10_000);
    let names = ["a\0b", "é\u{1F600}", "'; --", long.as_str(), "7"];
    let rows: Vec<_> = speeds.into_iter().zip(names).enumerate().collect();
    let rows = rows.into_iter().map(|(number, (speed, name))| {
        let (id, mut values) = row(&number.to_string(), name, "on");
        values[1] = Value::Real(speed);
        (id, values)
    });
    let (none, mut values) = row("n", "None", "on");
    values[1] = Value::Null;
    let rows: Vec<_> = rows.chain([(none, values)]).collect();
    for table in BOTH {
        assert_eq!(follow(&mut writer, table, &rows, 1), Ok([0, 0, 0, 6]));
        assert_eq!(follow(&mut writer, table, &rows, 1), Ok([0; 4]));
    }
}

/// A reading that finds nothing but them goes on behind them. One that begins again would never end.
#[test]
fn more_rows_of_somebody_else_than_one_reading_has_are_passed_over() {
    let (folder, _store, mut writer) = made();
    follow(&mut writer, PUMPS, &[row("z", "One", "on")], 1).unwrap();
    let theirs = "WITH RECURSIVE it (n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM it WHERE n < 2500) \
        INSERT INTO made_pump (id, source, name, mode) SELECT printf('%05d', n), 'published', 'Theirs', 'on' FROM it";
    drop(other(&folder, theirs));
    let (tells, told) = mpsc::channel();
    thread::spawn(move || {
        let followed = follow(&mut writer, PUMPS, &[row("z", "New", "on")], 2);
        tells.send(followed).unwrap();
    });
    let followed = told.recv_timeout(Duration::from_secs(60));
    assert_eq!(followed, Ok(Ok([0, 1, 0, 0])));
}

#[test]
fn the_first_id_is_told_on_one_short_line_also_when_somebody_has_altered_it() {
    let (folder, _store, mut writer) = made();
    let both = [row("a", "One", "on"), row("b", "Two", "on")];
    follow(&mut writer, PUMPS, &both, 1).unwrap();
    let first = |writer: &mut Writer, rows: &[_]| {
        let wanted = wanted(PUMPS, rows);
        wanted.compare(writer).unwrap().first()
    };
    let before = [row("0", "New", "on"), row("b", "New", "on")];
    assert_eq!(first(&mut writer, &before).as_deref(), Some("0"));
    // Whatever is done to it, and not the first that is changed.
    let changed = [row("b", "New", "on"), row("c", "Three", "on")];
    assert_eq!(first(&mut writer, &changed).as_deref(), Some("a"));
    assert_eq!(first(&mut writer, &both[1..]).as_deref(), Some("a"));
    let altered = "UPDATE {t} SET id = char(10) || printf('%.*c', 999, 'x') WHERE id = 'a'";
    tamper(&folder, PUMPS, altered);
    let told = first(&mut writer, &both).unwrap();
    assert_eq!(told, format!("\u{FFFD}{}", "x".repeat(255)));
}
