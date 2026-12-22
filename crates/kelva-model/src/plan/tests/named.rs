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

/// The name and the unit of a point, in these classes.
const fn fields_of(name: ChangeClass, unit: ChangeClass) -> [Field; 2] {
    [
        Field {
            class: FieldClass::Configured(name),
            ..POINT.fields[0]
        },
        Field {
            class: FieldClass::Configured(unit),
            ..POINT.fields[6]
        },
    ]
}

/// A node on which an update has given the name another class.
const OTHER: &[Record] = &[Record {
    fields: &fields_of(ChangeClass::Control, ChangeClass::ReadBehaviour),
    ..POINT
}];

/// And one on which it has given each of the two that of the other one.
const SWAPPED: &[Record] = &[Record {
    fields: &fields_of(ChangeClass::ReadBehaviour, ChangeClass::Label),
    ..POINT
}];

/// The same rows on another node. When two classes were swapped there are as many rows of each as before.
#[test]
fn a_row_that_counts_as_another_class_than_the_plan_showed_is_planned_again() {
    let (mut site, draft) = renamed();
    let two = json!({ "point": { pt(1): { "name": "Fan" }, pt(2): { "name": "Pump" } } });
    site.head(Some(1), &two);
    let measured = json!([["point", pt(2), { "name": "Pump", "unit": "K" }]]);
    let draft = site.change(draft, &measured);
    let token = site.plan(draft).token;
    let counts: Vec<_> = token.classes.iter().collect();
    let expected = [ChangeClass::Label, ChangeClass::ReadBehaviour].map(|class| (class, 1));
    assert_eq!(counts, expected);
    let mut publish = |declared, token: &PlanToken| {
        let rules = Rules { declared, ..RULES };
        let what = |moment: &Transaction<'_>| to_publish_of(&rules, moment, token);
        site.writer.read(what).map(|what| what.draft)
    };
    assert_eq!(publish(ALL, &token), Ok(draft));
    let refused = Err(PlanRefused::OtherClasses);
    assert_eq!(publish(OTHER, &token), refused);
    assert_eq!(publish(SWAPPED, &token), refused);
    // Whoever asks for it says that no row has a class.
    let token = PlanToken {
        classes: std::iter::empty::<Classes>().collect(),
        ..token
    };
    assert_eq!(publish(ALL, &token), refused);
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
