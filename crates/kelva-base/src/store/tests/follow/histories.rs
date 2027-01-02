//! Many histories of a table, held against a plain account of what becomes of each row.

use proptest::collection::{btree_map, vec};
use proptest::prelude::*;
use proptest::sample::select;

use super::*;

const IDS: [&str; 5] = ["a", "b", "c", "d", "e"];

/// What is wanted in one round: for some of the ids a name and a mode.
type Head = BTreeMap<usize, (bool, bool)>;

/// One round: what somebody does to the table before the comparison, what is wanted then, and what others do between the
/// comparison and the change.
type Round = (Vec<(usize, usize)>, Head, Vec<(usize, usize)>);

/// What somebody who keeps to the rules of the table can do to a row of it, in any way.
const ALTERS: [&str; 9] = [
    "UPDATE {t} SET name = 'Wrong' WHERE id = '{id}'",
    "UPDATE {t} SET mode = 'off', speed = NULL WHERE id = '{id}'",
    "UPDATE {t} SET mark = 'seen' WHERE id = '{id}'",
    "DELETE FROM {t} WHERE id = '{id}'",
    "UPDATE OR IGNORE {t} SET id = 'e' WHERE id = '{id}'",
    "UPDATE {t} SET source = 'published' WHERE id = '{id}'",
    "UPDATE {t} SET source = 'field' WHERE id = '{id}'",
    "UPDATE {t} SET retired_in = 99 WHERE id = '{id}'",
    "UPDATE {t} SET retired_in = NULL WHERE id = '{id}'",
];

/// How many of them a table without the columns of the last ones takes.
const OF_A_ZONE: usize = 5;

/// What the other writers of the table do beside a publish.
const BESIDE: [&str; 2] = [
    "UPDATE {t} SET mark = 'beside' WHERE id = '{id}'",
    "INSERT OR IGNORE INTO {t} (id, source, name, mode) VALUES ('{id}', 'published', 'Theirs', 'on')",
];

fn alter(somebody: &Connection, table: Table, does: &str, id: usize) {
    let does = does.replace("{t}", table.shape.name);
    let does = does.replace("{id}", IDS[id]);
    somebody.execute_batch(&does).unwrap();
}

fn rows_of(head: &Head) -> Vec<(String, Vec<Value>)> {
    let rows = head.iter().map(|(id, (name, mode))| {
        let name = if *name { "One" } else { "Second" };
        row(IDS[*id], name, if *mode { "on" } else { "off" })
    });
    rows.collect()
}

/// A row without its number, as words: whose it is, its name, its speed, its mode, its mark and its revision.
fn words(row: &str) -> [String; 6] {
    let words: Vec<_> = row.split(' ').skip(1).map(str::to_owned).collect();
    words.try_into().unwrap()
}

/// What the table has to be after a round, worked out row by row, or the wanted ids that somebody else has.
fn expected(
    before: &BTreeMap<String, String>,
    wanted: &Head,
    revision: usize,
    table: Table,
) -> Result<BTreeMap<String, [String; 6]>, Vec<String>> {
    let (mut after, mut taken) = (BTreeMap::new(), Vec::new());
    let whose = if table.shape.name == ZONES.shape.name {
        "-"
    } else if table.only.is_some() {
        "'field'"
    } else {
        "NULL"
    };
    for (place, id) in IDS.iter().enumerate() {
        let there = before.get(*id).map(|row| words(row));
        let wanted = wanted.get(&place).map(|(name, mode)| {
            let (name, speed) = if *name {
                ("'One'", "3.0")
            } else {
                ("'Second'", "6.0")
            };
            [name, speed, if *mode { "'on'" } else { "'off'" }].map(str::to_owned)
        });
        let is_theirs = |row: &[String; 6]| table.only.is_some() && row[0] == "'published'";
        let is_theirs = there.as_ref().is_some_and(is_theirs);
        let row = match (there, wanted) {
            (there, Some(_)) if is_theirs => {
                taken.push((*id).to_owned());
                there
            }
            (there, None) if is_theirs => there,
            (there, Some([name, speed, mode])) => {
                // What nobody names here stays as it was, or is what the table gives a new row.
                let new = [whose, "", "", "", "NULL", "NULL"].map(str::to_owned);
                let [source, _, _, _, mark, retired] = there.unwrap_or(new);
                let is_retiring = table.gone != Gone::Deleted;
                let retired = if is_retiring {
                    "NULL".to_owned()
                } else {
                    retired
                };
                Some([source, name, speed, mode, mark, retired])
            }
            (Some(mut row), None) if table.gone != Gone::Deleted => {
                if row[5] == "NULL" {
                    row[5] = revision.to_string();
                }
                Some(row)
            }
            (_, None) => None,
        };
        after.extend(row.map(|row| ((*id).to_owned(), row)));
    }
    if taken.is_empty() {
        Ok(after)
    } else {
        Err(taken)
    }
}

fn rounds() -> impl Strategy<Value = Vec<Round>> {
    let does = |of: usize| vec((0..of, 0..IDS.len()), 0..3);
    let head = btree_map(0..IDS.len(), any::<(bool, bool)>(), 0..=IDS.len());
    vec((does(ALTERS.len()), head, does(BESIDE.len())), 1..8)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn after_any_history_each_row_is_as_it_is_wanted_and_no_other_was_touched(
        rounds in rounds(),
        table in select(vec![PUMPS, ZONES, DELETING, ALL_OURS]),
    ) {
        let (folder, _store, mut writer) = made();
        // It does not wait for the disk, which takes most of the time otherwise.
        let somebody = other(&folder, "PRAGMA synchronous = OFF");
        for (round, (alters, head, beside)) in (1..).zip(rounds) {
            for (does, id) in alters {
                let is_zone = table.shape.name == ZONES.shape.name;
                let does = if is_zone { does % OF_A_ZONE } else { does };
                alter(&somebody, table, ALTERS[does], id);
            }
            let compared = stored(&folder, table);
            let wanted = wanted(table, &rows_of(&head));
            let difference = match (wanted.compare(&mut writer), expected(&compared, &head, round, table)) {
                (Ok(difference), Ok(_)) => difference,
                (Err(NotFollowed::Taken(ids)), Err(taken)) => {
                    prop_assert_eq!(ids, taken);
                    continue;
                }
                (compared, expected) => panic!("{:?} {expected:?}", compared.map(drop)),
            };
            for (does, id) in beside {
                let does = if table.only.is_some() { does } else { 0 };
                alter(&somebody, table, BESIDE[does], id);
            }
            let before = stored(&folder, table);
            let changed = writer.change(|change| difference.apply(change, round as u64));
            let after = stored(&folder, table);
            // Somebody else has an id by now that was free at the comparison.
            let Ok(expected) = expected(&before, &head, round, table) else {
                prop_assert_eq!(changed, Err(ChangeError::NotStored(NotFollowed::CameBetween)));
                prop_assert_eq!(after, before);
                continue;
            };
            prop_assert_eq!(changed, Ok(()));
            let without_numbers = after.iter().map(|(id, row)| (id.clone(), words(row)));
            prop_assert_eq!(without_numbers.collect::<BTreeMap<_, _>>(), expected);
            // Each row that stayed is the same one.
            for (id, row) in &after {
                let number = |row: &String| row.split(' ').next().map(str::to_owned);
                let stayed = before.get(id);
                prop_assert!(stayed.is_none_or(|before| number(before) == number(row)));
            }
        }
    }
}
