//! A draft that is still being filled: it has a finding, and no publish takes it before it is whole.

use super::*;
use crate::draft::filling::Filled;
use crate::draft::tests::filling::{marked, partly};

/// The finding of the draft number 1 with this many changes of `said`.
fn finding(here: usize, said: usize) -> Finding {
    let filling = marked(said);
    Finding::BeingFilled { here, filling }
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
        let (head, findings) = (Some(1), plan.findings.clone());
        assert_eq!(refused, PlanRefused::NotValid { head, findings });
        let says = format!(
            "the draft is still being filled by a rollback of the site revisions 2 to 4, and {here} of 3 changes are \
             here. If nothing fills it any more, discard it and begin again (being_filled)"
        );
        assert_eq!(first.to_string(), says);
        let text = plan.to_string();
        assert!(text.contains(&says), "{text}");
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
