//! That an export has everything that the store has, that it hides no damage, and that it holds nobody up.

mod reader;

use std::io::{self, ErrorKind, Write};

use proptest::prelude::*;

use self::reader::{Read, of_csv, of_json_lines, rows_of};
use super::*;
use crate::id::EntityId;

const BOTH: [Format; 2] = [Format::JsonLines, Format::Csv];

/// The text of an export, and how it ended.
fn exported(
    folder: &Folder,
    filter: &Filter,
    format: Format,
) -> (String, Result<u64, NotExported>) {
    let mut to = Vec::new();
    let done = export(&read(folder), filter, format, &mut to);
    (String::from_utf8(to).unwrap(), done)
}

fn whole(folder: &Folder, format: Format) -> String {
    let (text, done) = exported(folder, &Filter::default(), format);
    done.unwrap();
    text
}

fn read_back(text: &str, format: Format) -> Vec<Read> {
    match format {
        Format::JsonLines => of_json_lines(text),
        Format::Csv => of_csv(text),
    }
}

/// The numbers of the entries that `filter` takes.
fn numbers(folder: &Folder, filter: &Filter) -> Vec<i64> {
    let (text, done) = exported(folder, filter, Format::JsonLines);
    let entries = of_json_lines(&text);
    assert_eq!(done.unwrap(), entries.len() as u64);
    let number = |entry: &Read| entry.get("sequence").unwrap().parse().unwrap();
    entries.iter().map(number).collect()
}

fn taking(set: impl FnOnce(&mut Filter)) -> Filter {
    let mut filter = Filter::default();
    set(&mut filter);
    filter
}

/// The entry of a person who has given this name.
fn named(name: &str) -> Entry {
    let who = Who::PersonAsNamed(Name::new(name).unwrap());
    altered(|act| act.actor = who.into()).unwrap()
}

/// Letter by letter. The hashes were worked out again outside of this code.
#[test]
fn an_export_of_two_entries_has_these_letters() {
    let folder = stored(&[full(), bare()]);
    assert_eq!(
        whole(&folder, Format::JsonLines),
        include_str!("exporting/two.jsonl")
    );
    let csv = include_str!("exporting/two.csv").replace('\n', "\r\n");
    assert_eq!(whole(&folder, Format::Csv), csv);
}

/// From the text alone, with a reader that shares no code with the journal.
#[test]
fn every_hash_can_be_worked_out_again_from_each_format() {
    let names = [
        "=HYPERLINK(\"http://x\",\"y\")",
        "'quoted'",
        "''",
        "+1",
        "-1",
        "@SUM(A1)",
        "Zo\u{eb}, \u{6771}\u{4eac} \"Ada\"",
    ];
    let mut entries = vec![full(), bare()];
    entries.extend(names.map(named));
    entries.push(altered(|act| act.body = json!({ "note": "a \"b\", c\r\nd\u{2028}'=" })).unwrap());
    entries.push(full());
    let folder = stored(&entries);
    // The node writes a body in one line. Another writer of JSON need not.
    let last = entries.len() as i64;
    rewrite(
        &folder,
        last,
        "body",
        "{\n\t\"a\": \"=1, 2\",\r\n\t\"b\": \"\"\n}\n",
    );

    let [lines, csv] = BOTH.map(|format| read_back(&whole(&folder, format), format));
    assert_eq!(lines, csv);
    assert_eq!(lines.len(), entries.len());
    let mut previous = "0".repeat(64);
    for (number, entry) in (1..).zip(&lines) {
        assert_eq!(entry.get("sequence"), Some(number.to_string().as_str()));
        assert_eq!(entry.get("previous_hash"), Some(previous.as_str()));
        previous = entry.get("hash").unwrap().to_owned();
        assert_eq!(entry.hash(), previous, "{entry:?}");
    }
    for name in MAY_MISS.split_whitespace() {
        assert!(lines[0].get(name).is_some(), "{name}");
        assert_eq!(lines[1].get(name), None, "{name}");
    }
    for (entry, name) in lines[2..].iter().zip(names) {
        assert_eq!(entry.get("actor_name"), Some(name));
    }
    assert!(
        lines[lines.len() - 1]
            .get("body")
            .unwrap()
            .contains("2\",\r\n")
    );
}

/// Each text that a spreadsheet would run, and each that looks like one that was marked already.
#[test]
fn no_text_in_a_cell_can_be_taken_for_a_formula() {
    let folder = stored(&[bare()]);
    for (text, cell) in [
        ("=1+1", "'=1+1"),
        ("+1", "'+1"),
        ("-1", "'-1"),
        ("@A1", "'@A1"),
        ("\t=1", "'\t=1"),
        ("\r=1", "'\r=1"),
        ("\n=1", "'\n=1"),
        ("'=1", "''=1"),
        ("''", "'''"),
        ("=\"a\",1", "'=\"a\",1"),
        ("a=1", "a=1"),
        ("1", "1"),
    ] {
        rewrite(&folder, 1, "body", text);
        let csv = whole(&folder, Format::Csv);
        let body = &rows_of(&csv)[1][22];
        assert_eq!(body, cell);
        assert_eq!(of_csv(&csv)[0].get("body"), Some(text));
    }
    // A time before 1970 is a number.
    rewrite(&folder, 1, "at_utc_us", -5);
    assert_eq!(rows_of(&whole(&folder, Format::Csv))[1][2], "-5");
}

#[test]
fn an_empty_journal_has_a_header_as_csv_and_nothing_as_json_lines() {
    let nothing = stored(&[]);
    let none_of_it = Filter {
        first: Some(2),
        ..Filter::default()
    };
    for (folder, filter) in [
        (nothing, Filter::default()),
        (stored(&[full()]), none_of_it),
    ] {
        let (text, done) = exported(&folder, &filter, Format::JsonLines);
        assert_eq!((text.as_str(), done.unwrap()), ("", 0));
        let (text, done) = exported(&folder, &filter, Format::Csv);
        assert!(
            text.starts_with("sequence,previous_hash,")
                && text.ends_with(",side_subjects,hash\r\n")
        );
        assert_eq!((of_csv(&text), done.unwrap()), (Vec::new(), 0));
    }
}

#[test]
fn a_filter_takes_the_entries_for_which_everything_in_it_holds() {
    let (clock, stamps) = stamps();
    let [ada, bob]: [PersonId; 2] = [id(11), id(12)];
    let [one, other]: [PointId; 2] = [id(1), id(2)];
    // At the seconds 100, 200 and so on: who, on what, what else, and by which operation.
    let acts = [
        (ada, one, vec![], Some("points.command")),
        (bob, one, vec![other], Some("points.command")),
        (ada, other, vec![one], None),
        (ada, other, vec![], Some("points.release")),
        (bob, other, vec![], None),
    ];
    let entries = acts.map(|(person, subject, others, operation)| {
        let who = Who::Person {
            id: person,
            name: Name::new("A person").unwrap(),
        };
        let entry = Entry::of(Act {
            actor: who.into(),
            subject: Subject::of(subject),
            others: others.into_iter().map(Subject::of).collect(),
            operation,
            ..act(&stamps, json!({}))
        });
        clock.advance(Duration::from_secs(100));
        entry.unwrap()
    });
    let folder = stored(&entries);
    let at = |seconds| Some(UNIX_EPOCH + Duration::from_secs(seconds));
    let by = |person| Some(EntityId::from(person));
    let on = |point: PointId| Some(Subject::of(point));
    let through = |operation: &str| Some(operation.to_owned());
    for (filter, expected) in [
        (Filter::default(), vec![1, 2, 3, 4, 5]),
        (
            taking(|it| (it.first, it.last) = (Some(2), Some(4))),
            vec![2, 3, 4],
        ),
        (
            taking(|it| (it.first, it.last) = (Some(0), Some(1))),
            vec![1],
        ),
        (
            taking(|it| (it.first, it.last) = (Some(5), Some(u64::MAX))),
            vec![5],
        ),
        (
            taking(|it| (it.first, it.last) = (Some(4), Some(3))),
            vec![],
        ),
        (taking(|it| it.first = Some(u64::MAX)), vec![]),
        (taking(|it| it.last = Some(0)), vec![]),
        (taking(|it| it.principal = by(ada)), vec![1, 3, 4]),
        (taking(|it| it.entity = on(one)), vec![1, 2, 3]),
        (taking(|it| it.entity = on(other)), vec![2, 3, 4, 5]),
        (taking(|it| it.entity = on(id(9))), vec![]),
        (
            taking(|it| it.operation = through("points.command")),
            vec![1, 2],
        ),
        (taking(|it| it.operation = through("points")), vec![]),
        // From a time on, and before another one.
        (
            taking(|it| (it.from, it.until) = (at(200), at(400))),
            vec![2, 3],
        ),
        (taking(|it| it.until = at(100)), vec![]),
        (
            taking(|it| (it.entity, it.principal) = (on(other), by(ada))),
            vec![3, 4],
        ),
        (
            taking(|it| (it.entity, it.last) = (on(other), Some(3))),
            vec![2, 3],
        ),
        (
            taking(|it| (it.entity, it.first, it.until) = (on(one), Some(2), at(300))),
            vec![2],
        ),
    ] {
        assert_eq!(numbers(&folder, &filter), expected, "{filter:?}");
    }
    // Somebody has named the subject of an entry beside it too, and given it the right hash. It is found twice.
    let again =
        "INSERT INTO base_journal_subject SELECT sequence, subject, subject_kind FROM base_journal";
    drop(tamper(&folder, &format!("{again} WHERE sequence = 1")));
    rewrite(&folder, 1, "subject_kind", "point");
    assert_eq!(
        numbers(&folder, &taking(|it| it.entity = on(one))),
        [1, 2, 3]
    );
}

/// What belongs to one thing does not cost a walk through a journal of many years, and nothing is sorted.
#[test]
fn the_entries_of_an_entity_and_of_a_range_are_found_in_an_index() {
    let reader = read(&stored(&[]));
    let plans = |filter: &Filter| {
        let plan = |question: String| {
            let mut plan = reader
                .prepare(&format!("EXPLAIN QUERY PLAN {question}"))
                .unwrap();
            // It needs no values.
            let steps = plan
                .raw_query()
                .mapped(|row| row.get::<_, String>("detail"));
            steps.map(Result::unwrap).collect::<Vec<_>>().join("; ")
        };
        filter.questions().into_iter().map(plan).collect::<Vec<_>>()
    };
    let by_number = "SEARCH base_journal USING INTEGER PRIMARY KEY (rowid>? AND rowid<?)";
    assert_eq!(plans(&Filter::default()), [by_number]);
    let point = Subject::of(id::<crate::id::kind::Point>(1));
    let expected = [
        "SEARCH base_journal USING INDEX base_journal_by_subject (subject=? AND sequence>? AND sequence<?)",
        "SEARCH other USING COVERING INDEX base_journal_subject_by_subject (subject=? AND sequence>?); \
         SEARCH base_journal USING INTEGER PRIMARY KEY (rowid=?)",
    ];
    assert_eq!(plans(&taking(|it| it.entity = Some(point))), expected);
}

/// What came before it is there, and whoever asks from the next number on gets the rest.
#[test]
fn an_export_ends_at_a_damaged_entry_and_names_it() {
    let five = stored(&[full(), bare(), full(), bare(), full()]);
    for format in BOTH {
        let entries = read_back(&whole(&five, format), format);
        for (sequence, alters, how) in [
            (1, "reason = 'x'", Damage::Altered),
            (3, "hash = previous_hash", Damage::Altered),
            (3, "body = CAST(x'ff' AS TEXT)", Damage::Unreadable),
            (5, "actor_name = 'x'", Damage::Altered),
        ] {
            let folder = five.as_after_a_kill();
            let does = format!("UPDATE base_journal SET {alters} WHERE sequence = {sequence}");
            drop(tamper(&folder, &does));
            let (text, done) = exported(&folder, &Filter::default(), format);
            let Err(NotExported::Damaged(broken)) = done else {
                panic!("{done:?}");
            };
            assert_eq!(broken, Broken { sequence, how });
            let place = usize::try_from(sequence).unwrap();
            assert_eq!(read_back(&text, format), entries[..place - 1]);
            let first = Some(sequence.unsigned_abs() + 1);
            let (text, done) = exported(
                &folder,
                &Filter {
                    first,
                    ..Filter::default()
                },
                format,
            );
            assert_eq!(done.unwrap(), 5 - sequence.unsigned_abs());
            assert_eq!(read_back(&text, format), entries[place..]);
        }
    }
    // A row that no node has written comes before the first entry, and is not passed over.
    drop(tamper(
        &five,
        "UPDATE base_journal SET sequence = -7 WHERE sequence = 2",
    ));
    let (text, done) = exported(&five, &Filter::default(), Format::JsonLines);
    let error = done.unwrap_err().to_string();
    assert_eq!(
        (text.as_str(), error.as_str()),
        (
            "",
            "the export ended early: the entry -7 of the node journal cannot be read"
        )
    );
}

/// Gives all that is written to a closure, which says how much of it was taken.
struct To<F>(F);

impl<F: FnMut(&[u8]) -> io::Result<usize>> Write for To<F> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_disk_that_takes_no_more_ends_the_export_with_an_error_wherever_that_is() {
    let folder = stored(&[full(), bare()]);
    let reader = read(&folder);
    for format in BOTH {
        let whole = whole(&folder, format);
        for room in 0..=whole.len() {
            let mut taken: Vec<u8> = Vec::new();
            let mut to = To(|bytes: &[u8]| match bytes.len().min(room - taken.len()) {
                0 => Err(ErrorKind::StorageFull.into()),
                takes => {
                    taken.extend(&bytes[..takes]);
                    Ok(takes)
                }
            });
            let done = export(&reader, &Filter::default(), format, &mut to);
            assert_eq!(taken, whole.as_bytes()[..room]);
            match done {
                Ok(2) => assert_eq!(room, whole.len()),
                Err(NotExported::Writer(error)) if room < whole.len() => {
                    assert_eq!(error.kind(), ErrorKind::StorageFull);
                }
                other => panic!("{other:?} after {room}"),
            }
        }
    }
}

/// Meanwhile the node goes on, and moves its log into the database.
#[test]
fn whoever_takes_an_export_slowly_keeps_no_log_and_gets_what_was_there_when_it_began() {
    let folder = stored(&[full(), bare(), full()]);
    let (_store, mut writer) = open(&folder);
    let beside = other(&folder, "PRAGMA busy_timeout = 0");
    let mut taken = Vec::new();
    let mut to = To(|bytes: &[u8]| {
        let appended = writer.change(|change| append(change, &bare())).unwrap();
        assert!(appended < 10, "it goes on with what was appended");
        // It cannot when somebody still reads what was there before.
        let empties = "PRAGMA wal_checkpoint(TRUNCATE)";
        let is_kept = beside.query_row(empties, [], |row| row.get::<_, bool>(0));
        assert_eq!(is_kept, Ok(false));
        taken.extend(bytes);
        Ok(bytes.len())
    });
    let done = export(&read(&folder), &Filter::default(), Format::Csv, &mut to);
    assert_eq!(done.unwrap(), 3);
    assert_eq!(of_csv(&String::from_utf8(taken).unwrap()).len(), 3);
    // One more for the header and for each line.
    assert_eq!(checked(&folder).len(), 7);
}

proptest! {
    /// Whatever somebody has written into a body comes out of both as it was.
    #[test]
    fn any_text_goes_out_and_comes_back(text in "[\\PC=+@'\",\r\n\t-]{1,40}") {
        let folder = stored(&[full()]);
        rewrite(&folder, 1, "body", &text);
        for format in BOTH {
            let entry = &read_back(&whole(&folder, format), format)[0];
            prop_assert_eq!(entry.get("body"), Some(text.as_str()));
            prop_assert_eq!(entry.hash(), entry.get("hash").unwrap());
        }
    }
}
