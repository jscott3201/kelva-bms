//! That whoever reads a program learns when it is not the one that was stored.

use rusqlite::types::Value as Sql;

use super::program::FILES;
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
    let too_long = MAX_FILE + 1;
    let digest = |bytes: &[u8]| Digest::of(bytes).to_string();
    let other_id = program_id(2);
    for (does, expected) in [
        ("UPDATE runtime_program SET name = 'TST-0002'".into(), a_program()),
        ("UPDATE runtime_program SET kind = 'sequence'".into(), a_program()),
        ("UPDATE runtime_program SET name = CAST(x'ff' AS TEXT)".into(), a_program()),
        ("UPDATE runtime_program SET row_digest = zeroblob(32)".into(), a_program()),
        ("UPDATE runtime_program SET row_digest = zeroblob(3)".into(), a_program()),
        (
            "UPDATE runtime_program SET bundle_id = NULL".into(),
            [altered(&by_id), no(), altered(&by_id), yes(), yes(), yes()],
        ),
        // Its id is one that nobody asks for.
        (
            format!("UPDATE runtime_program SET id = '{other_id}'"),
            [no(), altered(&of_bundle), gone(), yes(), yes(), yes()],
        ),
        (
            "DELETE FROM runtime_program".into(),
            [no(), no(), gone(), yes(), yes(), yes()],
        ),
        // One byte, with a source that is as long as the right one.
        (
            "UPDATE runtime_program_revision SET cxf = CAST(replace(cxf, 'source', 'sourcf') AS BLOB)".into(),
            a_source(),
        ),
        ("UPDATE runtime_program_revision SET cxf = x''".into(), a_source()),
        (
            format!("UPDATE runtime_program_revision SET cxf = zeroblob({too_long})"),
            a_source(),
        ),
        (
            format!("UPDATE runtime_program_revision SET program = '{other_id}'"),
            a_source(),
        ),
        (
            "UPDATE runtime_program_revision SET taken_in_utc_us = taken_in_utc_us + 1".into(),
            a_source(),
        ),
        (
            "UPDATE runtime_program_revision SET row_digest = zeroblob(32)".into(),
            a_source(),
        ),
        ("UPDATE runtime_program_engine SET content_id = 'b'".into(), an_engine()),
        ("UPDATE runtime_program_engine SET engine_version = '0.14.0'".into(), an_engine()),
        ("UPDATE runtime_program_engine SET row_digest = zeroblob(32)".into(), an_engine()),
        (
            "UPDATE runtime_program_file SET content = CAST(replace(content, '3', '4') AS BLOB) \
             WHERE kind = 'card'"
                .into(),
            a_card(),
        ),
        // The digest of the row holds only for the file that it was.
        (
            format!(
                "UPDATE runtime_program_file SET digest = x'{}' WHERE kind = 'vectors'; \
                 DELETE FROM runtime_program_file WHERE kind = 'card'; \
                 UPDATE runtime_program_file SET kind = 'card'",
                digest(MADE.card)
            ),
            [yes(), yes(), yes(), yes(), altered(&a_file), no()],
        ),
        (
            "UPDATE runtime_program_file SET row_digest = zeroblob(32) WHERE kind = 'card'".into(),
            a_card(),
        ),
        (
            format!("UPDATE runtime_program_file SET content = zeroblob({too_long}) WHERE kind = 'card'"),
            a_card(),
        ),
    ] {
        let does: String = does;
        let mut node = Node::new();
        node.takes_in(MADE, 1).unwrap();
        assert_eq!(found(&mut node), [(); 6].map(|()| Ok(true)));
        node.folder.by_hand(&does);
        let mut node = node.restarted();
        assert_eq!(found(&mut node), expected, "{does}");
        // Nothing is taken in beside a record that is not as it was, and nothing is repaired.
        let first = expected.into_iter().find_map(Result::err).unwrap();
        let rows = node.rows();
        let refused = node.takes_in(MADE, 2);
        assert!(matches!(refused, Err(Refused::Unreadable(_))), "{does}: {refused:?}");
        assert_eq!((node.rows(), node.entries().len()), (rows, 1), "{does}");
        let text = first.to_string();
        let named = [
            program_id(1),
            MADE.bundle_id.to_owned(),
            key.to_string(),
        ];
        assert!(named.iter().any(|name| text.contains(name)), "{text}");
    }
}

/// Its digest is wrong too, but then it would be in memory already.
#[test]
fn a_value_that_is_longer_than_the_node_writes_one_is_not_even_read() {
    let mut node = Node::new();
    node.takes_in(MADE, 1).unwrap();
    let long = format!("content = zeroblob({})", MAX_FILE + 1);
    let does = format!("UPDATE runtime_program_file SET {long} WHERE kind = 'card'");
    node.folder.by_hand(&does);
    let rows = node.read(|moment| Ok(FILES.rows(moment, "ORDER BY kind", [])?));
    let content = rows.unwrap().into_iter().map(|row| row.last().cloned());
    let expected = [&b""[..], MADE.vectors].map(|bytes| Some(Sql::Blob(bytes.to_vec())));
    assert_eq!(content.collect::<Vec<_>>(), expected);
}
