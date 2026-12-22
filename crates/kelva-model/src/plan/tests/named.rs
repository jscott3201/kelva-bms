//! That a plan is named by what it has shown, and that nothing else is published for it.

use super::*;
use crate::record::{ChangeClass, Field, FieldClass};
use crate::revision::tests::by_hand;

/// A site with a point, and a draft that gives it another name.
fn renamed() -> (Site, DraftRef) {
    let mut site = Site::empty();
    site.head(None, &json!({ "point": { pt(1): { "name": "Fan" } } }));
    let draft = site.open(1);
    let draft = site.change(draft, &json!([["point", pt(1), { "name": "Blower" }]]));
    (site, draft)
}

/// The plan has shown a new point. By now it is one that is there and gets another name.
#[test]
fn a_change_that_would_be_of_another_class_on_the_new_head_is_planned_again() {
    let (mut site, _) = renamed();
    let draft = site.open(2);
    let draft = site.change(draft, &json!([["point", pt(2), { "name": "Pump" }]]));
    let token = site.plan(draft).token;
    assert_eq!(token.classes.of(ChangeClass::Additive), 1);
    let theirs = json!({ "point": { pt(1): { "name": "Fan" }, pt(2): { "name": "Valve" } } });
    site.head(Some(1), &theirs);
    let refused = site.sections_for(&token);
    let is_refused = matches!(refused, Err(PlanRefused::SameRows { head: Some(2), .. }));
    assert!(is_refused, "{refused:?}");
    let token = site.plan(draft).token;
    let classes: Vec<_> = token.classes.iter().collect();
    assert_eq!(classes, [(ChangeClass::Label, 1)]);
    assert!(site.sections_for(&token).is_ok());
}

/// The same row, on a node of which an update has given the name of a point another class.
#[test]
fn a_change_that_counts_as_another_class_than_the_plan_showed_is_planned_again() {
    const FIELDS: &[Field] = &[Field {
        class: FieldClass::Configured(ChangeClass::Control),
        ..POINT.fields[0]
    }];
    const UPDATED: Rules = Rules {
        declared: &[Record {
            fields: FIELDS,
            ..POINT
        }],
        ..Rules::OF_THE_NODE
    };
    let (mut site, draft) = renamed();
    let token = site.plan(draft).token;
    let refused = site
        .writer
        .read(|moment| to_publish_of(&UPDATED, moment, &token));
    assert_eq!(refused, Err(PlanRefused::OtherClasses));
}

/// The backup has the draft from before the last edit. Somebody else has edited that one, and it has the same number.
#[test]
fn a_plan_from_before_a_restore_does_not_publish_what_was_drafted_since() {
    let (mut site, draft) = renamed();
    let mut restored = site.copy();
    let of = |name: &str| json!([["point", pt(1), { "name": name }]]);
    let seen = site.change(draft, &of("Exhaust fan"));
    let token = site.plan(seen).token;
    assert_eq!(restored.change(draft, &of("Supply fan")), seen);
    let refused = restored.sections_for(&token);
    assert_eq!(refused, Err(PlanRefused::OtherChanges));
}

/// It is as a node writes it, and says something else.
#[test]
fn a_change_that_is_altered_in_the_file_after_the_plan_is_not_published() {
    let (mut site, draft) = renamed();
    let token = site.plan(draft).token;
    let alters = "UPDATE model_draft_change SET after = '{\"name\":\"Heater\"}'";
    by_hand(&site.folder, alters);
    let refused = site.sections_for(&token);
    assert_eq!(refused, Err(PlanRefused::OtherChanges));
}
