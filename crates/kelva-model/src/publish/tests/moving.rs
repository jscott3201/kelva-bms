//! What happens when somebody else is at work between the plan, the work of a publish and its turn to write.

use std::collections::BTreeMap;
use std::sync::mpsc::channel;

use super::*;
use crate::document::tests::texts;
use crate::draft::{Bound, DraftRef, NoMatch, NotAsPublished, discard};
use crate::revision::tests::by_hand;

/// The draft and the revision that it has now.
fn at(site: &mut Site, draft: DraftId) -> DraftRef {
    let draft = site.writer.read(|moment| draft::read(moment, draft));
    draft.unwrap().at
}

/// Plans, and publishes with a subsystem that does these.
fn publish_while(
    site: &Site,
    draft: DraftId,
    does: Vec<Does>,
) -> (Result<Published, Refused>, usize) {
    let planned = willing(site).plan(draft).unwrap();
    let (part, asked) = meanwhile(does);
    let published = publisher(site, vec![part]).publishes(site, &planned);
    (published, asked.load(Ordering::SeqCst))
}

/// The author edits the draft once more, or gives it up: in the first round, or in the second one after somebody else has
/// published.
#[test]
fn a_draft_that_changes_before_the_turn_to_write_is_not_published() {
    let edited = DraftRefused::Moved {
        given: 2,
        present: 3,
    };
    let pump = json!({ "point": { pt(1): { "name": "Fan" }, pt(2): { "name": "Pump" } } });
    let discarded = DraftRefused::NotOpen(State::Discarded);
    for (why, rounds) in [(&edited, 1), (&discarded, 1), (&edited, 2), (&discarded, 2)] {
        let (mut site, draft) = renamed();
        let at = at(&mut site, draft);
        let step = match why {
            DraftRefused::NotOpen(_) => discard(at, &site.by()),
            _ => site.try_change(at, &json!([["point", pt(1), { "name": "Heater" }]])),
        };
        let (file, step) = (site.folder.file(), step.unwrap());
        let mut does = vec![publishes(&site, pump.clone())];
        does.push(Box::new(move || {
            writer(file).change(|change| step.store(change)).unwrap();
        }));
        let does = does.split_off(2 - rounds);
        let (refused, asked) = publish_while(&site, draft, does);
        let refusal = Refused::Plan(PlanRefused::Draft(why.clone()));
        assert_eq!((refused, asked), (Err(refusal), rounds));
        assert_eq!(head(&mut site).0.revision, rounds as u64);
    }
}

/// Somebody else has the store until the subsystems are asked. Whoever wants to write before that waits for them, and is
/// refused in the end.
#[test]
fn a_plan_and_the_work_of_a_publish_need_no_turn_to_write() {
    let (site, draft) = renamed();
    let holds = rusqlite::Connection::open(site.folder.file()).unwrap();
    holds.execute_batch("BEGIN IMMEDIATE").unwrap();
    let planned = willing(&site).plan(draft).unwrap();
    let ends: Does = Box::new(move || holds.execute_batch("COMMIT").unwrap());
    let (part, asked) = meanwhile(vec![ends]);
    let published = publisher(&site, vec![part]).publishes(&site, &planned);
    assert_eq!(published.map(|it| it.revision.revision()), Ok(2));
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

/// Somebody else has changed another section, or the same one. A yes holds for the head that it was said on.
#[test]
fn a_second_round_asks_the_subsystems_again_also_about_the_same_sections() {
    let pump = json!({ "point": { pt(1): { "name": "Fan" }, pt(2): { "name": "Pump" } } });
    let mut meaning = fan();
    meaning["point_meaning"] = json!({ pt(1): { "class": "Fan" } });
    for theirs in [meaning, pump] {
        let (mut site, draft) = renamed();
        let planned = willing(&site).plan(draft).unwrap();
        let publishes = Mutex::new(Some(publishes(&site, theirs.clone())));
        let (tell, asked) = channel();
        let part = part("points", move |what| {
            tell.send(what.base.number()).unwrap();
            let publishes = publishes.lock().unwrap().take();
            publishes.into_iter().for_each(|it| it());
            Ok(())
        });
        let published = publisher(&site, vec![part]).publishes(&site, &planned);
        assert_eq!(published.unwrap().revision.revision(), 3);
        assert_eq!(asked.try_iter().collect::<Vec<_>>(), [Some(1), Some(2)]);
        let mut both = theirs;
        both["point"][pt(1)]["name"] = json!("Blower");
        assert_eq!(head(&mut site).1, documents(&both));
    }
}

/// How many rows a head has with these sections in the place of its own.
fn rows_with(site: &mut Writer, what: &ToPublish) -> usize {
    let head = site.read(|moment| revision::read(moment, what.base.number().unwrap()));
    let head = head.unwrap();
    let sections = crate::section::Section::ALL.map(|section| {
        let theirs = what.sections.iter().find(|it| it.section() == section);
        let section = theirs.unwrap_or(head.document(section));
        let rows = texts(section).into_iter().map(|(_, text)| {
            let part: BTreeMap<String, BTreeMap<String, Value>> =
                serde_json::from_str(text).unwrap();
            part.values().map(BTreeMap::len).sum::<usize>()
        });
        rows.sum::<usize>()
    });
    sections.iter().sum()
}

/// A subsystem has room for two rows. The draft brings the second one, and so does what somebody else publishes while it is
/// asked, in another section.
#[test]
fn a_subsystem_that_has_no_room_on_the_head_that_moved_refuses_the_publish() {
    let (mut site, _) = renamed();
    let ours = json!(["point", pt(2), { "name": "Pump" }]);
    let theirs = json!(["point_meaning", pt(1), { "class": "Fan" }]);
    let [ours, theirs] = [(2, ours), (3, theirs)].map(|(number, change)| {
        let draft = site.open(number);
        let draft = site.change(draft, &json!([change]));
        willing(&site).plan(draft.id).unwrap()
    });
    // The same site, where nobody publishes but the other one.
    let mut alone = site.copy();
    assert!(willing(&alone).publishes(&alone, &theirs).is_ok());

    let (other, actor) = (willing(&site), site.by().actor);
    let publishes: Does = Box::new(move || {
        let request = Request {
            plan: theirs.plan.token,
            by: PublishedBy::Actor(&actor),
            summary: "Fans renamed",
            operation: Some("draft.publish"),
        };
        assert!(other.publish(&request).is_ok());
    });
    let meanwhile = Mutex::new((writer(site.folder.file()), Some(publishes)));
    let room = part("points", move |what| {
        let (site, publishes) = &mut *meanwhile.lock().unwrap();
        let rows = rows_with(site, what);
        publishes.take().into_iter().for_each(|it| it());
        if rows > 2 {
            return Err(format!("{rows} rows"));
        }
        Ok(())
    });
    let refused = publisher(&site, vec![room]).publishes(&site, &ours);
    let answer = Answer {
        subsystem: "points",
        answer: Err(NotReady::Refused("3 rows".to_owned())),
    };
    assert_eq!(refused, Err(Refused::NotReady(vec![answer])));
    // The revision and the entry of the other one are all that is new.
    assert_eq!(site.everything(), alone.everything());
    assert_eq!(head(&mut site), head(&mut alone));
    assert_eq!(head(&mut site).0.revision, 2);
}

#[test]
fn a_head_that_moves_twice_refuses_the_publish() {
    let (mut site, draft) = renamed();
    let of = |name: &str| json!({ "point": { pt(1): { "name": "Fan" }, pt(2): { "name": name } } });
    let does = ["Pump", "Valve"].map(|name| publishes(&site, of(name)));
    let (refused, asked) = publish_while(&site, draft, does.into());
    assert_eq!(refused, Err(Refused::KeepsMoving));
    assert_eq!(asked, 2);
    assert_eq!(head(&mut site).1, documents(&of("Valve")));
    assert_eq!(state(&mut site, draft), State::Open);
}

/// The digest was compared by then. Whoever reads the published draft is told.
#[test]
fn a_change_that_is_altered_in_the_file_while_the_subsystems_are_asked_is_not_published_and_found_later()
 {
    let (mut site, draft) = renamed();
    let file = site.folder.file();
    let alters: Does = Box::new(move || {
        let other = rusqlite::Connection::open(file).unwrap();
        let does = "UPDATE model_draft_change SET after = '{\"name\":\"Heater\"}'";
        other.execute_batch(does).unwrap();
    });
    let (published, _) = publish_while(&site, draft, vec![alters]);
    assert!(published.is_ok());
    let expected = json!({ "point": { pt(1): { "name": "Blower" } } });
    assert_eq!(head(&mut site).1, documents(&expected));
    assert!(site.first_page(draft).altered.is_some());
}

/// The new point fits on the head of the plan, and not beside what somebody else has published since.
#[test]
fn a_publish_that_would_make_the_head_too_large_is_refused_and_the_head_stays() {
    let (mut site, _) = renamed();
    let draft = site.open(2);
    let draft = site.change(draft, &json!([["point", pt(9), { "name": "Pump" }]]));
    let base = site.writer.read(revision::Base::read).unwrap();
    let mut publisher = willing(&site);
    publisher.rules.heaviest_head = base.weight_with(&[]) + 5_000;
    let planned = publisher.plan(draft.id).unwrap();
    let points = (1..=5).map(|number| (pt(number), json!({ "name": "Fan" })));
    let theirs = json!({ "point": points.collect::<serde_json::Map<_, _>>() });
    publishes(&site, theirs.clone())();
    let refused = publisher.publishes(&site, &planned).unwrap_err();
    let is_refused = matches!(refused, Refused::Plan(PlanRefused::HeadTooLarge { .. }));
    assert!(is_refused, "{refused:?}");
    assert_eq!(head(&mut site).1, documents(&theirs));
}

/// A site with a published draft of three changes, of which one was taken back, and the plan that it was published by.
fn published() -> (Site, DraftId, Planned) {
    let (mut site, draft) = renamed();
    let of = |number: u8| json!(["point", pt(number), { "name": "Pump" }]);
    let at = at(&mut site, draft);
    let at = site.change(at, &json!([of(2), of(3)]));
    site.take_back(at, 2);
    let publisher = willing(&site);
    let planned = publisher.plan(draft).unwrap();
    assert!(publisher.publishes(&site, &planned).is_ok());
    (site, draft, planned)
}

/// What the store has of a draft that somebody has made an open one again.
const SET_BACK: &str = "UPDATE model_draft SET state = 'open', site_revision = NULL";

#[test]
fn a_published_draft_that_is_not_the_one_of_its_entry_is_named() {
    let same = "UPDATE model_draft_change SET ordinal = ordinal";
    let swap = "UPDATE model_draft_change SET ordinal = 9 WHERE ordinal = 1; \
                UPDATE model_draft_change SET ordinal = 1 WHERE ordinal = 3; \
                UPDATE model_draft_change SET ordinal = 3 WHERE ordinal = 9";
    let add = "INSERT INTO model_draft_change (draft, ordinal, at_utc_us, actor, source, record, key, after) \
               SELECT draft, 4, at_utc_us, actor, source, record, 'pt_4', after FROM model_draft_change \
               WHERE ordinal = 3";
    let change = |sets: &str| format!("UPDATE model_draft_change SET {sets}");
    let entry = "kind = 'model.revision.published'";
    let journal = |sets: &str| format!("UPDATE base_journal SET body = {sets} WHERE {entry}");
    let without = |ordinal: u8| format!("DELETE FROM model_draft_change WHERE ordinal = {ordinal}");
    for (does, why) in [
        (same.to_owned(), None),
        (
            change("reason = 'other' WHERE ordinal = 3"),
            Some(NoMatch::Changes),
        ),
        (
            change("read_in = NULL WHERE ordinal = 3"),
            Some(NoMatch::Changes),
        ),
        (
            change("taken_back_utc_us = 1 WHERE ordinal = 2"),
            Some(NoMatch::Changes),
        ),
        (
            change("after = '{ }' WHERE ordinal = 1"),
            Some(NoMatch::Changes),
        ),
        (without(1), Some(NoMatch::Changes)),
        (without(2), Some(NoMatch::Changes)),
        (without(3), Some(NoMatch::Changes)),
        (add.to_owned(), Some(NoMatch::Changes)),
        (swap.to_owned(), Some(NoMatch::Changes)),
        (
            "UPDATE model_draft SET revision = revision + 1".to_owned(),
            Some(NoMatch::Changes),
        ),
        (
            "UPDATE model_draft SET site_revision = 9".to_owned(),
            Some(NoMatch::Changes),
        ),
        (
            journal("replace(body, 'changes', 'change')"),
            Some(NoMatch::Changes),
        ),
        (journal("'[]'"), Some(NoMatch::Changes)),
        // Everything that it says is right, and it is longer than an entry can be.
        (
            journal("json_insert(body, '$.other', printf('%.*c', 9000000, 'x'))"),
            Some(NoMatch::Changes),
        ),
        (SET_BACK.to_owned(), Some(NoMatch::State)),
        (
            "UPDATE model_draft SET state = 'discarded', site_revision = NULL, discarded_by = author, \
             discarded_utc_us = opened_utc_us"
                .to_owned(),
            Some(NoMatch::State),
        ),
        (
            format!("DELETE FROM base_journal WHERE {entry}"),
            Some(NoMatch::NoEntry),
        ),
    ] {
        let (mut site, draft, _) = published();
        by_hand(&site.folder, &does);
        let named = why.map(|why| NotAsPublished {
            draft,
            site_revision: Some(2),
            why,
        });
        // The page as well, also when it can show none of the changes.
        assert_eq!(site.first_page(draft).altered, named, "{does}");
    }
}

#[test]
fn a_draft_that_was_discarded_and_never_published_is_not_named() {
    let (mut site, draft) = renamed();
    let at = at(&mut site, draft);
    site.discard(at);
    let page = site.first_page(draft);
    assert_eq!((page.altered, page.changes.len()), (None, 1));
}

/// Its changes are still those that were published, and only the state of it says something else.
#[test]
fn a_published_draft_that_was_set_back_is_neither_planned_nor_published_again() {
    let (mut site, draft, planned) = published();
    by_hand(&site.folder, SET_BACK);
    let publisher = willing(&site);
    let refused = Refused::Plan(PlanRefused::Draft(DraftRefused::WasPublished(
        NotAsPublished {
            draft,
            site_revision: Some(2),
            why: NoMatch::State,
        },
    )));
    assert_eq!(publisher.plan(draft), Err(refused.clone()));
    let mut again = planned;
    again.plan.token.draft = at(&mut site, draft);
    assert_eq!(publisher.publishes(&site, &again), Err(refused));
    assert_eq!(head(&mut site).0.revision, 2);
}

#[test]
fn each_refusal_of_a_publish_says_what_is_in_the_way() {
    let answers = [("points", Ok(())), ("drivers", Err(NotReady::Silent))];
    let answers = answers.map(|(subsystem, answer)| Answer { subsystem, answer });
    let altered = |site_revision, why| NotAsPublished {
        draft: id(1),
        site_revision,
        why,
    };
    let first = altered(None, NoMatch::State).draft;
    let start = format!("the draft {first} is not as it was published: ");
    let end = "What was published is in the site revision 4";
    for (altered, says) in [
        (
            altered(Some(4), NoMatch::NoEntry),
            format!("the node journal has no entry of that. {end}"),
        ),
        (
            altered(Some(4), NoMatch::Changes),
            format!("it is not the one that the node journal names. {end}"),
        ),
        (
            altered(None, NoMatch::State),
            "the node journal says that it was published, and the draft does not".to_owned(),
        ),
    ] {
        assert_eq!(altered.to_string(), format!("{start}{says}"));
    }
    for (refused, says) in [
        (
            Refused::Busy(Busy::TooManyWait),
            "the node is busy with another change of the site configuration, and too many wait for it: try it again later",
        ),
        (
            Refused::Busy(Busy::WaitedTooLong),
            "the node is busy with another change of the site configuration: try it again later",
        ),
        (
            StoreError::Busy.into(),
            "nothing is published: another connection keeps the node store busy. Try it again later",
        ),
        (
            Refused::KeepsMoving,
            "somebody else keeps publishing changes at the same time: try it again",
        ),
        (
            Refused::NotReady(answers.into()),
            "the node cannot take the change:\n  drivers: it has not answered in time",
        ),
        (
            Refused::Draft(DraftRefused::TooMuch(Bound::ChangesInADraft)),
            "nothing is published: there are at most 60000 changes in one draft",
        ),
        (
            Refused::Journal(NotAppended::LastIsDamaged),
            "nothing is published: the last entry of the node journal has no hash that another can follow",
        ),
        (
            Refused::NotKnown(StoreError::Full),
            &format!("nobody knows whether it is published: {}", StoreError::Full),
        ),
    ] {
        assert_eq!(refused.to_string(), says);
    }
}
