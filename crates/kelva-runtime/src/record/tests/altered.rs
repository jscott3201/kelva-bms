//! That whoever reads a program learns when it is not the one that was stored.

use rusqlite::types::Value as Sql;

use super::program::{ENGINES, FILES, MAX_ENGINES, PROGRAMS};
use super::*;

/// What is found of the rule that was taken in: each record by itself.
fn found(node: &mut Node) -> [Result<bool, Unreadable>; 6] {
    let key = MADE.key();
    let (card, vectors) = (Digest::of(MADE.card), Digest::of(MADE.vectors));
    [
        node.read(|moment| Ok(program(moment, id(1))?.is_some())),
        node.read(|moment| Ok(program_of(moment, MADE.bundle_id)?.is_some())),
        node.read(|moment| Ok(revision(moment, key)?.is_some())),
        node.read(|moment| Ok(!identities(moment, key)?.is_empty())),
        node.read(|moment| Ok(file(moment, key, FileKind::Card, card)?.is_some())),
        node.read(|moment| Ok(file(moment, key, FileKind::Vectors, vectors)?.is_some())),
    ]
}

#[test]
fn whatever_is_altered_in_a_row_is_an_error_that_names_the_record() {
    let key = MADE.key();
    let by_id = Record::Program(id(1));
    let of_bundle = Record::ProgramOf(MADE.bundle_id.to_owned());
    let (source, content_id, a_file) = (
        Record::Revision(key),
        Record::ContentId(key),
        Record::File(key),
    );
    // What is set, and what is found of each record then: the error that names it, or whether it is there.
    let altered = |record: &Record| Err(Unreadable::Altered(record.clone()));
    let gone = || Err(Unreadable::Gone(Record::Program(id(1))));
    let (yes, no) = (|| Ok(true), || Ok(false));
    let a_program = || {
        let (one, other) = (altered(&by_id), altered(&of_bundle));
        [one.clone(), other, one, yes(), yes(), yes()]
    };
    let a_source = || [yes(), yes(), altered(&source), yes(), yes(), yes()];
    let an_engine = || [yes(), yes(), yes(), altered(&content_id), yes(), yes()];
    let a_card = || [yes(), yes(), yes(), yes(), altered(&a_file), yes()];
    let (other, card, long) = (program_id(2), Digest::of(MADE.card), MAX_FILE + 1);
    let no_bundle = || [altered(&by_id), no(), altered(&by_id), yes(), yes(), yes()];
    let other_id = || [no(), altered(&of_bundle), gone(), yes(), yes(), yes()];
    let no_program = || [no(), no(), gone(), yes(), yes(), yes()];
    let other_file = || [yes(), yes(), yes(), yes(), altered(&a_file), no()];
    for (table, set, expected) in [
        ("", "name = 'TST-0002'", a_program()),
        ("", "kind = 'sequence'", a_program()),
        ("", "name = CAST(x'ff' AS TEXT)", a_program()),
        ("", "row_digest = zeroblob(32)", a_program()),
        ("", "row_digest = zeroblob(3)", a_program()),
        ("", "bundle_id = NULL", no_bundle()),
        ("", &format!("id = '{other}'"), other_id()),
        ("", "id = id; DELETE FROM runtime_program", no_program()),
        // One byte, with a source that is as long as the right one.
        (
            "_revision",
            "cxf = CAST(replace(cxf, 'source', 'sourcf') AS BLOB)",
            a_source(),
        ),
        ("_revision", "cxf = x''", a_source()),
        ("_revision", &format!("cxf = zeroblob({long})"), a_source()),
        ("_revision", &format!("program = '{other}'"), a_source()),
        ("_revision", "taken_in_utc_us = 1", a_source()),
        ("_revision", "row_digest = zeroblob(32)", a_source()),
        ("_engine", "content_id = 'b'", an_engine()),
        ("_engine", "row_digest = zeroblob(32)", an_engine()),
        (
            "_file",
            "content = CAST(replace(content, '3', '4') AS BLOB) WHERE kind = 'card'",
            a_card(),
        ),
        (
            "_file",
            "row_digest = zeroblob(32) WHERE kind = 'card'",
            a_card(),
        ),
        (
            "_file",
            &format!("content = zeroblob({long}) WHERE kind = 'card'"),
            a_card(),
        ),
        // The digest of the row holds only for the file that it was.
        (
            "_file",
            &format!(
                "digest = x'{card}' WHERE kind = 'vectors'; DELETE FROM runtime_program_file WHERE kind = 'card'; UPDATE runtime_program_file SET kind = 'card'"
            ),
            other_file(),
        ),
    ] {
        let does = format!("UPDATE runtime_program{table} SET {set}");
        let mut node = Node::with_a_program();
        assert_eq!(found(&mut node), [(); 6].map(|()| Ok(true)));
        node.folder.by_hand(&does);
        let mut node = node.restarted();
        assert_eq!(found(&mut node), expected, "{does}");
        // Nothing is taken in beside a record that is not as it was, and nothing is repaired.
        let first = expected.into_iter().find_map(Result::err).unwrap();
        let rows = node.rows();
        let refused = node.takes_in(MADE, 2);
        assert!(
            matches!(refused, Err(Refused::Unreadable(_))),
            "{does}: {refused:?}"
        );
        assert_eq!((node.rows(), node.entries().len()), (rows, 1), "{does}");
        let text = first.to_string();
        let named = [program_id(1), MADE.bundle_id.to_owned(), key.to_string()];
        assert!(named.iter().any(|name| text.contains(name)), "{text}");
    }
}

/// Its digest is wrong too, but then it would be in memory already.
#[test]
fn a_value_that_is_longer_than_the_node_writes_one_is_not_even_read() {
    let mut node = Node::with_a_program();
    let long = format!("content = zeroblob({})", MAX_FILE + 1);
    let does = format!("UPDATE runtime_program_file SET {long} WHERE kind = 'card'");
    node.folder.by_hand(&does);
    let rows = node.read(|moment| Ok(FILES.rows(moment, "ORDER BY kind", [], 3)?));
    let content = rows.unwrap().into_iter().map(|row| row.last().cloned());
    let expected = [&b""[..], MADE.vectors].map(|bytes| Some(Sql::Blob(bytes.to_vec())));
    assert_eq!(content.collect::<Vec<_>>(), expected);
}

/// Takes the entry of the program out of the index of the bundles, as a damaged disk can.
fn lose_the_entry_of_the_bundle(node: Node) -> Node {
    let index = |end: &str| {
        let sql = "CREATE UNIQUE INDEX runtime_program_by_bundle ON runtime_program (bundle_id)";
        format!(
            "PRAGMA writable_schema = ON; UPDATE sqlite_schema SET sql = '{sql}{end}' \
             WHERE name = 'runtime_program_by_bundle';"
        )
    };
    // Each needs a connection that has read the text of the one before.
    node.folder.by_hand(&index(" WHERE bundle_id IS NULL"));
    node.folder.by_hand("REINDEX runtime_program_by_bundle");
    node.folder.by_hand(&index(""));
    node.restarted()
}

#[test]
fn a_new_source_makes_no_second_program_for_a_bundle_whose_first_one_nobody_finds() {
    let changed = MADE.with(|it| it.cxf = b"{}");
    let of_bundle = || Record::ProgramOf(MADE.bundle_id.to_owned());
    let (by_id, some) = (Record::Program(id(1)), Record::SomeProgram);
    let (altered, gone) = (Unreadable::Altered, Unreadable::Gone);
    let refuses = |mut node: Node, why: Unreadable, does: &str| {
        let rows = node.rows();
        let refused = Err(Refused::Unreadable(why));
        assert_eq!(node.takes_in(changed, 2), refused, "{does}");
        assert_eq!((node.rows(), node.entries().len()), (rows, 1), "{does}");
    };
    for (set, why) in [
        ("name = 'b'", altered(of_bundle())),
        ("bundle_id = NULL", altered(by_id.clone())),
        ("bundle_id = 'TST-0009'", altered(by_id.clone())),
        ("bundle_id = NULL, id = 'x'", altered(some.clone())),
        ("id = id; DELETE FROM runtime_program", gone(by_id)),
        (
            "id = 'x'; DELETE FROM runtime_program; UPDATE runtime_program_revision SET program = 'x'",
            gone(some),
        ),
    ] {
        let node = Node::with_a_program();
        node.folder
            .by_hand(&format!("UPDATE runtime_program SET {set}"));
        refuses(node.restarted(), why, set);
    }

    let mut lost = lose_the_entry_of_the_bundle(Node::with_a_program());
    let found = lost.read(|moment| program_of(moment, MADE.bundle_id));
    assert_eq!(found, Ok(None));
    // The same source is there, and its program with it.
    assert_eq!(lost.takes_in(MADE, 2), Ok(id(1)));
    refuses(lost, altered(of_bundle()), "the index has lost it");
}

#[test]
fn a_source_that_is_gone_goes_in_again_under_the_same_name() {
    let mut node = Node::with_a_program();
    node.folder.by_hand("DELETE FROM runtime_program_revision");
    assert_eq!(node.takes_in(MADE, 2), Ok(id(1)));
    assert_eq!((node.rows(), node.entries().len()), ([1, 1, 1, 2], 2));
}

#[test]
fn a_damaged_row_of_another_version_of_the_engine_keeps_no_rule_out() {
    let later = MADE.with(|it| it.engine_version = "0.14.0");
    let altered = Err(Unreadable::Altered(Record::ContentId(MADE.key())));
    for (does, taken_in) in [
        ("content_id = 'b'", later),
        ("row_digest = zeroblob(32)", later),
        ("engine_version = '0.14.0'", MADE),
        // The same letters in the same order.
        (
            "engine_version = '0.13.0a', content_id = '-content-id'",
            MADE,
        ),
    ] {
        let mut node = Node::with_a_program();
        let does = format!("UPDATE runtime_program_engine SET {does}");
        node.folder.by_hand(&does);
        assert_eq!(node.takes_in(taken_in, 2), Ok(id(1)), "{does}");
        assert_eq!(node.rows(), [1, 1, 2, 2]);
        let found = node.read(|moment| identities(moment, MADE.key()));
        assert_eq!(found, altered, "{does}");
    }
}

#[test]
fn no_more_content_ids_of_a_revision_are_read_than_there_can_be() {
    let mut node = Node::new();
    let versions = (0..=MAX_ENGINES).map(|number| format!("0.{number}.0"));
    let versions: Vec<_> = versions.collect();
    let takes_in = |node: &mut Node, engine_version| {
        let made = MADE.with(|it| it.engine_version = engine_version);
        node.takes_in(made, 1).unwrap();
        let found = node.read(|moment| identities(moment, MADE.key()));
        found.map(|found| found.len())
    };
    for (count, version) in (1..=MAX_ENGINES).zip(&versions) {
        assert_eq!(takes_in(&mut node, version), Ok(count));
    }
    let one_more = takes_in(&mut node, &versions[MAX_ENGINES]);
    let altered = Unreadable::Altered(Record::ContentId(MADE.key()));
    assert_eq!(one_more, Err(altered));
}

#[test]
fn the_digest_of_a_row_says_where_each_value_ends_and_of_what_kind_it_is() {
    let text = |text: &str| Sql::Text(text.to_owned());
    let blob = |text: &str| Sql::Blob(text.as_bytes().to_vec());
    for (one, other) in [
        ([text("a"), text("bc")], [text("ab"), text("c")]),
        // The byte between them is the one that the digest has for a text.
        ([text("a"), text("b\u{4}c")], [text("a\u{4}b"), text("c")]),
        ([text("a"), text("")], [text("a"), Sql::Null]),
        ([text("a"), blob("")], [text("a"), Sql::Null]),
        ([text("a"), text("b")], [text("a"), blob("b")]),
        (
            [Sql::Integer(1), text("b")],
            [Sql::Real(f64::from_bits(1)), text("b")],
        ),
    ] {
        assert_ne!(ENGINES.digest(&one), ENGINES.digest(&other), "{one:?}");
        assert_ne!(ENGINES.digest(&one), PROGRAMS.digest(&one));
    }
}

/// Also for whoever writes into the file with another program, as long as the rules of the tables hold.
#[test]
fn the_tables_take_no_bundle_no_source_and_no_file_a_second_time() {
    let node = Node::with_a_program();
    let other = Connection::open(node.folder.file()).unwrap();
    let is_taken = |insert: &str| other.execute(&format!("INSERT INTO {insert}"), []).is_ok();
    let program = "runtime_program SELECT 'x', kind, name, BUNDLE, row_digest FROM runtime_program";
    assert!(!is_taken(&program.replace("BUNDLE", "bundle_id")));
    assert!(is_taken(&program.replace("BUNDLE", "'TST-0002'")));
    assert!(!is_taken(&program.replace("BUNDLE", "'TST-0003'")));
    for table in [
        "runtime_program_revision",
        "runtime_program_engine",
        "runtime_program_file",
    ] {
        assert!(
            !is_taken(&format!("{table} SELECT * FROM {table}")),
            "{table}"
        );
    }
}
