//! That a rollback takes back what it says it does and nothing else, and never without a word.

mod claim;
mod large;
mod measured;
mod random;
mod refused;
mod since;

use std::thread;

use kelva_base::id::kind;
use rusqlite::Connection;

use super::place::until_waiting;
use super::*;
use crate::draft::Source;
use crate::draft::tests::fields;
use crate::plan::Finding;
use crate::rollback::LeftOut;
use crate::rows::RowId;

/// A node whose site configuration is published draft by draft.
struct Node {
    site: Site,
    publisher: Publisher,
    /// How many ids of drafts were given out.
    drafts: u8,
}

impl Node {
    /// One in which each of these lists of changes became a site revision, the first one the revision 1.
    fn after(revisions: &[Value]) -> Self {
        let site = Site::empty();
        let publisher = willing(&site);
        let mut node = Self {
            site,
            publisher,
            drafts: 0,
        };
        for changes in revisions {
            node.publishes(changes);
        }
        node
    }

    fn next(&mut self) -> DraftId {
        self.drafts += 1;
        id(self.drafts)
    }

    /// An open draft with these changes: each the record, the key, and the row or `null` for one that goes.
    fn drafts(&mut self, changes: &Value) -> DraftId {
        let draft = self.next();
        let opened = self.site.open(self.drafts);
        self.site.change(opened, changes);
        draft
    }

    fn publishes_draft(&self, draft: DraftId) -> Result<Published, Refused> {
        let planned = self.publisher.plan(draft)?;
        self.publisher.publishes(&self.site, &planned)
    }

    fn publishes(&mut self, changes: &Value) {
        let draft = self.drafts(changes);
        self.publishes_draft(draft).unwrap();
    }

    fn rolls_back(&mut self, first: u64, last: u64) -> Result<RolledBack, NotRolledBack> {
        let (draft, by) = (self.next(), self.site.by().actor);
        roll_back(&self.publisher, &by, draft, first, last)
    }

    /// Rolls back, publishes the draft, and gives what was left out.
    fn is_rolled_back(&mut self, first: u64, last: u64) -> Vec<LeftOut> {
        let RolledBack { draft, left_out } = self.rolls_back(first, last).unwrap();
        self.publishes_draft(draft.unwrap().id).unwrap();
        left_out
    }

    /// What a draft does to each row, in the order of its changes.
    fn drafted(&mut self, draft: DraftId) -> Value {
        let changes = self.site.first_page(draft).changes.into_iter();
        let changes = changes.map(|it| json!([it.row.record, it.row.key, it.after]));
        changes.collect()
    }

    fn says(&mut self, records: &Value) -> bool {
        head(&mut self.site).1 == documents(records)
    }
}

pub(super) fn roll_back(
    publisher: &Publisher,
    by: &Actor,
    draft: DraftId,
    first: u64,
    last: u64,
) -> Result<RolledBack, NotRolledBack> {
    publisher.roll_back(&RollBack {
        first,
        last,
        draft,
        title: "Fans as before",
        by,
        source: Source::CommandLine,
        operation: Some("site.roll_back"),
    })
}

fn point(number: u8, name: &str) -> Value {
    json!(["point", pt(number), { "name": name }])
}

fn no_point(number: u8) -> Value {
    json!(["point", pt(number), null])
}

fn role(name: &str, right: &str) -> Value {
    json!(["role", name, { "rights": [right] }])
}

fn grant_of(number: u8, role: &str) -> Value {
    json!(["grant", gt(number), grant(Some(role))])
}

fn named(name: &str) -> Value {
    json!({ "name": name })
}

/// Two points of this name each, and a role. Then a point gets another name, one goes, and one comes with what it means.
fn two_revisions() -> [Value; 2] {
    [
        json!([point(1, "Fan"), point(2, "Pump"), role("operator", "read")]),
        json!([
            point(1, "Blower"),
            no_point(2),
            point(3, "Valve"),
            ["point_meaning", pt(3), { "class": "Valve" }],
        ]),
    ]
}

fn the_first() -> Value {
    json!({
        "point": { pt(1): named("Fan"), pt(2): named("Pump") },
        "role": { "operator": { "rights": ["read"] } },
    })
}

#[test]
fn a_revision_is_taken_back_by_a_draft_that_is_published_as_the_state_before_it() {
    let mut node = Node::after(&two_revisions());
    let before = head(&mut node.site);
    let RolledBack { draft, left_out } = node.rolls_back(2, 2).unwrap();
    assert_eq!(left_out, []);

    // It is an open draft of whoever asked, and nothing is published yet.
    let at = draft.unwrap();
    let draft = node.site.read(at.id).unwrap();
    assert_eq!((draft.at, draft.state), (at, State::Open));
    assert_eq!((&*draft.title, draft.filling), ("Fans as before", None));
    assert_eq!(draft.author, node.site.by().actor.words());
    assert_eq!(head(&mut node.site), before);
    let goes_back = json!([
        ["point_meaning", pt(3), null],
        ["point", pt(1), named("Fan")],
        ["point", pt(3), null],
        ["point", pt(2), named("Pump")],
    ]);
    assert_eq!(node.drafted(at.id), goes_back);
    let changes = node.site.first_page(at.id).changes.into_iter();
    let from = changes.map(|it| (it.source, it.read_in, it.reason));
    assert!(
        from.into_iter()
            .all(|it| it == (Source::CommandLine, Some(2), None))
    );

    // A person sees it in the plan like any other, with the classes of its changes.
    let planned = node.publisher.plan(at.id).unwrap();
    assert!(planned.plan.findings.is_empty());
    let classes = planned.plan.rows.iter();
    let classes = classes.map(|it| format!("{} {:?}", it.row.record, it.classes));
    let expected = [
        r#"point {"label"}"#,
        r#"point {"additive"}"#,
        r#"point {"binding_basis"}"#,
        r#"point_meaning {"binding_basis"}"#,
    ];
    assert_eq!(classes.collect::<Vec<_>>(), expected);
    let published = node.publisher.publishes(&node.site, &planned).unwrap();
    assert_eq!(published.revision.revision(), 3);
    assert!(node.says(&the_first()));
    let digests = |number| {
        let store = Store::open(&node.site.folder.file()).unwrap();
        let mut writer = store.writer(&SHAPES).unwrap();
        writer
            .read(|moment| revision::read(moment, number))
            .unwrap()
            .digests
    };
    assert_eq!(digests(3).digest(), digests(1).digest());
}

/// One was given another name twice, one came and went again, and one came to stay.
#[test]
fn several_revisions_are_taken_back_as_one_change() {
    let [first, second] = two_revisions();
    let third = json!([
        point(1, "Fan 1"),
        no_point(3),
        ["point_meaning", pt(3), null]
    ]);
    let fourth = json!([point(4, "Damper")]);
    let mut node = Node::after(&[first, second, third, fourth]);
    let RolledBack { draft, left_out } = node.rolls_back(2, 4).unwrap();
    let draft = draft.unwrap().id;
    let goes_back = json!([
        ["point", pt(1), named("Fan")],
        ["point", pt(4), null],
        ["point", pt(2), named("Pump")],
    ]);
    assert_eq!((node.drafted(draft), left_out), (goes_back, vec![]));
    node.publishes_draft(draft).unwrap();
    assert!(node.says(&the_first()));
}

#[test]
fn the_first_revision_is_taken_back_and_nothing_is_left() {
    let mut node = Node::after(&two_revisions()[..1]);
    assert_eq!(node.is_rolled_back(1, 1), []);
    assert!(node.says(&json!({})));

    // Together with the next one, and also when somebody has published more since.
    for (more, last) in [
        (json!([point(7, "Sensor")]), 3),
        (json!([point(3, "Tap")]), 2),
    ] {
        let mut node = Node::after(&two_revisions());
        node.publishes(&more);
        let left_out = node.is_rolled_back(1, last);
        let expected = if last == 3 {
            vec![]
        } else {
            vec![left("point", &pt(3), 3)]
        };
        assert_eq!(left_out, expected);
        let left = if last == 3 {
            json!({})
        } else {
            json!({ "point": { pt(3): named("Tap") } })
        };
        assert!(node.says(&left));
    }
}

fn left(record: &str, key: &str, changed_in: u64) -> LeftOut {
    let (record, key) = (record.to_owned(), key.to_owned());
    let row = RowId { record, key };
    LeftOut { row, changed_in }
}

/// The way back can be gone back too: what was rolled back is there again.
#[test]
fn a_rollback_is_rolled_back_like_any_other_revision() {
    let mut node = Node::after(&two_revisions());
    let before = head(&mut node.site).1;
    assert_eq!(node.is_rolled_back(2, 2), []);
    assert_eq!(node.is_rolled_back(3, 3), []);
    assert_eq!(head(&mut node.site).1, before);
}

/// Somebody has put all of it back by hand, or has changed the rest since. No draft is opened, and the answer says why.
#[test]
fn a_rollback_that_has_nothing_left_to_do_opens_no_draft() {
    let back = json!([
        point(1, "Fan"),
        point(2, "Pump"),
        no_point(3),
        ["point_meaning", pt(3), null],
    ]);
    let mine = json!([
        point(1, "Fan 7"),
        point(2, "Pump"),
        no_point(3),
        ["point_meaning", pt(3), null]
    ]);
    for (since, left_out) in [(back, vec![]), (mine, vec![left("point", &pt(1), 3)])] {
        let mut node = Node::after(&two_revisions());
        node.publishes(&since);
        let before = node.site.everything();
        let draft = None;
        assert_eq!(node.rolls_back(2, 2), Ok(RolledBack { draft, left_out }));
        assert_eq!(node.site.everything(), before);
    }
}

/// A role goes with the revision that brought it, and somebody has given it to a person since: with a grant that is new, or
/// with one that the revision has brought as well and that is left out.
#[test]
fn a_rollback_that_does_not_go_with_what_was_changed_since_has_a_finding() {
    let brings = json!([role("operator", "read"), ["grant", gt(1), grant(None)]]);
    for (since, left_out) in [
        (grant_of(2, "operator"), vec![]),
        (grant_of(1, "operator"), vec![left("grant", &gt(1), 3)]),
    ] {
        let mut node = Node::after(&[json!([point(1, "Fan")]), brings.clone()]);
        node.publishes(&json!([since]));
        let back = node.rolls_back(2, 2).unwrap();
        assert_eq!(back.left_out, left_out);
        let draft = back.draft.unwrap().id;
        // Nothing is left out or added for it.
        let mut goes_back = vec![json!(["role", "operator", null])];
        if left_out.is_empty() {
            goes_back.insert(0, json!(["grant", gt(1), null]));
        }
        assert_eq!(node.drafted(draft), Value::Array(goes_back));
        let planned = node.publisher.plan(draft).unwrap();
        let [Finding::Row(found)] = planned.plan.findings.first() else {
            panic!("{:?}", planned.plan.findings);
        };
        assert_eq!(
            (&found.place.row.key, found.is_drafted),
            (&since[1].as_str().unwrap().to_owned(), false)
        );
        let refused = node.publisher.publishes(&node.site, &planned);
        assert!(matches!(
            refused,
            Err(Refused::Plan(PlanRefused::NotValid { .. }))
        ));
    }
}

/// From the entry of the publication to the draft, and from there to the entry of its opening.
#[test]
fn the_journal_leads_from_a_published_rollback_to_the_revisions_that_it_reverses() {
    let mut node = Node::after(&two_revisions());
    node.publishes(&json!([point(9, "Sensor")]));
    node.is_rolled_back(2, 3);
    let entries = node.site.entries();
    let (kind, draft, body) = entries.last().unwrap();
    assert_eq!(
        (&**kind, &body["site_revision"]),
        ("model.revision.published", &json!(4))
    );
    // The publication itself says nothing of it.
    assert_eq!(body.get("reverses"), None);
    let opened = |draft: &str| {
        let mut opened = entries.iter();
        let opened = opened.find(|it| it.0 == "model.draft.opened" && it.1 == draft);
        opened.unwrap().2.clone()
    };
    let expected = json!({ "title": "Fans as before", "reverses": { "first": 2, "last": 3 } });
    assert_eq!(opened(draft), expected);
    // Both name the call that has caused them.
    let reader = Connection::open(node.site.folder.file()).unwrap();
    let sql = "SELECT operation FROM base_journal WHERE subject = ? ORDER BY sequence";
    let mut operations = reader.prepare(sql).unwrap();
    let operations = operations.query_map([draft], |row| row.get::<_, String>(0));
    let operations: Vec<_> = operations.unwrap().map(Result::unwrap).collect();
    assert_eq!(operations, ["site.roll_back", "draft.publish"]);
    // The one of an ordinary draft has no such field, not even an empty one.
    let ordinary = fields(opened(&id::<kind::Draft>(1).to_string()));
    assert_eq!(ordinary.keys().collect::<Vec<_>>(), ["title"]);
}

/// It waits for its turn like a plan, behind every publish, and has done nothing when it is refused.
#[test]
fn a_rollback_waits_for_the_place_behind_a_publish_and_no_longer_than_8_s() {
    let mut node = Node::after(&two_revisions());
    let (before, by) = (node.site.everything(), node.site.by().actor);
    let publisher = &node.publisher;
    let take = |turn| publisher.place.take(turn, &publisher.clock).unwrap();
    let held = take(Turn::Plan);
    let refused = thread::scope(|scope| {
        let back = scope.spawn(|| roll_back(publisher, &by, id(100), 2, 2));
        until_waiting(publisher, 1);
        let publish = scope.spawn(|| take(Turn::Publish));
        until_waiting(publisher, 2);
        drop(held);
        let held = publish.join().unwrap();
        assert_eq!(publisher.place.waiting(), 1);
        node.site.clock.advance(LONGEST_WAIT);
        let refused = back.join().unwrap();
        drop(held);
        refused
    });
    assert_eq!(refused, Err(NotRolledBack::Busy(Busy::WaitedTooLong)));
    assert_eq!(node.site.everything(), before);
    assert_eq!(node.is_rolled_back(2, 2), []);
}

/// All that goes back is in memory until the draft is whole, so nobody else begins with a plan or a publish before that.
#[test]
fn a_rollback_keeps_the_place_until_its_draft_is_whole() {
    let node = Node::after(&two_revisions());
    let store = Store::open(&node.site.folder.file()).unwrap();
    let (clock, stamps) = (node.site.clock.clock(), node.site.stamps.clone());
    let publisher = Publisher::new(&store, Subsystems::NothingRuns, clock, stamps, build());
    let publisher = Publisher {
        rules: RULES,
        ..publisher.unwrap()
    };
    let by = node.site.by().actor;
    let locker = Connection::open(node.site.folder.file()).unwrap();
    locker.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (is_taken, back) = thread::scope(|scope| {
        let back = scope.spawn(|| roll_back(&publisher, &by, id(100), 2, 2));
        // It has worked the reverse out when it waits for the lock.
        while store.holder().is_none_or(|holder| holder.by.is_some()) {
            assert!(!back.is_finished(), "it did not wait for the lock");
            thread::yield_now();
        }
        let is_taken = publisher.place.is_taken();
        locker.execute_batch("COMMIT").unwrap();
        (is_taken, back.join().unwrap())
    });
    assert!(is_taken, "the place was free before the draft was whole");
    assert!(back.is_ok() && !publisher.place.is_taken());
}
