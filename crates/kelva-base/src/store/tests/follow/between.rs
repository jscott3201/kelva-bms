//! What somebody else does to a table after the comparison and before the change.

use super::*;

/// The table at the comparison, and the rows that are wanted then: `a` is changed, `b` is equal, `c` goes, `d` was gone and
/// comes back, and `e` is new.
fn compared(writer: &mut Writer, table: Table) -> Wanted {
    let all = ["a", "b", "c", "d"].map(|id| row(id, "One", "on"));
    follow(writer, table, &all, 1).unwrap();
    follow(writer, table, &all[..3], 2).unwrap();
    wanted(table, &next())
}

fn next() -> [(String, Vec<Value>); 4] {
    let same = |id| row(id, "One", "on");
    [row("a", "New", "on"), same("b"), same("d"), same("e")]
}

/// Does this between the two. What comes of the change, and the table as it was before the change.
fn between(
    table: Table,
    does: &str,
) -> (
    Folder,
    Writer,
    Result<(), ChangeError<NotFollowed>>,
    BTreeMap<String, String>,
) {
    let (folder, _store, mut writer) = made();
    let wanted = compared(&mut writer, table);
    let difference = wanted.compare(&mut writer).unwrap();
    drop(other(&folder, &does.replace("{t}", table.shape.name)));
    let before = stored(&folder, table);
    let changed = writer.change(|change| difference.apply(change, 3));
    (folder, writer, changed, before)
}

const COLUMNS: &str = "INSERT INTO made_pump (id, source, name, mode) VALUES";

/// The last is what the next try comes to: the wanted id that is somebody else's by then, if there is one.
#[test]
fn when_a_row_that_the_change_needs_is_another_one_nothing_is_stored() {
    let adds = |source: &str| format!("{COLUMNS} ('e', '{source}', 'Other', 'on')");
    let (field, published) = (adds("field"), adds("published"));
    let zone = "INSERT INTO {t} (id, name, mode) VALUES ('e', 'Other', 'on')";
    let theirs = |id: &str| format!("UPDATE {{t}} SET source = 'published' WHERE id = '{id}'");
    let gone = |id: &str| format!("DELETE FROM {{t}} WHERE id = '{id}'");
    let retired = "UPDATE {t} SET retired_in = 7 WHERE id = 'c'".to_owned();
    for (table, does, taken) in [
        (PUMPS, field, None),
        (PUMPS, published, Some("e")),
        (PUMPS, theirs("a"), Some("a")),
        (PUMPS, theirs("c"), None),
        (PUMPS, theirs("d"), Some("d")),
        (PUMPS, gone("a"), None),
        (PUMPS, gone("c"), None),
        (PUMPS, gone("d"), None),
        (PUMPS, retired.clone(), None),
        (DELETING, theirs("a"), Some("a")),
        (DELETING, theirs("c"), None),
        (ALL_OURS, retired.clone(), None),
        (ZONES, zone.to_owned(), None),
        (ZONES, gone("a"), None),
        (ZONES, gone("c"), None),
    ] {
        let (folder, mut writer, changed, before) = between(table, &does);
        let came_between = Err(ChangeError::NotStored(NotFollowed::CameBetween));
        assert_eq!(changed, came_between, "{does}");
        assert_eq!(stored(&folder, table), before, "{does}");
        let again = follow(&mut writer, table, &next(), 4);
        let Some(id) = taken else {
            assert!(again.is_ok(), "{does} {again:?}");
            let after = stored(&folder, table);
            assert!(after["a"].contains("'New'"), "{does}");
            assert!(after["e"].contains("'One'"), "{does}");
            // One that is somebody else's or retired by now stays as it is.
            let stays = before.get("c").filter(|_| does.contains("'c'"));
            assert!(stays.is_none_or(|row| after["c"] == *row), "{does}");
            continue;
        };
        let taken = NotFollowed::Taken(vec![id.to_owned()]);
        assert_eq!(again, Err(ChangeError::NotStored(taken)), "{does}");
        assert_eq!(stored(&folder, table), before, "{does}");
    }
}

/// A mark of the node in its own column, and a row of somebody else with an id that nobody wants here.
#[test]
fn what_others_write_that_is_theirs_stays_and_does_not_hold_up_the_change() {
    let does =
        format!("UPDATE made_pump SET mark = 'seen'; {COLUMNS} ('f', 'published', 'F', 'on')");
    let (folder, _writer, changed, _) = between(PUMPS, &does);
    assert_eq!(changed, Ok(()));
    let expected = rows([
        ("a", "1 'field' 'New' 3.0 'on' 'seen' NULL"),
        ("b", "2 'field' 'One' 3.0 'on' 'seen' NULL"),
        ("c", "3 'field' 'One' 3.0 'on' 'seen' 3"),
        ("d", "4 'field' 'One' 3.0 'on' 'seen' NULL"),
        ("e", "6 'field' 'One' 3.0 'on' NULL NULL"),
        ("f", "5 'published' 'F' NULL 'on' NULL NULL"),
    ]);
    assert_eq!(stored(&folder, PUMPS), expected);
}
