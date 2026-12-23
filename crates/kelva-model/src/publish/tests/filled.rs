//! A draft that takes several calls is published as a whole or not at all.

use std::cell::Cell;
use std::ops::Range;

use proptest::prelude::*;
use proptest::test_runner::TestRunner;

use super::stored::nobody_knows;
use super::*;
use crate::draft::filling::{Filled, Filler, NotFilled};
use crate::draft::tests::filling::{marked, partly};
use crate::draft::tests::{fields, unprepared};
use crate::draft::{RowChange, Source};
use crate::plan::Finding;
use crate::revision::tests::by_hand;

/// What it takes three calls to say is published as a whole, and is what a draft made by hand would have been.
#[test]
fn a_draft_that_was_filled_with_several_calls_is_published_as_the_state_that_was_wanted() {
    let fan = |number| json!({ "name": format!("Fan {number}") });
    let mut site = Site::empty();
    let of = |numbers: Range<u8>| {
        let rows = numbers.map(|number| (pt(number), fan(number)));
        json!({ "point": Value::Object(rows.collect()), "role": { "operator": { "rights": ["read"] } } })
    };
    site.head(None, &of(0..40));
    let filler = site.opens_to_fill(1, 25).unwrap();
    let mut filled = Ok(Filled::Partly(filler));
    let publisher = willing(&site);
    for points in [40..50, 50..60, 60..65] {
        let planned = publisher.plan(id(1)).unwrap();
        assert!(matches!(
            planned.plan.findings.first(),
            [Finding::BeingFilled { .. }]
        ));
        assert!(publisher.publishes(&site, &planned).is_err());
        filled = site.fills(partly(filled), points);
    }
    assert!(matches!(filled, Ok(Filled::Whole(_))));
    let planned = publisher.plan(id(1)).unwrap();
    assert!(planned.plan.findings.is_empty());
    assert!(publisher.publishes(&site, &planned).is_ok());
    let (named, sections) = head(&mut site);
    assert_eq!(named.revision, 2);
    assert_eq!(sections, documents(&of(0..65)));
    assert_eq!(state(&mut site, id(1)), State::Published(2));
}

/// What happens next to a draft that is being filled.
#[derive(Clone, Copy, Debug)]
enum Act {
    /// A call with so many new points.
    Call(u8),
    /// The same with one more change, which says nothing new.
    Refused(u8),
    /// The same, and SQLite fails in its last step. Nothing of it is stored.
    NobodyKnows(u8),
    /// The same, and it is stored although nobody knows it.
    StoredUnknown(u8),
    /// Somebody else edits the draft.
    Elsewhere,
    /// Somebody else takes the first change back.
    TakenBack,
    Publish,
    Discard,
    /// The node starts again.
    Restart,
}

fn acts() -> impl Strategy<Value = Vec<Act>> {
    let act = prop_oneof![
        12 => (1..4_u8).prop_map(Act::Call),
        1 => (0..3_u8).prop_map(Act::Refused),
        1 => (1..4_u8).prop_map(Act::NobodyKnows),
        2 => (1..4_u8).prop_map(Act::StoredUnknown),
        2 => Just(Act::Elsewhere),
        2 => Just(Act::TakenBack),
        4 => Just(Act::Publish),
        1 => Just(Act::Discard),
        1 => Just(Act::Restart),
    ];
    prop::collection::vec(act, 1..10)
}

/// How many of the cases have come to each end.
#[derive(Default)]
struct Ends {
    published: Cell<u32>,
    whole: Cell<u32>,
    discarded: Cell<u32>,
    left: Cell<u32>,
}

/// A draft without the mark has as many changes as it said, until somebody edits it, and one with the mark is never
/// published and never edited.
#[test]
fn no_run_of_calls_failures_and_calls_from_elsewhere_makes_a_part_the_whole() {
    let config = ProptestConfig {
        cases: 256,
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    let ends = Ends::default();
    let cases = (1..9_u8, acts());
    let run = TestRunner::new(config).run(&cases, |(said, acts)| {
        let end = one_run(said, &acts, &ends)?;
        end.set(end.get() + 1);
        Ok(())
    });
    run.unwrap();
    // So that this does not go quiet when the acts are other ones one day.
    let Ends {
        published,
        whole,
        discarded,
        left,
    } = &ends;
    let found = [published, whole, discarded, left].map(Cell::get);
    assert!(found.iter().all(|count| *count > 0), "{found:?}");
}

fn one_run<'a>(said: u8, acts: &[Act], ends: &'a Ends) -> Result<&'a Cell<u32>, TestCaseError> {
    let mut site = Site::empty();
    site.head(None, &json!({}));
    let total = usize::from(said);
    let mut filler = Some(site.opens_to_fill(1, total).unwrap());
    // How many changes of the filler are stored, and whether somebody else has added to them or taken one back.
    let (mut stored, mut is_edited) = (0, false);
    for act in acts {
        let next = stored..;
        let calls = |site: &mut Site, filler: Option<Filler>, count: u8| {
            filler.map(|filler| site.fills(filler, next.start..next.start + count))
        };
        let before = site.read(id(1)).unwrap();
        let is_whole = before.filling.is_none() && before.state == State::Open;
        let result: Option<(u8, Result<Filled, NotFilled>)> = match *act {
            Act::Call(count) => calls(&mut site, filler.take(), count).map(|it| (count, it)),
            Act::Refused(count) => filler.take().map(|filler| {
                let rows = (stored..stored + count).map(|it| (pt(it), true));
                // No point has that name, so there is nothing to take away.
                let rows: Vec<_> = rows.chain([(pt(200), false)]).collect();
                let name = fields(json!({ "name": "Fan" }));
                let changes = rows.iter().map(|(key, is_new)| RowChange {
                    record: "point",
                    key,
                    after: is_new.then_some(&name),
                    reason: None,
                });
                let (changes, by) = (changes.collect::<Vec<_>>(), site.by());
                let filled = filler.add(&mut site.writer, &changes, Source::Node, &by);
                assert!(filled.is_err());
                (count, filled)
            }),
            Act::NobodyKnows(count) => {
                let [fails, goes] = nobody_knows("model_draft_change");
                by_hand(&site.folder, &fails);
                let filled = calls(&mut site, filler.take(), count);
                by_hand(&site.folder, &goes);
                filled.map(|it| (count, it))
            }
            Act::StoredUnknown(count) => filler.take().map(|filler| {
                let filled = site.fills_unknown(&filler, stored..stored + count);
                if stored + count < said && before.state == State::Open {
                    // It was not the last one. All of it is there, and the draft is given up.
                    assert!(filled.is_err());
                    stored += count;
                }
                (count, filled)
            }),
            Act::Elsewhere | Act::TakenBack => {
                let step = match act {
                    Act::Elsewhere => {
                        let row = json!([["point", pt(100), { "name": "Pump" }]]);
                        site.try_change(before.at, &row)
                    }
                    _ => site.taking_back(before.at, 1),
                };
                if is_whole {
                    // The same edit a second time changes nothing.
                    if let Ok(step) = step {
                        site.store(&step).unwrap();
                        is_edited = true;
                    }
                } else if before.state == State::Open {
                    let refusal = unprepared(step);
                    prop_assert_eq!(refusal, DraftRefused::BeingFilled(marked(total)));
                }
                None
            }
            Act::Publish => {
                let publisher = willing(&site);
                let planned = publisher.plan(id(1));
                let done = planned.map(|planned| publisher.publishes(&site, &planned));
                let is_published = matches!(done, Ok(Ok(_)));
                if before.filling.is_some() && before.state == State::Open {
                    let refused =
                        matches!(done, Ok(Err(Refused::Plan(PlanRefused::NotValid { .. }))));
                    prop_assert!(refused, "{done:?}");
                }
                // One whose only change was taken back has nothing to publish.
                prop_assert!(!is_published || is_whole);
                prop_assert!(is_published || !is_whole || is_edited);
                None
            }
            Act::Discard => {
                if before.state == State::Open {
                    site.discard(before.at);
                }
                None
            }
            Act::Restart => {
                filler = None;
                site = site.after_a_restart();
                None
            }
        };
        match result {
            Some((count, Ok(filled))) => {
                stored += count;
                prop_assert_eq!(matches!(filled, Filled::Whole(_)), stored == said);
                if let Filled::Partly(more) = filled {
                    filler = Some(more);
                }
            }
            Some((_, Err(NotFilled { left, .. }))) => prop_assert_eq!(left, None),
            None => {}
        }
        let after = site.read(id(1)).unwrap();
        let here = site.first_page(id(1)).changes.len();
        match after.filling {
            Some(mark) => {
                prop_assert_eq!(mark, marked(total));
                prop_assert!(here < total && here == usize::from(stored));
                prop_assert!(!matches!(after.state, State::Published(_)));
            }
            None => prop_assert!(is_edited || here == total),
        }
    }
    let end = site.read(id(1)).unwrap();
    Ok(match (end.state, end.filling) {
        (State::Published(_), _) => &ends.published,
        (State::Open, None) => &ends.whole,
        (State::Discarded, _) => &ends.discarded,
        (State::Open, Some(_)) => &ends.left,
    })
}
