//! That whatever several people do to a journal, a check in calls of any length names it, and nothing else.

use proptest::prelude::*;
use rusqlite::types::Value as Sql;

use super::*;

/// What somebody does to one entry.
#[derive(Clone, Debug)]
enum Harm {
    Remove,
    /// The place of a column, and what it becomes: one of the entry, its hash, or one of its first side row.
    Column(usize, Sql),
    /// A side row more.
    Beside,
    /// Another word, with the right hash for it.
    Anew,
}

/// What a column can be altered to, whatever its rules are.
fn any_value(holds: Holds) -> BoxedStrategy<Sql> {
    match holds {
        Holds::Integer => prop_oneof![(-9..20_i64), any::<i64>()]
            .prop_map(Sql::Integer)
            .boxed(),
        Holds::Text => any::<String>().prop_map(Sql::Text).boxed(),
        Holds::Digest => proptest::collection::vec(any::<u8>(), 0..40)
            .prop_map(Sql::Blob)
            .boxed(),
    }
}

fn any_harm() -> impl Strategy<Value = Harm> {
    let column = |place: usize| {
        let holds = COLUMNS.get(place).map_or(Holds::Text, |(_, holds)| *holds);
        let holds = if place == COVERED {
            Holds::Digest
        } else {
            holds
        };
        any_value(holds).prop_map(move |value| Harm::Column(place, value))
    };
    prop_oneof![
        2 => Just(Harm::Remove),
        6 => (0..COVERED + 3).prop_flat_map(column),
        1 => any_value(Holds::Integer).prop_map(|number| Harm::Column(0, number)),
        1 => Just(Harm::Beside),
        2 => Just(Harm::Anew),
    ]
}

impl Harm {
    /// Does it to the entry, and gives the numbers that are not as they were.
    fn to(&self, folder: &Folder, sequence: i64) -> Vec<i64> {
        let (place, value) = match self {
            Self::Remove => {
                drop(tamper(folder, &format!("{REMOVE} = {sequence}")));
                return vec![sequence];
            }
            Self::Beside => {
                let row = format!("({sequence}, 'zz', 'point')");
                let does = format!("INSERT INTO base_journal_subject VALUES {row}");
                drop(tamper(folder, &does));
                return vec![sequence];
            }
            Self::Anew => {
                rewrite(folder, sequence, "subject_kind", "boiler");
                return vec![sequence];
            }
            Self::Column(place, value) => (*place, value),
        };
        let (table, name) = match place {
            COVERED => ("base_journal", "hash"),
            place if place < COVERED => ("base_journal", COLUMNS[place].0),
            place if place == COVERED + 1 => ("base_journal_subject", "subject"),
            _ => ("base_journal_subject", "subject_kind"),
        };
        // One row, and none when it has this value or the table has another with it already.
        let one = "1 = (SELECT count(*) FROM base_journal_subject AS one WHERE one.sequence = it.sequence \
                   AND one.subject <= it.subject)";
        let one = if table == "base_journal" { "true" } else { one };
        let does = format!(
            "UPDATE OR IGNORE {table} AS it SET {name} = ?1 WHERE sequence = ?2 AND {name} IS NOT ?1 AND {one}"
        );
        let altered = tamper(folder, "")
            .execute(&does, (value, sequence))
            .unwrap();
        match value {
            _ if altered == 0 => vec![],
            Sql::Integer(moved) if name == "sequence" => vec![sequence, *moved],
            _ => vec![sequence],
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// The time runs with the steps of SQLite, so the calls end anywhere.
    #[test]
    fn whatever_is_done_to_some_entries_is_named_and_nothing_else_is(
        harms in proptest::collection::btree_map(1..=12_i64, any_harm(), 0..7),
        limits in proptest::collection::vec(0..3000_u64, 1..5),
    ) {
        let folder = stored(&[full(), bare(), full()].map(|it| vec![it; 4]).concat());
        let (mut touched, mut anew) = (BTreeSet::new(), BTreeSet::new());
        for (sequence, harm) in &harms {
            let numbers = harm.to(&folder, *sequence);
            if matches!(harm, Harm::Anew) {
                anew.insert(*sequence);
            } else {
                touched.extend(numbers);
            }
        }

        let whole = check(&folder);
        prop_assert_eq!(&whole.stopped, &Stopped::End);
        let has = |number: i64| {
            let mut breaks = whole.breaks.iter().filter(|it| it.first > 0);
            breaks.any(|it| it.first <= number && it.last.is_none_or(|last| number <= last))
        };
        // Nothing is left of the newest entries when somebody has cut them off with their side rows.
        let newest = "SELECT coalesce(max(sequence), 0) FROM (SELECT sequence FROM base_journal UNION \
                      SELECT sequence FROM base_journal_subject) WHERE sequence <= ?";
        let newest: i64 = plain(&folder).query_row(newest, [1_i64 << 52], |row| row.get(0)).unwrap();
        for number in 1..=12 {
            let is_named = has(number);
            if touched.contains(&number) {
                prop_assert!(is_named || number > newest, "{} is not named", number);
            } else if anew.contains(&number) {
                let is_last = number == newest;
                prop_assert!(is_named || has(number + 1) || is_last, "{} is not named", number);
            } else {
                prop_assert!(!is_named || anew.contains(&(number - 1)), "{} is named", number);
            }
        }
        let below = touched.iter().any(|number| *number < 1);
        prop_assert_eq!(whole.breaks.iter().any(|it| it.first < 1), below);
        let above = touched.iter().any(|number| *number > 1 << 52);
        prop_assert_eq!(whole.breaks.iter().any(|it| it.first > 1 << 52), above);

        let (simulated, _) = stamps();
        let clock = simulated.clock();
        let mut reader = read(&folder);
        let passes = move || {
            simulated.advance(Duration::from_micros(1));
            false
        };
        reader.connection().progress_handler(1, Some(passes)).unwrap();
        let (mut breaks, mut place) = (Vec::new(), ChainPlace::BEGINNING);
        for limit in limits.iter().cycle().take(100) {
            let limit = Duration::from_micros(*limit);
            let checked = check_chain(&reader, place, limit, &clock);
            breaks.extend(checked.breaks);
            place = checked.place;
            if checked.stopped == Stopped::End {
                break;
            }
            prop_assert_eq!(checked.stopped, Stopped::Time);
        }
        prop_assert_eq!(breaks, whole.breaks);
        prop_assert_eq!(place, whole.place);
    }
}
