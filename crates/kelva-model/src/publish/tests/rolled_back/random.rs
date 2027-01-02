//! Any run of publications and any range of them, held against a site that is a map of rows.

use std::cell::Cell;
use std::collections::BTreeMap;

use proptest::prelude::*;
use proptest::test_runner::{RngSeed, TestRunner};

use super::*;
use crate::draft::NotAChange;
use crate::revision::tests::by_hand;

/// The rows of a site: the record and the key of each, and what it says.
type State = BTreeMap<(&'static str, String), Value>;

/// Which row, and what it is to say. The last of the values takes it away.
type Edit = (usize, usize);

/// What somebody does before the rollback.
#[derive(Clone, Debug)]
enum Act {
    /// A draft with these edits, one after the other. It can put back what it has changed itself.
    Publishes(Vec<Edit>),
    /// Two people have read the same head and make the same edits, the second one this one as well. Whoever is second
    /// changes rows that are so already.
    BothPublish(Vec<Edit>, Edit),
}

fn acts() -> impl Strategy<Value = Vec<Act>> {
    let edit = || (0..ROWS, 0..4_usize);
    let edits = || prop::collection::vec(edit(), 1..4);
    let act = prop_oneof![
        3 => edits().prop_map(Act::Publishes),
        1 => (edits(), edit()).prop_map(|(edits, more)| Act::BothPublish(edits, more)),
    ];
    prop::collection::vec(act, 2..9)
}

const ROWS: usize = 6;

fn row(number: usize) -> (&'static str, String) {
    match number {
        0 => ("point", pt(1)),
        1 => ("role", "operator".to_owned()),
        2 => ("role", "guest".to_owned()),
        _ => ("grant", gt(number as u8)),
    }
}

/// `None` takes the row away.
fn value(record: &str, number: usize) -> Option<Value> {
    if number == 3 {
        return None;
    }
    let name = ["Fan", "Pump", "Valve"][number];
    let right = ["read", "command", "publish"][number];
    let role = [Some("operator"), Some("guest"), None][number];
    Some(match record {
        "point" => named(name),
        "role" => json!({ "rights": [right] }),
        _ => grant(role),
    })
}

/// Whether every grant is of a role that is there. Nothing else can be wrong with these rows.
fn is_right(state: &State) -> bool {
    let roles = state.values().filter_map(|row| row.get("role"));
    let mut roles = roles.map(|role| role.as_str().unwrap().to_owned());
    roles.all(|role| state.contains_key(&("role", role)))
}

fn records(state: &State) -> Value {
    let mut records: BTreeMap<&str, BTreeMap<&str, &Value>> = BTreeMap::new();
    for ((record, key), row) in state {
        records.entry(record).or_default().insert(key, row);
    }
    json!(records)
}

/// The changes that take the revisions back, and what is left out.
type Expected = (BTreeMap<RowId, Option<Value>>, Vec<LeftOut>);

/// The same rules once more, on whole states: `states[n]` is the site as the revision `n` has it.
fn expected(states: &[State], first: usize, last: usize) -> Expected {
    let head = states.len() - 1;
    let (mut goes_back, mut left_out) = (BTreeMap::new(), Vec::new());
    for number in 0..ROWS {
        let name = row(number);
        let at = |revision: usize| states[revision].get(&name);
        if at(first - 1) == at(last) || at(head) == at(first - 1) {
            continue;
        }
        let row = RowId {
            record: name.0.to_owned(),
            key: name.1.clone(),
        };
        if at(head) == at(last) {
            goes_back.insert(row, at(first - 1).cloned());
        } else {
            let mut after = (last + 1..=head).rev();
            let changed_in = after.find(|it| at(*it) != at(it - 1)).unwrap() as u64;
            left_out.push(LeftOut { row, changed_in });
        }
    }
    left_out.sort();
    (goes_back, left_out)
}

/// Opens a draft with these edits. Gives what the site is when it is published on a site like this.
fn drafted(node: &mut Node, state: &State, edits: &[Edit]) -> (DraftId, State) {
    let (draft, mut state) = (node.next(), state.clone());
    let mut at = node.site.open(node.drafts);
    for (number, value_of) in edits {
        let name = row(*number);
        let after = value(name.0, *value_of);
        match node.site.try_change(at, &json!([[name.0, name.1, after]])) {
            Ok(step) => at = node.site.store(&step).unwrap(),
            Err(DraftRefused::Change {
                why: NotAChange::Nothing,
                ..
            }) => continue,
            Err(refused) => panic!("{refused:?}"),
        }
        match after {
            Some(after) => drop(state.insert(name, after)),
            None => drop(state.remove(&name)),
        }
    }
    (draft, state)
}

/// Publishes the draft when something comes of it, and nothing is wrong with that.
fn goes_on(node: &mut Node, states: &mut Vec<State>, (draft, then): (DraftId, State)) {
    let planned = node.publisher.plan(draft).unwrap();
    let is_right = is_right(&then);
    assert_eq!(planned.plan.findings.is_empty(), is_right);
    if !is_right || Some(&then) == states.last() {
        return;
    }
    let published = node.publisher.publishes(&node.site, &planned).unwrap();
    assert_eq!(published.revision.revision(), states.len() as u64);
    states.push(then);
}

/// How often each of these came out.
#[derive(Default)]
struct Ends {
    nothing_left: Cell<u32>,
    published: Cell<u32>,
    not_valid: Cell<u32>,
    left_out: Cell<u32>,
    /// A draft since then has a change of a row that was so already or that it put back.
    in_vain: Cell<u32>,
}

#[test]
fn a_rollback_takes_back_what_the_rules_say_and_names_the_rest() {
    any_run_is_rolled_back_by_the_rules(false);
}

#[test]
fn a_rollback_goes_by_the_same_rules_when_somebody_has_altered_a_draft_by_hand() {
    any_run_is_rolled_back_by_the_rules(true);
}

/// Tries 50 cases, and up to 100 more while an end is missing. In each of them somebody has altered one of the drafts, or in
/// none.
fn any_run_is_rolled_back_by_the_rules(is_altered: bool) {
    let mut config = ProptestConfig {
        cases: 50,
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    // With one seed for both tests, they would try the same publications.
    if let (true, RngSeed::Fixed(seed)) = (is_altered, &mut config.rng_seed) {
        *seed = !*seed;
    }
    // As many steps to a small case as 100 cases would have, unless somebody has set another number.
    if config.max_shrink_iters == u32::MAX {
        config.max_shrink_iters = 400;
    }
    let ends = Ends::default();
    let index = any::<prop::sample::Index>;
    // Often the first revision alone, which has brought what most grants need.
    let range = prop_oneof![
        3 => (index(), index()).prop_map(Some),
        1 => Just(None),
    ];
    // The last one is which of the drafts somebody has altered.
    let any_case = (acts(), range, index());
    let mut runner = TestRunner::new(config.clone());
    // So that this does not go quiet one day, each end has to come. The rarest comes in one case of seven, and 50 cases
    // are without one of them once in about 2,000 runs. Then 50 more are tried, and once more 50.
    let mut found = [0; 5];
    for _ in 0..3 {
        let run = runner.run(&any_case, |(acts, range, altered)| {
            one_run(&acts, range, is_altered.then_some(altered), &ends)
        });
        run.unwrap();
        let Ends {
            nothing_left,
            published,
            not_valid,
            left_out,
            in_vain,
        } = &ends;
        found = [nothing_left, published, not_valid, left_out, in_vain].map(Cell::get);
        if found.iter().all(|count| *count > 0) {
            return;
        }
        runner = TestRunner::new_with_rng(config.clone(), runner.new_rng());
    }
    panic!("{found:?}");
}

fn one_run(
    acts: &[Act],
    range: Option<(prop::sample::Index, prop::sample::Index)>,
    altered: Option<prop::sample::Index>,
    ends: &Ends,
) -> Result<(), TestCaseError> {
    let mut node = Node::after(&[]);
    let mut states = vec![State::new()];
    // Both roles come first, so that there are grants of them.
    let roles = Act::Publishes(vec![(1, 0), (2, 0)]);
    for act in [&roles].into_iter().chain(acts) {
        let head = states.last().unwrap().clone();
        match act {
            Act::Publishes(edits) => {
                let draft = drafted(&mut node, &head, edits);
                goes_on(&mut node, &mut states, draft);
            }
            Act::BothPublish(edits, more) => {
                let mine = drafted(&mut node, &head, edits);
                let both: Vec<_> = edits.iter().chain([more]).copied().collect();
                let theirs = drafted(&mut node, &head, &both);
                goes_on(&mut node, &mut states, mine);
                // The rows that they have not changed are those that the head has by now.
                goes_on(&mut node, &mut states, theirs);
            }
        }
    }
    let head = states.len() - 1;
    let [one, other] = range.map_or([1, 1], |(one, other)| {
        [one, other].map(|it| it.index(head) + 1)
    });
    let (first, last) = (one.min(other), one.max(other));
    let count = |cell: &Cell<u32>| cell.set(cell.get() + 1);
    if is_any_in_vain(&mut node, &states, last) {
        count(&ends.in_vain);
    }
    if let Some(altered) = altered {
        let number = altered.index(head) + 1;
        let sets = "UPDATE model_draft SET title = 'a' || char(10) || 'b' WHERE site_revision";
        by_hand(&node.site.folder, &format!("{sets} = {number}"));
    }

    let (goes_back, left_out) = expected(&states, first, last);
    let back = node.rolls_back(first as u64, last as u64).unwrap();
    prop_assert_eq!(&back.left_out, &left_out);
    if !left_out.is_empty() {
        count(&ends.left_out);
    }
    prop_assert_eq!(back.draft.is_none(), goes_back.is_empty());
    let Some(draft) = back.draft else {
        count(&ends.nothing_left);
        return Ok(());
    };
    let changes = node.site.first_page(draft.id).changes.into_iter();
    let changes = changes.map(|it| (it.row, it.after.map(Value::Object)));
    prop_assert_eq!(&changes.collect::<BTreeMap<_, _>>(), &goes_back);

    let mut then = states[head].clone();
    for number in 0..ROWS {
        let name = row(number);
        let (record, key) = (name.0.to_owned(), name.1.clone());
        match goes_back.get(&RowId { record, key }) {
            Some(Some(row)) => drop(then.insert(name, row.clone())),
            Some(None) => drop(then.remove(&name)),
            None => {}
        }
    }
    let published = node.publishes_draft(draft.id);
    if is_right(&then) {
        prop_assert!(published.is_ok(), "{published:?}");
        prop_assert!(node.says(&records(&then)));
        count(&ends.published);
    } else {
        let is_refused = matches!(published, Err(Refused::Plan(PlanRefused::NotValid { .. })));
        prop_assert!(is_refused, "{published:?}");
        count(&ends.not_valid);
    }
    Ok(())
}

/// Whether a draft that became a later revision has a change that did nothing to its row.
fn is_any_in_vain(node: &mut Node, states: &[State], last: usize) -> bool {
    let reader = Connection::open(node.site.folder.file()).unwrap();
    let sql = "SELECT site_revision, key FROM model_draft_change JOIN model_draft ON draft = id \
         WHERE site_revision > ?";
    let mut query = reader.prepare(sql).unwrap();
    let changes = query.query_map([last as i64], |row| {
        Ok((row.get::<_, i64>(0)?, row.get(1)?))
    });
    let mut changes = changes.unwrap().map(Result::unwrap);
    changes.any(|(revision, key): (i64, String)| {
        let at = |revision: usize| {
            let mut rows = states[revision].iter();
            rows.find(|((_, it), _)| *it == key).map(|(_, row)| row)
        };
        at(revision as usize) == at(revision as usize - 1)
    })
}
