//! A draft that is still being filled: it has a finding, and no publish takes it before it is whole.

use super::*;
use crate::draft::filling::Filled;
use crate::draft::tests::filling::{marked, partly};

/// The finding of the draft number 1 with this many changes of `said`.
fn finding(here: usize, said: usize) -> Finding {
    let filling = marked(said);
    Finding::BeingFilled { here, filling }
}

/// What a publish on the head with this number says of the draft number 1 with this many changes of 3.
fn not_whole(head: u64, here: usize) -> PlanRefused {
    let (head, mut findings) = (Some(head), Listed::default());
    findings.extend([finding(here, 3)]);
    PlanRefused::NotValid { head, findings }
}

#[test]
fn a_draft_that_is_not_whole_has_a_finding_with_both_numbers_before_all_others() {
    let mut site = Site::empty();
    // The point that the meaning is of is not there, so there is another finding.
    site.head(
        None,
        &json!({ "point_meaning": { pt(9): { "class": "Fan" } } }),
    );
    let mut filler = site.opens_to_fill(1, 3).unwrap();
    // Also one of which nothing is here yet.
    for here in 0..3_u8 {
        let draft = site.read(id(1)).unwrap().at;
        let plan = site.plan(draft);
        let first = &plan.findings.first()[0];
        assert_eq!(*first, finding(here.into(), 3));
        let codes = codes(&plan.findings);
        assert_eq!(codes[0], "being_filled");
        assert_eq!(codes.len(), 2, "{codes:?}");
        let refused = site.sections_for(&plan.token).unwrap_err();
        assert_eq!(refused, not_whole(1, here.into()));
        let says = format!(
            "the draft is still being filled by a rollback of the site revisions 2 to 4, and {here} of 3 changes are \
             here. If nothing fills it any more, discard it and begin again (being_filled)"
        );
        assert_eq!(first.to_string(), says);
        let text = plan.to_string();
        assert!(text.contains(&says), "{text}");
        assert!(!text.contains("It changes nothing"), "{text}");
        if here < 2 {
            filler = partly(site.fills(filler, here..here + 1));
        }
    }
    // Whole, it has the other finding alone. Somebody who has the plan from before does not publish it with that.
    let old = site.read(id(1)).unwrap().at;
    let old = site.plan(old).token;
    let Ok(Filled::Whole(draft)) = site.fills(filler, 2..3) else {
        panic!("it is not whole");
    };
    let row = format!("point_meaning \"{}\"", pt(9));
    let found = codes(&site.plan(draft).findings);
    assert!(
        matches!(&found[..], [one] if one.starts_with(&row)),
        "{found:?}"
    );
    assert!(site.sections_for(&old).is_err());
}

/// However many other findings there are.
#[test]
fn the_finding_of_a_draft_that_is_not_whole_is_named_when_there_are_more_than_are_shown() {
    let mut site = Site::empty();
    let meanings = (0..120).map(|number| (pt(number), json!({ "class": "Fan" })));
    let meanings = Value::Object(meanings.collect());
    site.head(None, &json!({ "point_meaning": meanings }));
    let _left = site.opens_to_fill(1, 3).unwrap();
    let draft = site.read(id(1)).unwrap().at;
    let findings = site.plan(draft).findings;
    assert_eq!(findings.first().len(), Listed::<Finding>::MOST);
    assert_eq!(findings.more(), 21);
    assert_eq!(findings.first()[0], finding(0, 3));
}

/// Nobody can take a change of it back, or read a row of it again. So whoever publishes it hears of that and of nothing
/// else.
#[test]
fn a_publish_of_a_draft_that_is_not_whole_says_so_before_anything_about_its_rows() {
    let mut site = Site::empty();
    site.head(None, &json!({ "point": { pt(1): { "name": "Fan" } } }));
    let filler = site.opens_to_fill(1, 3).unwrap();
    let _more = site.fills(filler, 5..7).unwrap();
    let draft = site.read(id(1)).unwrap().at;
    let token = site.plan(draft).token;
    let small = Rules {
        heaviest_load: 1,
        ..RULES
    };
    let publish = |moment: &Transaction<'_>| to_publish_of(&small, moment, &token);
    assert_eq!(site.writer.read(publish).unwrap_err(), not_whole(1, 2));
    // Somebody else has published one of its rows since the plan.
    site.head(Some(1), &json!({ "point": { pt(5): { "name": "Pump" } } }));
    assert_eq!(site.sections_for(&token).unwrap_err(), not_whole(2, 2));
}

#[test]
fn a_draft_that_is_not_whole_is_named_in_the_plan_of_another_one_and_blocks_nothing() {
    let mut site = Site::empty();
    site.head(None, &json!({ "point": { pt(1): { "name": "Fan" } } }));
    let filler = site.opens_to_fill(1, 3).unwrap();
    let _more = site.fills(filler, 5..7).unwrap();
    let draft = site.open(2);
    let draft = site.change(draft, &json!([["point", pt(5), { "name": "Pump" }]]));
    let plan = site.plan(draft);
    let [other] = plan.other_drafts.drafts.first() else {
        panic!("{:?}", plan.other_drafts);
    };
    let rows = other.rows.first().iter().map(|row| row.key.clone());
    assert_eq!((other.draft, rows.collect()), (id(1), vec![pt(5)]));
    assert_eq!(other.title.as_deref(), Some("Roll back"));
    assert!(site.sections_for(&plan.token).is_ok());
}
