//! That whoever reads a binding learns when it is not the one that was saved.

use rusqlite::types::Value as Sql;

use super::*;
use crate::record::binding::{BINDINGS, INPUTS, digest, inputs_of};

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

impl Node {
    /// Every row of a binding or an input but those of the binding with this id.
    fn all_but(&mut self, number: u8) -> [Vec<Vec<Sql>>; 2] {
        let id = &binding_id(number);
        let rows = self.read(|moment| {
            let heads = BINDINGS.rows(moment, "WHERE id <> ? ORDER BY number", [id], 9)?;
            let of_inputs = "WHERE binding <> ? ORDER BY binding, ordinal";
            Ok([heads, INPUTS.rows(moment, of_inputs, [id], 9)?])
        });
        rows.unwrap()
    }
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
        "point_unit",
        "point_scale",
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
        ("point_unit", "NULL"),
        ("point_scale", "NULL"),
        ("unit", "NULL"),
        // Another one that converts as well.
        ("point_unit", "'K'"),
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
    let binding = binding_id(2);
    for does in cases {
        let mut node = after(&does.replace("ID", &format!("'{binding}'")));
        assert_eq!(node.binding(2), Err(altered(2)), "{does}");
        assert_eq!(node.newest(), Err(altered(2)), "{does}");
        assert!(altered(2).to_string().contains(&binding));
    }
}

#[test]
fn a_binding_whose_program_is_gone_or_altered_is_an_error_with_the_key_and_one_of_another_program_is_new()
 {
    let other = MADE.with(|it| it.cxf = b"{}");
    let of_other = BindingContent::new(other.key(), equipment(), [plain("uSta", 1)]).unwrap();
    let record = || Record::Revision(MADE.key());
    let set_empty = "UPDATE runtime_program_revision SET cxf = x''";
    for (does, why) in [
        (
            "DELETE FROM runtime_program_revision",
            Unreadable::Gone(record()),
        ),
        (set_empty, Unreadable::Altered(record())),
    ] {
        let mut node = after(does);
        assert_eq!(node.binding(3), Err(why.clone()));
        assert!(why.to_string().contains(&MADE.key().to_string()));
        // The binding itself is whole, so what it says can be compared.
        assert_eq!(node.newest().unwrap().unwrap().content, content());
        node.takes_in(other, 2).unwrap();
        let file = node_file(b"a node file");
        assert_eq!(node.saves(&of_other, &file, 1), Ok(saved(1)));
        let (_, body) = node.entries().pop().unwrap();
        assert_eq!(body["previous_unreadable"], false);
    }
}

/// An older one in its place would be a wrong answer: the start would save a binding that nobody has changed.
#[test]
fn a_newest_binding_that_is_gone_is_noticed_and_no_older_one_stands_in_for_it() {
    let newest = Record::NewestBinding;
    let binding = binding_id(2);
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
        let node = after(&does);
        assert_eq!(node.newest(), Err(why), "{does}");
    }
}

/// What a start does after somebody did this to the file, and the start after that one.
#[test]
fn a_damaged_binding_is_replaced_once_and_stays_as_it_is_and_the_next_start_finds_nothing_new() {
    let [newest, first] = [2, 3].map(binding_id);
    let counted =
        |to: &str| format!("UPDATE sqlite_sequence SET seq = {to} WHERE name = 'runtime_binding'");
    let of_input = |does: &str| format!("{does} WHERE binding = '{newest}' AND ordinal = 1");
    let of_head = |does: &str| format!("{does} WHERE id = '{newest}'");
    let delete = "DELETE FROM runtime_binding";
    let no_count = "DELETE FROM sqlite_sequence WHERE name = 'runtime_binding'";
    let (kept, replaced, other) = (None, Some(true), Some(false));
    for (does, is_replaced) in [
        ("SELECT 1".to_owned(), kept),
        (
            of_head("UPDATE runtime_binding SET equipment = 'eq_x'"),
            replaced,
        ),
        (
            of_input("UPDATE runtime_binding_input SET range_low = 1.0"),
            replaced,
        ),
        (of_input("DELETE FROM runtime_binding_input"), replaced),
        (
            format!("{delete}_input WHERE binding = '{newest}'"),
            replaced,
        ),
        (of_head(delete), replaced),
        (format!("{delete}_input; {}", of_head(delete)), replaced),
        (delete.to_owned(), replaced),
        (of_head("UPDATE runtime_binding SET id = 'x'"), replaced),
        (
            "UPDATE runtime_binding SET number = 9 WHERE number = 2".into(),
            replaced,
        ),
        (
            "UPDATE runtime_binding SET number = -number".into(),
            replaced,
        ),
        (
            of_head("UPDATE runtime_binding SET program_key = zeroblob(32)"),
            replaced,
        ),
        (counted("7"), replaced),
        (counted("1"), replaced),
        (counted("0"), replaced),
        (counted("-1"), replaced),
        (counted("'many'"), replaced),
        (counted("NULL"), replaced),
        (counted("9223372036854775807"), replaced),
        (counted("9223372036854775806"), replaced),
        (no_count.to_owned(), replaced),
        (
            format!("{delete} WHERE id = '{first}'; {no_count}"),
            replaced,
        ),
        // Nobody can tell that the older one is not the newest.
        (format!("{}; {}", of_head(delete), counted("1")), other),
        // An older one is read by nobody.
        (
            format!("UPDATE runtime_binding SET equipment = 'eq_x' WHERE id = '{first}'"),
            kept,
        ),
        (format!("{delete} WHERE id = '{first}'"), kept),
    ] {
        let mut node = after(&does);
        let before = node.all_but(8);
        let number = [2, 8][usize::from(is_replaced.is_some())];
        let is_new = is_replaced.is_some();
        let expected = InForce {
            id: id(number),
            is_new,
        };
        // Another edit of the file, which says the same of the rule.
        for (fresh, is_new) in [(8, is_new), (9, false)] {
            let file = node_file(&[fresh]);
            let done = node.saves(&content(), &file, fresh);
            assert_eq!(done, Ok(InForce { is_new, ..expected }), "{does}");
            node = node.restarted();
        }
        assert_eq!(node.newest().unwrap().unwrap().content, content());
        assert_eq!(node.all_but(8), before, "{does}");
        if is_replaced == Some(true) {
            // The number of one that is gone is not given again.
            let which = "WHERE id = ? AND number > 2";
            let new = node.read(|moment| Ok(BINDINGS.rows(moment, which, [binding_id(8)], 1)?));
            assert_eq!(new.unwrap().len(), 1, "{does}");
        }
        let entries = node.entries().split_off(3);
        let said = entries
            .iter()
            .map(|(_, body)| body["previous_unreadable"].as_bool().unwrap());
        assert_eq!(
            said.collect::<Vec<_>>(),
            Vec::from_iter(is_replaced),
            "{does}"
        );
        // There is room for many more.
        for fresh in [10, 11] {
            let next = content_of([plain("uSta", fresh)]);
            let file = node_file(b"a node file");
            assert_eq!(node.saves(&next, &file, fresh), Ok(saved(fresh)), "{does}");
            assert_eq!(node.newest().unwrap().unwrap().content, next, "{does}");
        }
    }
}

#[test]
fn a_binding_with_the_highest_number_of_all_leaves_no_room_for_another_one() {
    let highest = i64::MAX;
    let mut node = after(&format!(
        "UPDATE runtime_binding SET number = {highest} WHERE number = 2"
    ));
    let refused = node.saves(&content(), &node_file(b"a node file"), 4);
    assert_eq!(refused, Err(Refused::NoNumberLeft));
}

/// The first number of all is 1.
#[test]
fn a_binding_is_saved_where_none_is_left_and_the_count_is_no_number_of_one() {
    for count in ["-1", "'many'"] {
        let mut node = after(&format!(
            "DELETE FROM runtime_binding; \
             UPDATE sqlite_sequence SET seq = {count} WHERE name = 'runtime_binding'"
        ));
        let file = node_file(b"a node file");
        assert_eq!(node.saves(&content(), &file, 4), Ok(saved(4)), "{count}");
        let kept = InForce {
            is_new: false,
            ..saved(4)
        };
        assert_eq!(node.restarted().saves(&content(), &file, 5), Ok(kept));
    }
}

/// The disk may fail once and not again. The start goes on then, and saves the binding that it cannot compare.
#[test]
fn a_binding_is_saved_when_only_the_first_step_could_not_read_the_number() {
    let mut node = after("PRAGMA wal_checkpoint(TRUNCATE)");
    let damaged = Folder::new();
    fs::copy(node.folder.file(), damaged.file()).unwrap();
    damaged.damages("sqlite_sequence");
    let newest = Newest::read(&open_to_read(&damaged.file(), "runtime", &SHAPES).unwrap());
    assert!(matches!(
        newest.found(),
        Found::Unreadable(Unreadable::Store(_))
    ));
    let done = node.saves_after(newest, &content(), &node_file(b"a node file"), 4);
    assert_eq!(done, Ok(saved(4)));
}

/// Whoever starts the node leaves the rule out when its program cannot be read, and refuses the start for the rest.
#[test]
fn only_a_page_of_the_program_that_nobody_can_read_makes_the_new_binding_unreadable() {
    for (damaged, is_of_the_program) in [
        ("runtime_program", true),
        ("runtime_program_revision", true),
        ("runtime_binding_by_id", false),
    ] {
        let mut node = after("SELECT 1");
        let before = node.all_but(8);
        node.folder.damages(damaged);
        let mut node = node.restarted();
        let other = content_of([plain("uSta", 4)]);
        let refused = node.saves(&other, &node_file(b"a node file"), 8);
        let is_expected = match &refused {
            Err(Refused::Unreadable(Unreadable::Store(_))) => is_of_the_program,
            Err(Refused::Store(_)) => !is_of_the_program,
            _ => false,
        };
        assert!(is_expected, "{damaged}: {refused:?}");
        assert_eq!(node.all_but(9), before, "{damaged}");
    }
}

/// No binding counts of which the journal does not say who saved it.
#[test]
fn a_binding_whose_entry_the_journal_does_not_take_is_not_saved() {
    let mut node = after("SELECT 1");
    let before = node.all_but(8);
    node.folder.damages("base_journal");
    let mut node = node.restarted();
    let other = content_of([plain("uSta", 4)]);
    let refused = node.saves(&other, &node_file(b"a node file"), 8);
    assert!(matches!(refused, Err(Refused::Journal(_))), "{refused:?}");
    assert_eq!(node.all_but(9), before);
    assert_eq!(node.newest().unwrap().unwrap().content, content());
}

/// A change could store nothing more after it has met such a page, so the reading comes before it.
#[test]
fn a_binding_on_a_page_that_nobody_can_read_is_replaced_too() {
    let mut node = Node::with_a_program();
    let many = (0..MAX_INPUTS).map(|number| plain(&format!("u{number}"), 1));
    let (many, file) = (content_of(many), node_file(b"a node file"));
    node.saves(&many, &file, 1).unwrap();
    // One with the first inputs. Those of a later id go to the last.
    let leaf =
        "SELECT pageno FROM dbstat WHERE name = ? AND pagetype = 'leaf' ORDER BY path LIMIT 1";
    node.folder.damages_page(leaf, "runtime_binding_input");
    let mut node = node.restarted();
    let store = |found: Result<_, _>| matches!(found, Err(Unreadable::Store(_)));
    assert!(store(node.newest()));
    assert_eq!(node.saves(&many, &file, 2), Ok(saved(2)));
    let mut node = node.restarted();
    let newest = node.newest().unwrap().unwrap();
    assert_eq!((newest.id, newest.content), (id(2), many));
    assert!(store(node.binding(1)));
    let (_, body) = node.entries().pop().unwrap();
    assert_eq!(body["previous_unreadable"], true);

    // Without a page that takes it there is no new one either, and no error that is about a record.
    node.folder.damages("runtime_binding");
    let mut node = node.restarted();
    assert!(store(node.newest()));
    let refused = node.saves(&content(), &file, 3);
    assert!(matches!(refused, Err(Refused::Store(_))), "{refused:?}");
}

/// Somebody can add as many as they like, and they are not all in memory at once.
#[test]
fn no_more_inputs_of_a_binding_are_read_than_there_can_be() {
    let columns = "input, point, device_fault, out_of_service, chosen_by_file";
    let mut node = after(&format!(
        "WITH RECURSIVE more (number) AS (SELECT 3 UNION ALL SELECT number + 1 FROM more LIMIT 1000) \
         INSERT INTO runtime_binding_input (binding, ordinal, {columns}) \
         SELECT binding, number, {columns} FROM runtime_binding_input, more WHERE input = 'uSta'"
    ));
    let read = node.read(|moment| Ok(inputs_of(moment, binding_id(2).into())?.len()));
    assert_eq!(read, Ok(MAX_INPUTS + 1));
    assert_eq!(node.newest(), Err(altered(2)));
}

/// The same as [`after`], and then somebody has worked the digest of the newest binding out again.
fn after_with_its_digest(does: &str) -> Node {
    let (id, mut node) = (binding_id(2), after(does));
    let digest = node.read(|moment| {
        let mut head = BINDINGS.rows(moment, "WHERE id = ?", [&id], 1)?.remove(0);
        head.pop();
        let mut inputs = inputs_of(moment, id.clone().into())?;
        for input in &mut inputs {
            input.remove(0);
        }
        Ok(digest(&head, &inputs))
    });
    let digest = digest.unwrap();
    node.folder.by_hand(&format!(
        "UPDATE runtime_binding SET digest = x'{digest}' WHERE id = '{id}'"
    ));
    node.restarted()
}

/// Such a row is never read as one without units or without a range. The start goes on with a new binding.
#[test]
fn a_part_of_a_unit_or_a_range_and_a_pair_without_a_conversion_are_altered_though_the_digest_is_right()
 {
    let with_units =
        "point_unit = 'DEG_F', point_scale = 'difference', unit = 'K', scale = 'difference'";
    for (input, sets, is_whole) in [
        ("TSup", "max_age_ns = 2", true),
        ("uSta", with_units, true),
        // One unit alone.
        ("TSup", "point_unit = NULL, point_scale = NULL", false),
        ("TSup", "unit = NULL, scale = NULL", false),
        // A half of one, and of both at once.
        ("TSup", "point_unit = NULL", false),
        ("TSup", "point_scale = NULL", false),
        ("TSup", "unit = NULL", false),
        ("TSup", "scale = NULL", false),
        ("TSup", "point_unit = NULL, unit = NULL", false),
        ("TSup", "point_scale = NULL, scale = NULL", false),
        ("TSup", "point_unit = NULL, scale = NULL", false),
        ("TSup", "point_scale = NULL, unit = NULL", false),
        ("uSta", "point_unit = 'K', unit = 'K'", false),
        // No such unit or scale, no such pair, and a reading beside a difference.
        ("TSup", "point_unit = 'x'", false),
        ("TSup", "point_scale = 'x', scale = 'x'", false),
        ("TSup", "point_unit = 'PPM'", false),
        ("TSup", "point_scale = 'absolute'", false),
        ("TSup", "point_unit = unit, point_scale = 'absolute'", false),
        // A half of a range.
        ("TSup", "range_low = NULL", false),
        ("TSup", "range_high = NULL", false),
        ("uSta", "range_low = 1.0", false),
    ] {
        let mut node = after_with_its_digest(&format!(
            "UPDATE runtime_binding_input SET {sets} WHERE binding = '{}' AND input = '{input}'",
            binding_id(2)
        ));
        assert_eq!(node.newest().is_ok(), is_whole, "{sets}");
        if is_whole {
            continue;
        }
        assert_eq!(node.newest(), Err(altered(2)), "{sets}");
        assert_eq!(node.binding(2), Err(altered(2)), "{sets}");
        let (before, file) = (node.all_but(8), node_file(b"a node file"));
        assert_eq!(node.saves(&content(), &file, 8), Ok(saved(8)), "{sets}");
        let (_, body) = node.entries().pop().unwrap();
        assert_eq!(body["previous_unreadable"], true);
        let node = &mut node.restarted();
        assert_eq!(node.newest().unwrap().unwrap().content, content());
        assert_eq!(node.all_but(8), before, "{sets}");
    }
}

/// So whoever works the digest out again gets no pass in that nobody could have saved.
#[test]
fn a_pass_without_a_real_reason_is_no_binding_even_when_the_digest_is_right() {
    for (other, is_whole) in [("It judges the sensors", true), ("-", false)] {
        let mut node = after_with_its_digest(&format!(
            "UPDATE runtime_binding_input SET fault_reason = '{other}' WHERE fault_reason IS NOT NULL"
        ));
        assert_eq!(node.binding(2).is_ok(), is_whole, "{other}");
        assert_eq!(node.newest().is_ok(), is_whole, "{other}");
    }
}
