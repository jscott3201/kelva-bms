//! Any history, and any one row in it that somebody has altered.

use std::cell::Cell;

use proptest::prelude::*;
use proptest::sample::Index;
use proptest::test_runner::TestRunner;
use rusqlite::Connection;

use super::*;

/// The rows that there can be: two points in one part, one in another one, one without an id, and a grant.
const ROWS: usize = 5;

/// Whether each of the rows is there, and what it says.
type State = [Option<u8>; ROWS];

/// The two sections that a state is.
fn sections(state: &State) -> [SectionDocument; 2] {
    let like_the_first = format!("pt_1{}", &pt(1)[4..]);
    let keys = [pt(1), like_the_first, pt(2), NAMED.to_owned()];
    let names = ["Fan", "Pump"];
    let points = keys.into_iter().zip(state);
    let points = points.filter_map(|(key, says)| Some((key, names[usize::from((*says)?)])));
    let grant = state[4].map(|says| gt(says + 1));
    [drivers(points), access(grant.as_deref())]
}

/// What somebody does to one row of what the revisions changed.
#[derive(Clone, Copy, Debug)]
enum Does {
    Removes,
    /// Gives it another number: one of the revisions, or one of the next three.
    Moves(Index),
    /// Puts a copy of it under another number.
    Copies(Index),
    /// Gives it the digest of another row, or none when that one has none.
    HasThatOf(Index),
    Empties,
}

/// Does it, unless a row of the same name is in the way.
fn alter(hand: &Connection, does: Does, row: Index, last: u64) -> bool {
    let count: i64 = hand
        .query_row("SELECT count(*) FROM model_revision_part", [], |row| {
            row.get(0)
        })
        .unwrap();
    let count = count as usize;
    let row = row.index(count) + 1;
    let number = |it: Index| it.index(last as usize + 3) + 1;
    let of_row = format!("WHERE rowid = {row}");
    let does = match does {
        Does::Removes => format!("DELETE FROM model_revision_part {of_row}"),
        Does::Moves(to) => {
            let to = number(to);
            format!("UPDATE OR IGNORE model_revision_part SET revision = {to} {of_row}")
        }
        Does::Copies(to) => format!(
            "INSERT OR IGNORE INTO model_revision_part SELECT {}, section, part, digest FROM model_revision_part {of_row}",
            number(to)
        ),
        Does::HasThatOf(other) => format!(
            "UPDATE model_revision_part SET digest = (SELECT digest FROM model_revision_part WHERE rowid = {}) {of_row}",
            other.index(count) + 1
        ),
        Does::Empties => format!("UPDATE model_revision_part SET digest = NULL {of_row}"),
    };
    hand.execute(&does, []).unwrap() > 0
}

/// How often each of these came out.
#[derive(Default)]
struct Ends {
    unreadable: Cell<u32>,
    refused: Cell<u32>,
    later: Cell<u32>,
    published: Cell<u32>,
}

/// Each revision is what was published or an error, and so is each that is published after it. The first one that is
/// refused is the last.
#[test]
fn whatever_row_somebody_alters_no_revision_is_read_as_another_one() {
    let state = prop::array::uniform5(prop::option::of(0..2_u8));
    let states = prop::collection::vec(state, 4..10);
    let index = any::<Index>;
    let does = prop_oneof![
        1 => Just(Does::Removes),
        2 => index().prop_map(Does::Moves),
        2 => index().prop_map(Does::Copies),
        1 => index().prop_map(Does::HasThatOf),
        1 => Just(Does::Empties),
    ];
    let config = ProptestConfig {
        cases: 160,
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    let ends = Ends::default();
    let run = TestRunner::new(config).run(&(states, does, index()), |(states, does, row)| {
        one_run(&states, does, row, &ends)
    });
    run.unwrap();
    // So that this does not go quiet one day.
    let Ends {
        unreadable,
        refused,
        later,
        published,
    } = &ends;
    let found = [unreadable, refused, later, published].map(Cell::get);
    assert!(found.iter().all(|count| *count > 5), "{found:?}");
}

fn one_run(states: &[State], does: Does, row: Index, ends: &Ends) -> Result<(), TestCaseError> {
    let count = |cell: &Cell<u32>| cell.set(cell.get() + 1);
    let mut site = Site::empty();
    let (before, after) = states.split_at(states.len() - 3);
    let base = |at: usize| Some(at as u64).filter(|it| *it > 0);
    for (at, state) in before.iter().enumerate() {
        publish_on(&mut site.writer, base(at), &sections(state)).unwrap();
    }
    let hand = Connection::open(site.folder.file()).unwrap();
    // A site with nothing in it has no row to alter.
    let has_rows = before.iter().any(|it| it.iter().any(Option::is_some)) || !before.is_empty();
    prop_assert!(has_rows);
    if !alter(&hand, does, row, before.len() as u64) {
        return Ok(());
    }
    let mut at = before.len();
    loop {
        for (number, state) in (1..=at as u64).zip(states) {
            match read(&mut site.writer, number) {
                Ok(revision) => {
                    for section in sections(state) {
                        prop_assert_eq!(revision.document(section.section()), &section);
                    }
                }
                Err(Unreadable::Altered { revision, .. }) if revision == number => {
                    count(&ends.unreadable);
                }
                Err(other) => return Err(TestCaseError::fail(other.to_string())),
            }
        }
        if at == before.len() + after.len() {
            return Ok(());
        }
        let next = publish_on(&mut site.writer, base(at), &sections(&states[at]));
        match next {
            Ok(digests) => {
                count(&ends.published);
                at += 1;
                // Whoever is told of it can read it.
                let head = site.writer.read(revision::head).unwrap().unwrap();
                prop_assert_eq!(head.digests, digests);
            }
            Err(ChangeError::NotStored(NotPublished::NamedLater { .. })) => {
                count(&ends.later);
                return Ok(());
            }
            Err(ChangeError::NotStored(NotPublished::Unreadable(_))) => {
                count(&ends.refused);
                return Ok(());
            }
            Err(other) => return Err(TestCaseError::fail(format!("{other:?}"))),
        }
    }
}
