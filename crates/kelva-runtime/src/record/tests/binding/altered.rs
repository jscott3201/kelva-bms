//! That whoever reads a binding learns when it is not the one that was saved.

use super::*;

/// Two bindings, after somebody did this to the file. The first has the id 3, and the newest the id 2, so that
/// no order of the ids is that of the bindings.
fn after(does: &str) -> Node {
    let mut node = Node::with_a_program();
    let file = node_file(b"a node file");
    node.saves(&content_of([plain("uSta", 1)]), &file, 3)
        .unwrap();
    node.saves(&content(), &file, 2).unwrap();
    node.folder.by_hand(does);
    node.restarted()
}

fn altered(number: u8) -> Unreadable {
    Unreadable::Altered(Record::Binding(id(number)))
}

#[test]
fn whatever_is_altered_in_a_binding_is_an_error_that_names_it() {
    let other = id::<kelva_base::id::kind::Point>(77);
    let text = "CASE WHEN typeof(COLUMN) = 'text' THEN 'x' ELSE 'pass' END";
    let mut cases = vec![
        format!("UPDATE runtime_binding_input SET point = '{other}' WHERE binding = ID AND ordinal = 1"),
        "UPDATE runtime_binding_input SET range_low = 0.0 WHERE binding = ID AND ordinal = 1".into(),
        "UPDATE runtime_binding_input SET fault_approved_by_name = 'Ada Other' WHERE binding = ID AND ordinal = 1".into(),
        "UPDATE runtime_binding_input SET fault_reason = CAST(x'ff' AS TEXT) WHERE binding = ID AND ordinal = 1".into(),
        "DELETE FROM runtime_binding_input WHERE binding = ID AND ordinal = 2".into(),
        "DELETE FROM runtime_binding_input WHERE binding = ID".into(),
        "UPDATE runtime_binding_input SET ordinal = 3 WHERE binding = ID AND ordinal = 2".into(),
        "UPDATE runtime_binding_input SET binding = ID, ordinal = 3 WHERE binding <> ID".into(),
        "UPDATE runtime_binding SET program_key = zeroblob(32) WHERE id = ID".into(),
        "UPDATE runtime_binding SET program_key = zeroblob(3) WHERE id = ID".into(),
        "UPDATE runtime_binding SET digest = zeroblob(32) WHERE id = ID".into(),
        "UPDATE runtime_binding SET digest = zeroblob(300) WHERE id = ID".into(),
        "UPDATE runtime_binding SET saved_utc_us = saved_utc_us + 1 WHERE id = ID".into(),
    ];
    // Every column of an input that may be empty is emptied, and every one is given what another kind of value has.
    for column in [
        "input",
        "point",
        "unit",
        "scale",
        "device_fault",
        "fault_reason",
        "fault_approved_by",
        "fault_approved_by_name",
        "out_of_service",
        "chosen_by",
        "chosen_by_name",
    ] {
        let set = text.replace("COLUMN", column);
        cases.push(format!(
            "UPDATE runtime_binding_input SET {column} = {set} WHERE binding = ID AND ordinal = 1"
        ));
    }
    for (column, value) in [
        ("max_age_ns", "NULL"),
        ("max_age_ns", "-1"),
        ("range_low", "NULL"),
        ("range_high", "9e999"),
        ("fault_approved_by_file", "zeroblob(32)"),
        ("chosen_by_file", "zeroblob(32)"),
        ("unit", "NULL"),
    ] {
        cases.push(format!(
            "UPDATE runtime_binding_input SET {column} = {value} WHERE binding = ID AND ordinal = 1"
        ));
    }
    for (column, value) in [
        ("equipment", "'x'"),
        ("saved_by", "'x'"),
        ("saved_by_name", "'x'"),
        ("saved_by_file", "zeroblob(32)"),
    ] {
        cases.push(format!(
            "UPDATE runtime_binding SET {column} = {value} WHERE id = ID"
        ));
    }
    let binding = id::<kelva_base::id::kind::Binding>(2).to_string();
    for does in cases {
        let mut node = after(&does.replace("ID", &format!("'{binding}'")));
        assert_eq!(node.binding(2), Err(altered(2)), "{does}");
        assert_eq!(node.newest(), Err(altered(2)), "{does}");
        assert!(altered(2).to_string().contains(&binding));
    }
}

#[test]
fn a_binding_whose_program_is_gone_or_altered_is_an_error_with_the_key() {
    let gone = Unreadable::Gone(Record::Revision(MADE.key()));
    let not_the_same = Unreadable::Altered(Record::Revision(MADE.key()));
    for (does, why) in [
        ("DELETE FROM runtime_program_revision", gone),
        (
            "UPDATE runtime_program_revision SET cxf = x''",
            not_the_same,
        ),
    ] {
        let mut node = after(does);
        assert_eq!(node.binding(3), Err(why.clone()));
        assert_eq!(node.newest(), Err(why.clone()));
        assert!(why.to_string().contains(&MADE.key().to_string()));
    }
}

/// An older one in its place would be a wrong answer: the start would save a binding that nobody has changed.
#[test]
fn a_newest_binding_that_is_gone_is_noticed_and_no_older_one_stands_in_for_it() {
    let newest = Record::NewestBinding;
    let binding = id::<kelva_base::id::kind::Binding>(2);
    for (does, why) in [
        (
            format!("DELETE FROM runtime_binding WHERE id = '{binding}'"),
            Unreadable::Gone(newest.clone()),
        ),
        (
            "DELETE FROM runtime_binding".into(),
            Unreadable::Gone(newest.clone()),
        ),
        (
            "UPDATE sqlite_sequence SET seq = 7 WHERE name = 'runtime_binding'".into(),
            Unreadable::Gone(newest.clone()),
        ),
        (
            "UPDATE sqlite_sequence SET seq = 1 WHERE name = 'runtime_binding'".into(),
            Unreadable::Altered(newest.clone()),
        ),
        (
            "DELETE FROM sqlite_sequence WHERE name = 'runtime_binding'".into(),
            Unreadable::Altered(newest.clone()),
        ),
        (
            "UPDATE sqlite_sequence SET seq = -1 WHERE name = 'runtime_binding'".into(),
            Unreadable::Altered(newest.clone()),
        ),
        (
            "UPDATE sqlite_sequence SET seq = 'many' WHERE name = 'runtime_binding'".into(),
            Unreadable::Altered(newest),
        ),
        // The older one with the number of the newest.
        (
            format!(
                "DELETE FROM runtime_binding WHERE id = '{binding}'; UPDATE runtime_binding SET number = 2"
            ),
            altered(3),
        ),
        // Its id is no id.
        (
            format!("UPDATE runtime_binding SET id = 'x' WHERE id = '{binding}'"),
            Unreadable::Altered(Record::NewestBinding),
        ),
    ] {
        let mut node = after(&does);
        assert_eq!(node.newest(), Err(why), "{does}");
    }
    // Its number is the last that there can be.
    let last = format!(
        "UPDATE sqlite_sequence SET seq = {0}; UPDATE runtime_binding SET number = {0} WHERE number = 2",
        i64::MAX
    );
    let mut node = after(&last);
    let refused = node.saves(&content(), &node_file(b"a node file"), 4);
    let why = Unreadable::Altered(Record::NewestBinding);
    assert_eq!(refused, Err(Refused::Unreadable(why)));
}
