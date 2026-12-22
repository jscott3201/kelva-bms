//! That an export has everything that the store has, that it hides no damage, and that it holds nobody up.

mod reader;

use std::fs;
use std::io::{self, BufWriter, ErrorKind, Write};

use proptest::prelude::*;

use self::reader::{Read, of_csv, of_json_lines, rows_of};
use super::*;
use crate::id::{EntityId, FaultCaseId, kind};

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

#[test]
fn an_entry_is_found_by_who_acted_and_by_the_whole_id_of_what_it_is_about() {
    let case: FaultCaseId = id(8);
    let episode = Subject::part(case, 3, PartKind::FaultEpisode);
    let about = |subject: &Subject| altered(|act| act.subject = subject.clone()).unwrap();
    let folder = stored(&[full(), about(&episode)]);
    let (agent, sponsor): (AgentId, PersonId) = (id(4), id(5));
    for (filter, expected) in [
        (taking(|it| it.principal = Some(agent.into())), vec![1]),
        (taking(|it| it.principal = Some(sponsor.into())), vec![]),
        (taking(|it| it.entity = Some(episode.clone())), vec![2]),
        (taking(|it| it.entity = Some(Subject::of(case))), vec![]),
    ] {
        assert_eq!(numbers(&folder, &filter), expected, "{filter:?}");
    }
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
    let point = Subject::of(id::<kind::Point>(1));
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
    let five = five();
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

/// How an export of `filter` ended, and the numbers of the entries before that. One that goes on for ever fails.
fn ended(folder: &Folder, filter: &Filter) -> (Vec<String>, Result<u64, NotExported>) {
    let mut taken = Vec::new();
    let mut to = To(|bytes: &[u8]| {
        assert!(taken.len() < 100_000, "it does not end");
        taken.extend(bytes);
        Ok(bytes.len())
    });
    let done = export(&read(folder), filter, Format::JsonLines, &mut to);
    let entries = of_json_lines(&String::from_utf8(taken).unwrap());
    let number = |entry: &Read| entry.get("sequence").unwrap().to_owned();
    (entries.iter().map(number).collect(), done)
}

#[test]
fn an_export_by_numbers_alone_ends_at_an_entry_that_was_removed() {
    let five = five();
    let removed = |gone: &str| {
        let folder = five.as_after_a_kill();
        let entries = format!("DELETE FROM base_journal WHERE sequence {gone}");
        let side = format!("DELETE FROM base_journal_subject WHERE sequence {gone}");
        drop(tamper(&folder, &format!("{entries}; {side}")));
        folder
    };
    for (gone, first, last, before, missing) in [
        ("= 1", None, None, 0..0, Some(1)),
        ("= 1", Some(0), Some(4), 0..0, Some(1)),
        ("= 3", None, None, 1..3, Some(3)),
        ("IN (2, 4)", Some(3), None, 3..4, Some(4)),
        // The last one that is asked for.
        ("= 4", None, Some(4), 1..4, Some(4)),
        ("= 4", Some(4), Some(4), 0..0, Some(4)),
        // Neither is asked for.
        ("IN (1, 5)", Some(2), Some(4), 2..5, None),
    ] {
        let filter = taking(|it| (it.first, it.last) = (first, last));
        let (taken, done) = ended(&removed(gone), &filter);
        let before: Vec<String> = before.map(|it: u64| it.to_string()).collect();
        assert_eq!(taken, before, "{gone} {filter:?}");
        match (done, missing) {
            (Err(NotExported::Damaged(broken)), Some(sequence)) => {
                let how = Damage::Missing;
                assert_eq!(broken, Broken { sequence, how }, "{gone} {filter:?}");
            }
            (Ok(_), None) => {}
            (done, _) => panic!("{done:?} for {gone} {filter:?}"),
        }
    }

    // Whoever asks for anything else gets what there is of it.
    let folder = removed("= 3");
    let agent: AgentId = id(4);
    let point: PointId = id(1);
    let far = UNIX_EPOCH + Duration::from_secs(1_000);
    for (filter, expected) in [
        (taking(|it| it.principal = Some(agent.into())), vec![1, 5]),
        (
            taking(|it| it.entity = Some(Subject::of(point))),
            vec![1, 5],
        ),
        (
            taking(|it| it.operation = Some("points.command".to_owned())),
            vec![1, 5],
        ),
        (taking(|it| it.from = Some(UNIX_EPOCH)), vec![1, 2, 4, 5]),
        (taking(|it| it.until = Some(far)), vec![1, 2, 4, 5]),
    ] {
        assert_eq!(numbers(&folder, &filter), expected, "{filter:?}");
    }
}

/// One byte of an index is not what was written there. The chain holds, and by the index there is another entry.
#[test]
fn an_index_that_leads_to_an_entry_that_was_not_asked_for_ends_the_export() {
    let folder = five();
    let point = Subject::of(id::<kind::Point>(1));
    let equipment = Subject::of(id::<kind::Equipment>(2));
    for (entity, last, record, altered, before) in [
        // The record has the number that the index is sorted by, and then that of the row.
        // Back to one before that is about the same thing, from which it would come here again and again.
        (&point, None, vec![5, 5], vec![5, 3], vec!["1", "3"]),
        // Past the last one that is asked for.
        (&point, Some(4), vec![3, 3], vec![3, 5], vec!["1"]),
        // To one about another thing.
        (&point, None, vec![3, 3], vec![3, 4], vec!["1"]),
        // The index of the side rows has one number.
        (&equipment, None, vec![3], vec![2], vec!["1"]),
    ] {
        let folder = folder.as_after_a_kill();
        let mut file = fs::read(folder.file()).unwrap();
        let [record, altered] =
            [record, altered].map(|end| [entity.id().as_bytes(), &end].concat());
        let is_there = |at: &usize| file[*at..].starts_with(&record);
        let places: Vec<usize> = (0..file.len()).filter(is_there).collect();
        assert_eq!(places.len(), 1, "{record:?}");
        file[places[0]..][..altered.len()].copy_from_slice(&altered);
        fs::write(folder.file(), file).unwrap();

        assert_eq!(check_chain(&read(&folder)).unwrap().broken, None);
        assert_ne!(ask(&folder, "PRAGMA integrity_check"), ["ok"]);
        let entity = Some(entity.clone());
        let filter = taking(|it| (it.entity, it.last) = (entity, last));
        let (taken, done) = ended(&folder, &filter);
        assert!(matches!(done, Err(NotExported::Index)), "{done:?}");
        assert_eq!(taken, before);
        // By numbers alone the index is not needed.
        assert_eq!(numbers(&folder, &Filter::default()), [1, 2, 3, 4, 5]);
    }
}

/// The second row says the number of the fifth, which is in its place as well. Only the second is what was asked for, and
/// whoever reads the entry 5 gets the other one.
#[test]
fn a_row_that_says_the_number_of_another_entry_lets_none_out_that_was_not_asked_for() {
    let folder = stored(&[bare(), full(), bare(), bare(), bare()]);
    let page = "SELECT CAST(rootpage - 1 AS TEXT) FROM sqlite_schema WHERE name = 'base_journal'";
    let page = ask(&folder, page)[0].parse::<usize>().unwrap() * PAGE;
    let mut file = fs::read(folder.file()).unwrap();
    // The places of the rows begin after 8 bytes, with two for each. A row begins with its length, in two bytes here,
    // and its number.
    let row = u16::from_be_bytes([file[page + 10], file[page + 11]]);
    let number = page + usize::from(row) + 2;
    assert_eq!((file[page], file[number]), (0x0D, 2));
    file[number] = 5;
    fs::write(folder.file(), file).unwrap();

    let agent: AgentId = id(4);
    for filter in [
        taking(|it| it.operation = Some("points.command".to_owned())),
        taking(|it| it.principal = Some(agent.into())),
    ] {
        let (taken, done) = ended(&folder, &filter);
        assert_eq!(taken, Vec::<String>::new(), "{filter:?}");
        assert!(matches!(done, Err(NotExported::Index)), "{done:?}");
    }
}

/// The page with this number, from 0 on, among those of the index that have entries about `device` is damaged.
fn damage_page_of_the_index(folder: &Folder, device: &Subject, number: usize) {
    let mut file = fs::read(folder.file()).unwrap();
    let has_it = |page: &&mut [u8]| {
        let mut places = page.windows(device.id().len());
        // A page with records of an index begins with this.
        page[0] == 0x0A && places.any(|it| it == device.id().as_bytes())
    };
    let mut pages = file.chunks_mut(PAGE).filter(has_it);
    pages.nth(number).unwrap().fill(0xEE);
    fs::write(folder.file(), file).unwrap();
}

/// Whoever goes on after a damaged entry relies on every one before it that was asked for.
#[test]
fn a_damaged_page_of_an_index_does_not_lead_past_a_good_entry_to_a_damaged_one() {
    let device = Subject::of(id::<kind::Device>(3));
    let folder = stored(&vec![bare(); 300]);
    damage_page_of_the_index(&folder, &device, 1);
    assert_eq!(numbers(&folder, &Filter::default()).len(), 300);
    for altered in [None, Some(250)] {
        if let Some(altered) = altered {
            let does = "UPDATE base_journal SET reason = 'x' WHERE sequence =";
            drop(tamper(&folder, &format!("{does} {altered}")));
        }
        let by_device = taking(|it| it.entity = Some(device.clone()));
        let (taken, done) = ended(&folder, &by_device);
        assert!(matches!(done, Err(NotExported::Index)), "{done:?}");
        let before: Vec<String> = (1..=taken.len()).map(|it| it.to_string()).collect();
        assert_eq!(taken, before);
        assert!((50..200).contains(&taken.len()), "{}", taken.len());
        // Nor is it a good end when no more than these were asked for.
        let last = Some(taken.len() as u64);
        let (again, done) = ended(&folder, &Filter { last, ..by_device });
        assert!(matches!(done, Err(NotExported::Index)), "{done:?}");
        assert_eq!(again, taken);
    }
    // None before the damaged one is by this operation, so none of them is left out.
    let by_both = taking(|it| {
        it.entity = Some(device.clone());
        it.operation = Some("points.command".to_owned());
    });
    let (taken, done) = ended(&folder, &by_both);
    let expected = Broken {
        sequence: 250,
        how: Damage::Altered,
    };
    assert!(
        matches!(done, Err(NotExported::Damaged(broken)) if broken == expected),
        "{done:?}"
    );
    assert_eq!(taken, Vec::<String>::new());
}

/// The first entry is about something else. So it is not one that the index should have had for the device.
#[test]
fn a_damaged_entry_is_named_when_none_before_it_was_asked_for() {
    let device = Subject::of(id::<kind::Device>(3));
    let another = altered(|act| act.subject = Subject::of(id::<kind::Point>(1))).unwrap();
    let folder = stored(&[another, bare(), bare()]);
    let does = "UPDATE base_journal SET reason = 'x' WHERE sequence = 2";
    drop(tamper(&folder, does));
    damage_page_of_the_index(&folder, &device, 0);
    let (taken, done) = ended(&folder, &taking(|it| it.entity = Some(device)));
    let expected = Broken {
        sequence: 2,
        how: Damage::Altered,
    };
    assert!(
        matches!(done, Err(NotExported::Damaged(broken)) if broken == expected),
        "{done:?}"
    );
    assert_eq!(taken, Vec::<String>::new());
}

/// Somebody asks for what comes before the entry that a check has named. The search for the next one meets the damaged
/// page, and none was asked for that is on it.
#[test]
fn an_export_that_ends_before_a_damaged_page_has_all_that_was_asked_for() {
    let whole = a_hundred();
    let nobody: PersonId = id(77);
    for damaged in [50, 100] {
        let folder = whole.as_after_a_kill();
        let good = damage_page_of(&folder, damaged) - 1;
        assert!(good > 10, "{good}");
        for (last, filter, expected) in [
            (good, Filter::default(), good),
            (good - 1, Filter::default(), good - 1),
            (good, taking(|it| it.from = Some(UNIX_EPOCH)), good),
            (good, taking(|it| it.principal = Some(nobody.into())), 0),
            (
                good,
                taking(|it| it.operation = Some("points.command".to_owned())),
                0,
            ),
        ] {
            let last = Some(last.unsigned_abs());
            let filter = Filter { last, ..filter };
            let expected: Vec<i64> = (1..=expected).collect();
            assert_eq!(numbers(&folder, &filter), expected, "{filter:?}");
        }
    }
}

/// None of them is by this person, and each is read on the way to the damaged page.
#[test]
fn a_search_that_meets_a_damaged_page_names_a_missing_entry_before_it() {
    let folder = a_hundred();
    drop(tamper(
        &folder,
        "DELETE FROM base_journal WHERE sequence = 20",
    ));
    let unreadable = damage_page_of(&folder, 50);
    let nobody: PersonId = id(77);
    for (first, sequence, how) in [
        (1, 20, Damage::Missing),
        (21, unreadable, Damage::Unreadable),
    ] {
        let filter = Filter {
            first: Some(first),
            last: Some(unreadable.unsigned_abs()),
            principal: Some(nobody.into()),
            ..Filter::default()
        };
        let (taken, done) = ended(&folder, &filter);
        let expected = Broken { sequence, how };
        assert!(
            matches!(done, Err(NotExported::Damaged(broken)) if broken == expected),
            "{done:?}"
        );
        assert_eq!(taken, Vec::<String>::new());
    }
}

#[test]
fn an_export_that_did_not_reach_its_end_says_why() {
    let missing = Broken {
        sequence: 4,
        how: Damage::Missing,
    };
    for (error, says) in [
        (
            NotExported::Store(StoreError::Full),
            "the disk with the node store is full",
        ),
        (
            NotExported::Damaged(missing),
            "the export ended early: the entry 4 of the node journal is missing",
        ),
        (
            NotExported::Index,
            "the export ended early: an index of the node journal does not fit its table, or a row of the table \
             is out of its place. SQLite's `PRAGMA integrity_check` says which",
        ),
        (
            NotExported::Writer(io::Error::other("the connection is gone")),
            "the export cannot be written: the connection is gone",
        ),
    ] {
        assert_eq!(error.to_string(), says);
    }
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

/// A buffer takes the whole export, and what is behind it takes nothing.
#[test]
fn what_a_buffer_cannot_write_at_the_end_ends_the_export_with_an_error() {
    let disk = To(|_: &[u8]| Err(ErrorKind::StorageFull.into()));
    let mut to = BufWriter::with_capacity(1 << 20, disk);
    let folder = stored(&[full()]);
    let done = export(&read(&folder), &Filter::default(), Format::Csv, &mut to);
    assert!(
        matches!(&done, Err(NotExported::Writer(error)) if error.kind() == ErrorKind::StorageFull),
        "{done:?}"
    );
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
