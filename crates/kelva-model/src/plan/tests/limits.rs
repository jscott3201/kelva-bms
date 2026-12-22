//! That no plan takes more memory than it may have, and that a site can still be changed when it is as large as it may be.

use super::*;
use crate::load::HEAVIEST_CALL;
use crate::revision::tests::by_hand;

/// What the head takes.
fn weight(site: &mut Site) -> usize {
    let weight = |moment: &Transaction<'_>| Base::read(moment)?.weight_with(&[]);
    site.writer.read(weight).unwrap()
}

/// So many points with this name.
fn points(count: u8, name: &str) -> Value {
    let points = (1..=count).map(|number| (pt(number), json!({ "name": name })));
    json!({ "point": points.collect::<Fields>() })
}

/// A site with so many fans, which is as large as a head may be, and has room for one call beside it.
fn full(count: u8) -> (Site, Rules) {
    let mut site = Site::empty();
    site.head(None, &points(count, "Fan"));
    let heaviest_head = weight(&mut site);
    let rules = Rules {
        heaviest_head,
        heaviest_load: heaviest_head + HEAVIEST_CALL,
        ..RULES
    };
    (site, rules)
}

impl Site {
    /// Plans a draft by these rules.
    fn plan_by(&mut self, rules: Rules, draft: DraftRef) -> Result<PlanToken, PlanRefused> {
        let plan = self.writer.read(|moment| plan_of(&rules, moment, draft.id));
        plan.map(|(plan, _)| plan.token)
    }

    /// Works out what is published for a plan by these rules.
    fn publish_by(&mut self, rules: Rules, plan: PlanToken) -> Result<ToPublish, PlanRefused> {
        self.writer
            .read(|moment| to_publish_of(&rules, moment, &plan))
    }
}

/// Also one that a node with another limit has let grow past it.
#[test]
fn a_head_at_its_limit_takes_changes_that_do_not_make_it_larger() {
    let of = |number: u8, row: Value| json!(["point", pt(number), row]);
    for past_it in [0, 1_000] {
        let (mut site, mut rules) = full(40);
        rules.heaviest_head -= past_it;
        let edits = (1..=40).map(|number| of(number, json!({ "name": "Fam" })));
        let removes = (1..=20).map(|number| of(number, Value::Null));
        for (number, changes) in (1..).zip([edits.collect::<Vec<_>>(), removes.collect()]) {
            let was = weight(&mut site);
            let draft = site.open(number);
            let draft = site.change(draft, &Value::Array(changes));
            let token = site.plan_by(rules, draft).unwrap();
            let what = site.publish_by(rules, token).unwrap();
            let head = what.base.number();
            publish_on(&mut site.writer, head, &what.sections).unwrap();
            assert!(weight(&mut site) <= was);
        }
    }
}

#[test]
fn a_draft_that_would_make_the_head_too_large_has_no_plan_and_the_refusal_says_by_how_much() {
    let (mut site, rules) = full(40);
    let draft = site.open(1);
    let draft = site.change(draft, &json!([["point", pt(41), { "name": "Fan" }]]));
    let refused = site.plan_by(rules, draft);
    let Err(PlanRefused::HeadTooLarge { by }) = refused else {
        panic!("{refused:?}");
    };
    let with = |more| Rules {
        heaviest_head: rules.heaviest_head + more,
        ..rules
    };
    let by_one = Err(PlanRefused::HeadTooLarge { by: 1 });
    assert_eq!(site.plan_by(with(by - 1), draft), by_one);
    assert!(site.plan_by(with(by), draft).is_ok());
}

/// The new row fits on the head of the plan, and not beside what somebody else has published since.
#[test]
fn a_plan_that_would_make_a_head_that_moved_too_large_is_not_published() {
    let (mut site, rules) = full(3);
    let draft = site.open(1);
    let device = text_id::<kind::Device>(1);
    let draft = site.change(draft, &json!([["device", device, { "name": "AHU" }]]));
    let roomy = Rules {
        heaviest_head: rules.heaviest_head + 2_000,
        ..rules
    };
    let token = site.plan_by(roomy, draft).unwrap();
    site.head(Some(1), &points(3, &"Fan".repeat(80)));
    let refused = site.publish_by(roomy, token);
    let is_refused = matches!(refused, Err(PlanRefused::HeadTooLarge { .. }));
    assert!(is_refused, "{refused:?}");
}

/// Nothing of the rows is read: one that is no JSON would be found then.
#[test]
fn a_plan_past_the_limit_is_refused_before_anything_is_built_and_says_by_how_much() {
    let (mut site, rules) = full(40);
    let draft = site.open(1);
    let draft = site.change(draft, &json!([["point", pt(1), { "name": "Blower" }]]));
    let texts = site.writer.read(|moment| draft::texts(moment, draft.id));
    let load = texts.unwrap().weight() + rules.heaviest_head;
    let with = |heaviest_load| Rules {
        heaviest_load,
        heaviest_head: load,
        ..rules
    };
    let token = site.plan_by(with(load), draft).unwrap();
    let too_large = PlanRefused::TooLarge { by: 3 };
    let refused = site.publish_by(with(load - 3), token);
    assert_eq!(refused, Err(too_large.clone()));
    let breaks = "UPDATE model_draft_change SET after = replace(after, ':', ';')";
    by_hand(&site.folder, breaks);
    assert_eq!(site.plan_by(with(load - 3), draft), Err(too_large));
}

/// The new head alone fits, and both together do not.
#[test]
fn a_plan_that_does_not_fit_beside_both_heads_is_made_again() {
    let (mut site, rules) = full(40);
    let draft = site.open(1);
    let draft = site.change(draft, &json!([["point", pt(1), { "name": "Fam" }]]));
    let rules = Rules {
        heaviest_load: rules.heaviest_head * 2,
        ..rules
    };
    let token = site.plan_by(rules, draft).unwrap();
    let mut theirs = points(40, "Fan");
    theirs["point"][pt(40)]["name"] = json!("Fam");
    site.head(Some(1), &theirs);
    let refused = site.publish_by(rules, token);
    let is_refused = matches!(refused, Err(PlanRefused::HeadsTooLarge { .. }));
    assert!(is_refused, "{refused:?}");
    let token = site.plan_by(rules, draft).unwrap();
    assert!(site.publish_by(rules, token).is_ok());
}

/// Both rows of each change are in memory, and its key is there with each list that a plan makes.
#[test]
fn a_draft_takes_what_was_read_and_what_is_to_be_and_the_key_of_each_row() {
    let (mut site, _) = full(1);
    let draft = site.open(1);
    let name = "n".repeat(crate::value::LONGEST_TEXT);
    let changes = json!([
        ["point", pt(1), { "name": "Blower" }],
        ["role", name, { "rights": [] }],
    ]);
    let draft = site.change(draft, &changes);
    let texts = site.writer.read(|moment| draft::texts(moment, draft.id));
    let rows = [
        r#"{"name":"Fan"}"#,
        r#"{"name":"Blower"}"#,
        r#"{"rights":[]}"#,
    ];
    let rows = rows.map(crate::load::weight).iter().sum::<usize>();
    let keys = [&pt(1), &name].map(|key| crate::load::beside_the_fields(key));
    assert_eq!(texts.unwrap().weight(), rows + keys.iter().sum::<usize>());
}

/// Of the older head every section that the draft touches is read, and not only the first one.
#[test]
fn every_section_of_the_older_head_that_a_draft_touches_counts() {
    let head = |says: &str| {
        json!({
            "point": { pt(1): { "name": says } },
            "point_meaning": { pt(1): { "class": says } },
        })
    };
    let mut site = Site::empty();
    site.head(None, &head("Fan"));
    let older = documents(&head("Fan"));
    let older = older.iter().filter(|it| it.text() != "{}");
    let older: usize = older.map(SectionDocument::weight).sum();
    let draft = site.open(1);
    let changes = json!([
        ["point", pt(2), { "name": "Pump" }],
        ["point_meaning", pt(2), { "class": "Pump" }],
    ]);
    let draft = site.change(draft, &changes);
    let token = site.plan(draft).token;
    site.head(Some(1), &head("Fam"));
    let texts = site.writer.read(|moment| draft::texts(moment, draft.id));
    let all = weight(&mut site) + older + texts.unwrap().weight();
    let with = |heaviest_load| Rules {
        heaviest_load,
        ..RULES
    };
    assert!(site.publish_by(with(all), token).is_ok());
    let too_large = PlanRefused::HeadsTooLarge { by: 1 };
    assert_eq!(site.publish_by(with(all - 1), token), Err(too_large));
}
