//! What is in a plan, and what is not published.

use super::*;
use crate::record::{GRANT, ROLE};

/// Those of a node from before the points had a record.
const OF_AN_OLDER_NODE: Rules = Rules {
    declared: &[GRANT, ROLE],
    ..Rules::OF_THE_NODE
};

#[test]
fn a_change_that_was_taken_back_is_in_no_plan() {
    let mut site = Site::empty();
    site.head(None, &json!({ "point": { pt(1): { "name": "Fan" } } }));
    let draft = site.open(1);
    let changes = json!([
        ["point", pt(1), { "name": "Blower" }],
        ["point", pt(1), { "name": "Exhaust fan" }],
        ["point", pt(2), { "name": "Pump" }],
    ]);
    let draft = site.change(draft, &changes);
    let draft = site.take_back(draft, 2);
    let draft = site.take_back(draft, 3);
    let plan = site.plan(draft);
    let after: Vec<_> = plan.rows.iter().map(|row| row.after.clone()).collect();
    assert_eq!(after, [Some(fields(json!({ "name": "Blower" })))]);
    let draft = site.take_back(draft, 1);
    let plan = site.plan(draft);
    assert_eq!(plan.rows, []);
    assert!(plan.changes_nothing());
    let expected = format!(
        "{}, revision {}, on the site revision 1: \"Rename the fans\"\n\
         It changes nothing: the site configuration is already as the draft wants it.\n",
        draft.id, draft.revision
    );
    assert_eq!(plan.to_string(), expected);
    assert_eq!(
        site.sections_for(&plan.token),
        Err(PlanRefused::NothingToChange)
    );
}

/// With the records of the node only: no revision has a person or a site yet.
#[test]
fn an_id_and_a_word_that_nobody_can_check_are_listed() {
    let mut site = Site::empty();
    let draft = site.open(1);
    let mut all = grant(None);
    all["level_ceiling"] = json!("operator");
    all["ends_utc_us"] = json!(1);
    let changes = json!([
        ["grant", gt(1), all],
        ["grant", gt(2), grant(Some("operator"))],
        ["role", "operator", { "rights": ["read"] }],
        // It takes something away and says nothing.
        ["role", "guest", { "rights": [] }],
        ["role", "guest", null],
    ]);
    let draft = site.change(draft, &changes);
    let plan = site
        .writer
        .read(|moment| plan_of(&Rules::OF_THE_NODE, moment, draft.id));
    let (plan, _) = plan.unwrap();
    assert!(plan.findings.is_empty(), "{plan}");
    let places = plan.not_checked.first().iter().map(ToString::to_string);
    let of = |number, fields: &[&str]| {
        let fields = fields
            .iter()
            .map(|field| format!("grant \"{}\", {field}", gt(number)));
        fields.collect::<Vec<_>>()
    };
    let mut expected = of(
        1,
        &["given_by", "level_ceiling", "principal", "right", "scope"],
    );
    expected.extend(of(2, &["given_by", "principal", "scope"]));
    expected.push("role \"operator\", rights".to_owned());
    assert_eq!(places.collect::<Vec<_>>(), expected);
    assert!(
        site.writer
            .read(|moment| to_publish_of(&Rules::OF_THE_NODE, moment, &plan.token))
            .is_ok()
    );
}

/// The draft changes when the grant ends. Whoever accepts it accepts the grant with all that it names.
#[test]
fn what_nobody_can_check_is_listed_also_for_a_row_that_the_head_has() {
    let mut site = Site::empty();
    site.head(
        None,
        &json!({ "grant": { gt(1): grant(None), gt(2): grant(None) } }),
    );
    let draft = site.open(1);
    let mut ends = grant(None);
    ends["ends_utc_us"] = json!(1);
    let draft = site.change(draft, &json!([["grant", gt(1), ends]]));
    let places = site.plan(draft).not_checked;
    let places = places.first().iter().map(ToString::to_string);
    let expected = ["given_by", "principal", "right", "scope"];
    let expected = expected.map(|field| format!("grant \"{}\", {field}", gt(1)));
    assert_eq!(places.collect::<Vec<_>>(), expected);
}

/// The grant was right, and stays there without its scope.
#[test]
fn an_edit_that_takes_a_needed_field_away_is_a_finding_and_is_not_published() {
    let mut site = Site::empty();
    site.head(None, &json!({ "grant": { gt(1): grant(None) } }));
    let draft = site.open(1);
    let mut without = fields(grant(None));
    without.remove("scope");
    let draft = site.change(draft, &json!([["grant", gt(1), without]]));
    let plan = site.plan(draft);
    assert_eq!(
        codes(&plan.findings),
        [format!("grant \"{}\", scope missing", gt(1))]
    );
    let (head, findings) = (Some(1), plan.findings);
    assert_eq!(are_drafted(&findings), [true]);
    let answer = site.sections_for(&plan.token);
    assert_eq!(answer, Err(PlanRefused::NotValid { head, findings }));
}

/// It goes into the log, and names are in what people write.
#[test]
fn no_debug_form_of_a_plan_shows_what_somebody_wrote() {
    let mut site = Site::empty();
    site.head(None, &json!({ "point": { pt(1): { "name": "Fan" } } }));
    let mut drafts = [1, 2].map(|number| site.open(number));
    for draft in &mut drafts {
        *draft = site.change(*draft, &json!([["point", pt(1), { "name": "Fan of Ada" }]]));
    }
    let plan = site.plan(drafts[0]);
    let publish = site.sections_for(&plan.token).unwrap();
    assert_eq!(plan.other_drafts.drafts.first().len(), 1);
    let shown = format!("{plan:?} {:?} {publish:?}", plan.rows);
    assert!(shown.contains(&pt(1)), "{shown}");
    // It is in the title as well.
    assert!(!shown.to_lowercase().contains("fan"), "{shown}");
}

#[test]
fn each_refusal_says_what_is_in_the_way() {
    let mut rows = Listed::default();
    rows.extend([RowId {
        record: "point".to_owned(),
        key: "pt_1".to_owned(),
    }]);
    let mut findings = Listed::default();
    findings.extend(rows.first().iter().map(|row| {
        Finding::Row(RowFinding {
            place: Place {
                row: row.clone(),
                field: Some("name".to_owned()),
            },
            problem: Problem::Missing,
            is_drafted: true,
        })
    }));
    let (head, section) = (Some(2), Section::Drivers);
    let content = |reason| PlanRefused::Content {
        section,
        refused: DocumentRefused::Form(crate::canonical::Refused { reason, at: None }),
    };
    for (refusal, text) in [
        (
            PlanRefused::OtherHead(4),
            "the plan was made on another site revision 4 than this site has",
        ),
        (
            PlanRefused::SameRows { head, rows },
            "the head moved since the plan was made, and changed what the draft changes:\n  point \"pt_1\"\n",
        ),
        (
            PlanRefused::NotValid { head, findings },
            "the site configuration would not be valid on the present head:\n  \
             point \"pt_1\", name: it has to be there and is not (missing)\n",
        ),
        (
            content(Reason::TooLong),
            "nothing is wrong with a row, but the section drivers would have more than 8 MiB, which is the most \
             that one can have. Take some of the changes back, or split the draft and publish only a part of it, \
             or remove rows that the site no longer needs",
        ),
        (
            content(Reason::TooManyValues),
            "nothing is wrong with a row, but the section drivers would have more than 500000 values, which is the most \
             that one can have. Take some of the changes back, or split the draft and publish only a part of it, \
             or remove rows that the site no longer needs",
        ),
        (
            content(Reason::Null),
            "nothing is wrong with a row, but the section drivers cannot be published as a whole: \
             the document has a null: leave out what is not set",
        ),
        (
            PlanRefused::NothingToChange,
            "the site configuration is already as the draft wants it",
        ),
        (
            PlanRefused::OtherChanges,
            "the draft has changed since it was planned",
        ),
        (
            PlanRefused::OtherClasses,
            "the changes count as other ones since the node was updated: look at a new plan",
        ),
        (
            PlanRefused::TooLarge { by: 1 },
            "the site configuration and the changes together are 0.1 MB too large for a plan. Take some of the \
             changes back, or split the draft and publish only a part of it",
        ),
        (
            PlanRefused::HeadsTooLarge { by: 100_001 },
            "the head moved since the plan was made, and the changes and what they were planned on are 0.2 MB too \
             large to be put on it: plan the draft again",
        ),
        (
            PlanRefused::HeadTooLarge { by: 12_300_000 },
            "the site configuration would be 12.3 MB larger than the largest that a node can still change. Take \
             some of the changes back, or remove rows that the site no longer needs",
        ),
    ] {
        assert_eq!(refusal.to_string(), text);
    }
}

/// What did not change would hide what did.
#[test]
fn a_field_that_nobody_has_changed_is_not_shown() {
    let mut site = Site::empty();
    let fan = json!({ "name": "Fan", "unit": "DEG_C" });
    site.head(None, &json!({ "point": { pt(1): fan } }));
    let draft = site.open(1);
    let blower = json!({ "name": "Blower", "unit": "DEG_C" });
    let draft = site.change(draft, &json!([["point", pt(1), blower]]));
    let plan = site.plan(draft);
    let names = plan.rows[0].fields().map(|field| field.name.to_owned());
    assert_eq!(names.collect::<Vec<_>>(), ["name"]);
    assert!(!plan.to_string().contains("unit"), "{plan}");
}

/// The draft was begun on a node that knew the record. This one does not, so nobody can say what its rows would do.
#[test]
fn a_draft_with_a_record_that_this_node_does_not_know_is_not_published() {
    let mut site = Site::empty();
    let draft = site.open(1);
    let changes = json!([
        ["point", pt(1), { "name": "Fan" }],
        ["role", "guest", { "rights": [] }],
    ]);
    let draft = site.change(draft, &changes);
    let plan = site
        .writer
        .read(|moment| plan_of(&OF_AN_OLDER_NODE, moment, draft.id));
    let (plan, _) = plan.unwrap();
    assert_eq!(
        codes(&plan.findings),
        [format!("point \"{}\" no_such_record", pt(1))]
    );
    assert_eq!(are_drafted(&plan.findings), [true]);
    let answer = site
        .writer
        .read(|moment| to_publish_of(&OF_AN_OLDER_NODE, moment, &plan.token));
    let (head, findings) = (None, plan.findings);
    assert_eq!(answer, Err(PlanRefused::NotValid { head, findings }));
}

/// The head has rows of it as well. Nobody has changed them since the author read them, and nothing is said twice.
#[test]
fn a_draft_with_a_record_that_this_node_does_not_know_shows_what_the_head_has_of_it() {
    let points =
        |two: &str| json!({ "point": { pt(1): { "name": "Fan" }, pt(2): { "name": two } } });
    let mut site = Site::empty();
    site.head(None, &points("Pump"));
    let draft = site.open(1);
    let changes = json!([
        ["point", pt(1), { "name": "Blower" }],
        ["point", pt(2), null],
        ["point", pt(3), { "name": "Valve" }],
    ]);
    let draft = site.change(draft, &changes);
    let plan = site
        .writer
        .read(|moment| plan_of(&OF_AN_OLDER_NODE, moment, draft.id));
    let (plan, _) = plan.unwrap();
    let rows: String = plan.rows.iter().map(ToString::to_string).collect();
    let expected = format!(
        "~ changed point \"{}\", \"Fan\"\n    name: \"Fan\" -> \"Blower\"\n\
         - removed point \"{}\", \"Pump\"\n    name: \"Pump\" -> nothing\n\
         + new point \"{}\", \"Valve\"\n    name: nothing -> \"Valve\"\n",
        pt(1),
        pt(2),
        pt(3)
    );
    assert_eq!(rows, expected);
    let mut found = codes(&plan.findings);
    found.sort_unstable();
    let expected = [1, 2, 3].map(|number| format!("point \"{}\" no_such_record", pt(number)));
    assert_eq!(found, expected);
    assert_eq!(are_drafted(&plan.findings), [true; 3]);

    // Somebody else has changed one of them, on a node that knows it.
    site.head(Some(1), &points("Second pump"));
    let answer = site
        .writer
        .read(|moment| to_publish_of(&OF_AN_OLDER_NODE, moment, &plan.token));
    let (head, mut rows) = (Some(2), Listed::default());
    rows.extend([plan.rows[1].row.clone()]);
    assert_eq!(answer, Err(PlanRefused::SameRows { head, rows }));
}
