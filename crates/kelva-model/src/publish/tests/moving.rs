//! What happens when somebody else is at work between the plan, the work of a publish and its turn to write.

use super::*;
use crate::draft::{Bound, NotAsPublished, discard};
use crate::revision::tests::by_hand;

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

/// The author edits the draft once more, or gives it up.
#[test]
fn a_draft_that_changes_before_the_turn_to_write_is_not_published() {
    let edited = DraftRefused::Moved {
        given: 2,
        present: 3,
    };
    for why in [edited, DraftRefused::NotOpen(State::Discarded)] {
        let (mut site, draft) = renamed();
        let at = site.writer.read(|moment| draft::read(moment, draft));
        let at = at.unwrap().at;
        let step = match why {
            DraftRefused::NotOpen(_) => discard(at, &site.by()),
            _ => site.try_change(at, &json!([["point", pt(1), { "name": "Heater" }]])),
        };
        let (file, step) = (site.folder.file(), step.unwrap());
        let does: Does = Box::new(move || {
            writer(file).change(|change| step.store(change)).unwrap();
        });
        let (refused, asked) = publish_while(&site, draft, vec![does]);
        assert_eq!(refused, Err(Refused::Plan(PlanRefused::Draft(why))));
        assert_eq!(asked, 1);
        assert_eq!(head(&mut site).0.revision, 1);
    }
}

/// They were asked about the new content of a section. It is the same when somebody has changed another one.
#[test]
fn the_subsystems_are_asked_again_only_when_there_is_other_content() {
    let pump = json!({ "point": { pt(1): { "name": "Fan" }, pt(2): { "name": "Pump" } } });
    let mut meaning = fan();
    meaning["point_meaning"] = json!({ pt(1): { "class": "Fan" } });
    for (theirs, times) in [(meaning, 1), (pump, 2)] {
        let (mut site, draft) = renamed();
        let publishes = publishes(&site, theirs.clone());
        let (published, asked) = publish_while(&site, draft, vec![publishes]);
        assert_eq!(published.unwrap().revision.revision(), 3);
        assert_eq!(asked, times);
        let mut both = theirs;
        both["point"][pt(1)]["name"] = json!("Blower");
        assert_eq!(head(&mut site).1, documents(&both));
    }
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
    publisher.rules.heaviest_head = base.weight_with(&[]).unwrap() + 2_000;
    let planned = publisher.plan(draft.id).unwrap();
    let points = (1..=5).map(|number| (pt(number), json!({ "name": "Fan" })));
    let theirs = json!({ "point": points.collect::<serde_json::Map<_, _>>() });
    publishes(&site, theirs.clone())();
    let refused = publisher.publishes(&site, &planned).unwrap_err();
    let is_refused = matches!(refused, Refused::Plan(PlanRefused::HeadTooLarge { .. }));
    assert!(is_refused, "{refused:?}");
    assert_eq!(head(&mut site).1, documents(&theirs));
}

/// A published draft with three changes, of which one was taken back.
#[test]
fn a_published_draft_with_other_changes_than_were_published_is_named() {
    let same = "UPDATE model_draft_change SET ordinal = ordinal";
    let swap = "UPDATE model_draft_change SET ordinal = 9 WHERE ordinal = 1; \
                UPDATE model_draft_change SET ordinal = 1 WHERE ordinal = 3; \
                UPDATE model_draft_change SET ordinal = 3 WHERE ordinal = 9";
    let add = "INSERT INTO model_draft_change (draft, ordinal, at_utc_us, actor, source, record, key, after) \
               SELECT draft, 4, at_utc_us, actor, source, record, 'pt_4', after FROM model_draft_change \
               WHERE ordinal = 3";
    let entry = "UPDATE base_journal SET body = replace(body, 'changes', 'change')";
    for (does, is_found, has_an_entry) in [
        (same, false, true),
        (
            "UPDATE model_draft_change SET reason = 'other' WHERE ordinal = 3",
            true,
            true,
        ),
        (
            "UPDATE model_draft_change SET read_in = NULL WHERE ordinal = 3",
            true,
            true,
        ),
        (
            "UPDATE model_draft_change SET taken_back_utc_us = 1 WHERE ordinal = 2",
            true,
            true,
        ),
        (
            "DELETE FROM model_draft_change WHERE ordinal = 2",
            true,
            true,
        ),
        (
            "DELETE FROM model_draft_change WHERE ordinal = 3",
            true,
            true,
        ),
        (add, true, true),
        (swap, true, true),
        ("UPDATE model_draft SET revision = revision + 1", true, true),
        (entry, true, true),
        (
            "DELETE FROM base_journal WHERE kind = 'model.revision.published'",
            true,
            false,
        ),
    ] {
        let (mut site, draft) = renamed();
        let at = site
            .writer
            .read(|moment| draft::read(moment, draft))
            .unwrap()
            .at;
        let of = |number: u8| json!(["point", pt(number), { "name": "Pump" }]);
        let at = site.change(at, &json!([of(2), of(3)]));
        site.take_back(at, 2);
        let publisher = willing(&site);
        let planned = publisher.plan(draft).unwrap();
        assert!(publisher.publishes(&site, &planned).is_ok());
        by_hand(&site.folder, does);
        let found = site.writer.read(|moment| {
            let draft = draft::read(moment, draft)?;
            draft::altered_since(moment, &draft)
        });
        let named = NotAsPublished {
            draft,
            site_revision: 2,
            has_an_entry,
        };
        assert_eq!(found, Ok(is_found.then_some(named)), "{does}");
    }
}

#[test]
fn each_refusal_of_a_publish_says_what_is_in_the_way() {
    let answers = [("points", Ok(())), ("drivers", Err(NotReady::Silent))];
    let answers = answers.map(|(subsystem, answer)| Answer { subsystem, answer });
    let altered = NotAsPublished {
        draft: id(1),
        site_revision: 4,
        has_an_entry: false,
    };
    let start = format!("the draft {} is not as it was published: ", altered.draft);
    assert_eq!(
        altered.to_string(),
        format!(
            "{start}the node journal has no entry of that. What was published is in the site revision 4"
        )
    );
    for (refused, says) in [
        (
            Refused::Busy(Busy::TooManyWait),
            "the node is busy with another change of the site configuration, and too many wait for it",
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
            "there are at most 60000 changes in one draft",
        ),
        (
            Refused::NotKnown(StoreError::Full),
            &format!("nobody knows whether it is published: {}", StoreError::Full),
        ),
    ] {
        assert_eq!(refused.to_string(), says);
    }
}
