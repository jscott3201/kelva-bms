//! The entries of a service, which hands them over with its change and has no code of its own inside it.

use proptest::prelude::*;

use super::*;
use crate::store::{Done, Prepared, ServiceWriter, Statement, Step, StoreError};

const PART: &str = "keeper of notes";

/// The last word that the service has said, of which there is one row.
const LAST: Shape = Shape {
    name: "base_last",
    table: "CREATE TABLE base_last (one INTEGER PRIMARY KEY, words TEXT NOT NULL) STRICT",
    indexes: &[],
};

fn service(folder: &Folder, limit: Duration) -> (Store, ServiceWriter) {
    let store = Store::open(&folder.file()).unwrap();
    let writer = store.service_writer(PART, &[TABLES.as_slice(), &[LAST]].concat(), limit);
    (store, writer.unwrap())
}

fn with(sql: &'static str, words: Option<&str>) -> Statement {
    let words = words.map_or(rusqlite::types::Value::Null, |words| {
        words.to_owned().into()
    });
    Statement::new(sql, vec![(":words", words)])
}

/// The table takes no note without words.
fn a_note(words: Option<&str>) -> Step {
    Step::Run(with("INSERT INTO base_note (words) VALUES (:words)", words))
}

/// Says `words`, unless they are the last ones.
fn unless_said(words: &str) -> Statement {
    let sql = "INSERT INTO base_last VALUES (1, :words) \
        ON CONFLICT DO UPDATE SET words = :words WHERE words <> :words";
    with(sql, Some(words))
}

const LONG: Duration = Duration::from_secs(30);

#[test]
fn an_entry_of_a_service_is_stored_with_its_change_and_a_second_try_appends_none() {
    let folder = Folder::new();
    let (_store, mut writer) = service(&folder, LONG);
    let said = |words: &str| {
        let steps = vec![a_note(Some(words)), Step::Append(entry(words))];
        Prepared::of(Some(unless_said(words)), steps).unwrap()
    };
    assert_eq!(writer.change(&said("one")), Ok(Done::Stored(Some(1))));
    assert_eq!(writer.change(&said("one")), Ok(Done::AlreadyThere));
    assert_eq!(writer.change(&said("two")), Ok(Done::Stored(Some(2))));
    let late = Prepared::of(None, vec![Step::AppendLate(entry("late"))]).unwrap();
    assert_eq!(writer.change(&late), Ok(Done::Stored(Some(3))));
    assert_eq!(words(&folder), numbered(&["one", "two", "late"]));
    assert_eq!(notes(&folder), ["one", "two"]);
    let late = "SELECT CAST(sequence AS TEXT) FROM base_journal WHERE recorded_late = 1";
    assert_eq!(ask(&folder, late), ["3"]);
}

/// An entry can have a thousand rows beside its own, and none of them comes after the time is over.
#[test]
fn a_look_comes_before_each_statement_of_an_entry() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let entry = largest();
    let statements = entry.others().len() + 2;
    for may in [0, 1, 2, 3, statements - 1, statements] {
        let asked = std::cell::Cell::new(0);
        let look = || {
            asked.set(asked.get() + 1);
            if asked.get() > may {
                Err(StoreError::Full)
            } else {
                Ok(())
            }
        };
        let appended = writer.change(|change| {
            let before = change.total_changes();
            let appended = write(change, &entry, false, &look);
            assert_eq!(appended.is_ok(), may == statements);
            // The first statement only looks for the last entry.
            let rows = change.total_changes() - before;
            assert_eq!(rows, may.saturating_sub(1) as u64);
            Err::<(), _>(NotAppended::NoNumberLeft)
        });
        assert!(appended.is_err());
    }
}

/// The disk holds what was written of the log until then.
#[test]
fn a_kill_after_any_page_of_a_change_of_a_service_leaves_all_of_it_or_nothing() {
    let folder = Folder::new();
    let (_store, mut writer) = service(&folder, LONG);
    let long = "long ".repeat(3_000);
    let change = |words: &str| {
        let steps = vec![
            a_note(Some(words)),
            Step::Append(entry(words)),
            a_note(Some(&long)),
        ];
        Prepared::of(Some(unless_said(words)), steps).unwrap()
    };
    writer.change(&change("one")).unwrap();
    let before = fs::read(folder.log()).unwrap().len();
    writer.change(&change("two")).unwrap();
    let whole = fs::read(folder.log()).unwrap().len();
    assert!(whole > before + 5 * 4_096, "{before} to {whole}");
    let mut left_with = Vec::new();
    // A page has 24 bytes before it in the log.
    for length in (before..=whole).step_by((4_096 + 24) / 2) {
        let left = folder.as_after_a_kill();
        let log = fs::OpenOptions::new().write(true).open(left.log()).unwrap();
        log.set_len(length as u64).unwrap();
        let (_store, mut writer) = service(&left, LONG);
        let count = words(&left).len();
        assert_eq!(notes(&left).len(), 2 * count);
        left_with.push(count);
        // Whoever tries again after the start has it once.
        let again = writer.change(&change("two")).unwrap();
        assert_eq!(again == Done::AlreadyThere, count == 2);
        assert_eq!(words(&left), numbered(&["one", "two"]));
    }
    assert!(
        left_with.is_sorted() && left_with.contains(&1),
        "{left_with:?}"
    );
    assert_eq!(left_with.last(), Some(&2));
}

#[derive(Clone, Copy, Debug)]
enum Does {
    Note,
    Entry,
    /// The table refuses it.
    Refused,
    /// The guard ends it, whatever the machine does.
    Endless,
}

fn changes() -> impl Strategy<Value = Vec<(bool, Vec<Does>)>> {
    let does = prop_oneof![
        8 => Just(Does::Note),
        8 => Just(Does::Entry),
        1 => Just(Does::Refused),
        1 => Just(Does::Endless),
    ];
    let change = (any::<bool>(), proptest::collection::vec(does, 0..6));
    proptest::collection::vec(change, 1..12)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, failure_persistence: None, ..ProptestConfig::default() })]

    /// The guard can also end a change that is only slow on this machine, so nothing but the answers says what is there.
    #[test]
    fn the_store_has_every_change_that_was_answered_as_stored_whole_and_in_order(changes in changes()) {
        let folder = Folder::new();
        let (_store, mut writer) = service(&folder, Duration::from_millis(5));
        let (mut expected, mut entries) = (Vec::new(), Vec::new());
        let (mut last, mut ended) = (String::new(), 0);
        for (number, (is_new, does)) in changes.iter().enumerate() {
            let said = if *is_new { number.to_string() } else { last.clone() };
            let words = |step: usize| format!("{number}.{step}");
            let steps = does.iter().enumerate().map(|(step, does)| match does {
                Does::Note => a_note(Some(&words(step))),
                Does::Entry => Step::Append(entry(&words(step))),
                Does::Refused => a_note(None),
                Does::Endless => Step::Run(with(
                    "INSERT INTO base_note WITH RECURSIVE n (x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n) \
                        SELECT :words FROM n WHERE x % 1000 = 0",
                    Some("half"),
                )),
            });
            let change = Prepared::of(Some(unless_said(&said)), steps.collect()).unwrap();
            // A busy machine can hold up a change as a disk does.
            writer.pass_over_the_pause();
            match writer.change(&change) {
                Ok(Done::AlreadyThere) => prop_assert!(!is_new && number > 0),
                Ok(Done::Stored(_)) => {
                    prop_assert!(!does.iter().any(|does| matches!(does, Does::Refused | Does::Endless)));
                    for (step, does) in does.iter().enumerate() {
                        let of = if matches!(does, Does::Note) { &mut expected } else { &mut entries };
                        of.push(words(step));
                    }
                    last = said;
                }
                Err(ChangeError::NotStored(NotAppended::Store(StoreError::HeldTooLong(_)))) => ended += 1,
                Err(error) => {
                    prop_assert!(does.iter().any(|does| matches!(does, Does::Refused)), "{}", error);
                }
            }
        }
        prop_assert_eq!(notes(&folder), expected);
        let entries: Vec<_> = (1..).zip(entries).collect();
        prop_assert_eq!(words(&folder), entries);
        let trips = writer.trips();
        prop_assert_eq!(trips.own() + trips.of_the_disk(), ended);
    }
}
