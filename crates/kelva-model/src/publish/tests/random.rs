//! Random acts of others between a plan and its publish.

use std::collections::BTreeMap;

use proptest::prelude::*;
use proptest::test_runner::TestRunner;
use serde_json::Map;

use super::*;
use crate::draft::{DraftRef, NotAChange};
use crate::revision::tests::by_hand;

/// The name of each point. One without a name is not there.
type Names = BTreeMap<u8, u8>;

/// What somebody does: which act, on which point, and with which name.
type Act = (u8, u8, u8);

fn records(names: &Names) -> Value {
    let rows = names.iter();
    let rows = rows.map(|(point, name)| (pt(*point), json!({ "name": format!("Fan {name}") })));
    of_points(rows.collect())
}

/// A record without a row is in no section.
fn of_points(rows: Map<String, Value>) -> Value {
    if rows.is_empty() {
        return json!({});
    }
    json!({ "point": rows })
}

fn at(site: &mut Site) -> DraftRef {
    site.writer
        .read(|moment| draft::read(moment, id(1)))
        .unwrap()
        .at
}

/// Does it when it can be done: an edit that changes nothing is none.
fn act(site: &mut Site, heads: &mut Names, (act, point, name): Act) {
    let draft = at(site);
    match act {
        // The author edits, or takes the last change back.
        0 | 1 => {
            let row = (name < 3).then(|| json!({ "name": format!("Fan {name}") }));
            let step = site.try_change(draft, &json!([["point", pt(point), row]]));
            match step {
                Ok(step) => drop(site.store(&step).unwrap()),
                Err(DraftRefused::Change {
                    why: NotAChange::Nothing | NotAChange::RowMoved { .. },
                    ..
                }) => {}
                Err(refused) => panic!("{refused:?}"),
            }
        }
        2 => {
            let mut changes = site.first_page(draft.id).changes.into_iter().rev();
            if let Some(last) = changes.find(|it| it.taken_back.is_none()) {
                site.take_back(draft, last.ordinal);
            }
        }
        // Somebody else publishes, or alters the draft in the file.
        3 | 4 => {
            if name < 3 {
                heads.insert(point, name);
            } else {
                heads.remove(&point);
            }
            publishes(site, records(heads))();
        }
        _ => by_hand(
            &site.folder,
            &format!(
                "UPDATE model_draft_change SET at_utc_us = at_utc_us + 1 WHERE ordinal = {name}"
            ),
        ),
    }
}

/// Whatever others do between the plan and the publish, also when somebody publishes while the subsystems are asked.
#[test]
fn what_is_published_is_what_the_plan_showed_or_nothing_is() {
    let config = ProptestConfig {
        cases: 200,
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    let acts = |most| prop::collection::vec((0..6_u8, 1..5_u8, 0..4_u8), 0..most);
    let publishes_too = prop::option::of((1..5_u8, 0..3_u8));
    // A copy that is put back, and most of what comes after the plan, refuse the publish. So there is less of these.
    let restored = prop::bool::weighted(0.25);
    let cases = (acts(8), acts(3), acts(2), restored, publishes_too);
    let ends = std::cell::Cell::new([0_u32; 2]);
    let run = TestRunner::new(config).run(&cases, |(before, after, then, is_restored, last)| {
        let mut site = Site::empty();
        let mut heads: Names = (1..4).map(|point| (point, 0)).collect();
        site.head(None, &records(&heads));
        site.open(1);
        before
            .into_iter()
            .for_each(|it| act(&mut site, &mut heads, it));
        let old = (site.copy(), heads.clone());
        after.iter().for_each(|it| act(&mut site, &mut heads, *it));
        let planned = willing(&site).plan(id(1)).unwrap();
        if is_restored {
            (site, heads) = old;
        }
        then.into_iter()
            .for_each(|it| act(&mut site, &mut heads, it));

        let was = head(&mut site).1;
        let does = last.map(|(point, name)| {
            heads.insert(point, name);
            publishes(&site, records(&heads))
        });
        let (part, asked) = meanwhile(does.into_iter().collect());
        let published = publisher(&site, vec![part]).publishes(&site, &planned);
        let mut ended = ends.get();
        ended[usize::from(published.is_ok())] += 1;
        ends.set(ended);
        let Ok(published) = published else {
            let is_asked = last.is_some() && asked.load(Ordering::SeqCst) > 0;
            let theirs = if is_asked {
                documents(&records(&heads))
            } else {
                was
            };
            prop_assert_eq!(head(&mut site).1, theirs);
            prop_assert_eq!(state(&mut site, id(1)), State::Open);
            let mut entries = site.entries().into_iter();
            prop_assert!(entries.all(|(kind, ..)| kind != "model.revision.published"));
            return Ok(());
        };
        // Every row that the plan showed is as it showed it, before and after, and no other row has changed.
        let points = records(&heads)["point"].as_object().cloned();
        let mut points = points.unwrap_or_default();
        for row in &planned.plan.rows {
            let before = points.remove(&row.row.key);
            prop_assert_eq!(before, row.before.clone().map(Value::Object));
            if let Some(after) = row.after.clone() {
                points.insert(row.row.key.clone(), Value::Object(after));
            }
        }
        prop_assert_eq!(head(&mut site).1, documents(&of_points(points)));
        prop_assert_eq!(published.what.classes(), planned.plan.token.classes);
        let changes = site.writer.read(|moment| draft::digest(moment, id(1)));
        prop_assert_eq!(changes.unwrap(), planned.plan.token.changes);
        Ok(())
    });
    run.unwrap();
    // So that this does not go quiet one day.
    assert!(
        ends.get().iter().all(|count| *count > 20),
        "{:?}",
        ends.get()
    );
}
