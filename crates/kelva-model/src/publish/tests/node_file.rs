//! What a start publishes for the node file, and what it leaves when it is cut off. Nobody else says that they are the file.

use std::collections::BTreeSet;

use kelva_base::journal::{Act, Entry, Mark, Name, Outcome, Subject};
use rusqlite::Connection;

use super::rolled_back::roll_back;
use super::*;
use crate::draft::filling::Filled;
use crate::draft::tests::all_of_one::of_the_file;
use crate::draft::tests::filling::partly;
use crate::draft::tests::{lost, unprepared};
use crate::draft::{By, NotOfTheFile};
use crate::journal::DraftOpened;
use crate::revision::tests::by_hand;

/// The bytes of a page in the log, with what stands before it.
const FRAME: usize = 4096 + 24;

fn digest() -> Digest {
    Digest::of(b"the node file")
}

pub(super) fn by_the_file() -> PublishedBy<'static> {
    let (id, digest) = (id(7), digest());
    PublishedBy::NodeFile { id, digest }
}

/// Publishes what this plan names, as this one.
pub(super) fn publishes(
    publisher: &Publisher,
    plan: &Planned,
    by: PublishedBy<'_>,
) -> Result<Published, Refused> {
    publisher.publish(&Request {
        plan: plan.plan.token,
        by,
        summary: "The node file: 1 row",
        operation: None,
    })
}

/// The system sets the clock while a publication is under way, which is when the node begins to trust it.
#[test]
fn a_publication_has_one_time_also_when_the_clock_is_set_between_two_readings() {
    let year = Duration::from_secs(365 * 86_400);
    let mut was_set_before = Vec::new();
    for reading in 1..=4 {
        let (mut site, draft) = renamed();
        let publisher = past_the_subsystems(&willing(&site), &site);
        let planned = publisher.plan(draft).unwrap();
        let actor = site.by().actor;
        let clock = site.clock.clone();
        let set_to = clock.clock().now().civil() + year;
        site.clock
            .after_reading(reading, move || clock.set_civil(set_to));
        assert!(publishes(&publisher, &planned, PublishedBy::Actor(&actor)).is_ok());
        let sql = "SELECT at_utc_us FROM base_journal WHERE kind = 'model.revision.published'";
        let journal = Connection::open(site.folder.file()).unwrap();
        let entry: i64 = journal.query_row(sql, [], |row| row.get(0)).unwrap();
        let head = site.writer.read(revision::head_record).unwrap().unwrap();
        let entry = revision::time_from_micros(entry).unwrap();
        assert_eq!(head.published_at, entry, "{reading}");
        was_set_before.push(entry == set_to);
    }
    // Before the one reading that counts, and after it.
    assert!(was_set_before.contains(&true) && was_set_before.contains(&false));
}

#[test]
fn a_revision_says_which_node_file_has_made_it_exactly_when_the_node_file_has() {
    let name = || Name::new(NodeService::NodeFile.name()).unwrap();
    let site = Site::empty();
    let person = |id, name| Who::Person { id, name };
    let node = site.by_service(NodeService::Node, 7).actor;
    let recorder = site.by_service(NodeService::EventRecorder, 7).actor;
    let others = [
        site.by().actor,
        person(id(7), name()).into(),
        Who::PersonAsNamed(name()).into(),
        node,
        recorder,
    ];
    let others = others.iter().map(|it| (PublishedBy::Actor(it), it.words()));
    let all = others.chain([(by_the_file(), site.by_the_file().actor.words())]);
    for (by, expected) in all {
        let is_the_file = matches!(by, PublishedBy::NodeFile { .. });
        let (mut site, draft) = if is_the_file {
            renamed_by(&Site::by_the_file)
        } else {
            renamed()
        };
        let publisher = willing(&site);
        let planned = publisher.plan(draft).unwrap();
        assert!(publishes(&publisher, &planned, by).is_ok(), "{by:?}");
        let (_, _, body) = site.entries().pop().unwrap();
        let which = is_the_file.then(|| Value::from(digest().to_string()));
        assert_eq!(body.get("node_file"), which.as_ref(), "{by:?}");
        let sql = "SELECT concat_ws(' ', actor_kind, actor, actor_name) FROM base_journal ORDER BY sequence DESC";
        let journal = Connection::open(site.folder.file()).unwrap();
        let actor: String = journal.query_row(sql, [], |row| row.get(0)).unwrap();
        let name = expected.name.unwrap();
        let id = expected.id.map_or_else(String::new, |id| id + " ");
        let expected = format!("{} {id}{}", expected.kind, name.reveal_personal());
        assert_eq!(actor, expected);
        let head = site.writer.read(revision::head_record).unwrap().unwrap();
        assert_eq!(head.publisher, name);
    }
}

#[test]
fn the_node_file_publishes_nothing_without_saying_which_file_it_is() {
    let (site, draft) = renamed();
    let planned = willing(&site).plan(draft).unwrap();
    let (part, asked) = meanwhile(Vec::new());
    let publisher = publisher(&site, vec![part]);
    let before = site.everything();
    let session = Some(Mark::new("session-4").unwrap());
    for session in [None, session] {
        let actor = Actor {
            session,
            ..site.by_the_file().actor
        };
        let refused = publishes(&publisher, &planned, PublishedBy::Actor(&actor));
        assert_eq!(refused, Err(Refused::WhichNodeFile));
    }
    // No part of the node was even asked.
    assert_eq!(asked.load(Ordering::SeqCst), 0);
    assert_eq!(site.everything(), before);
    let says = "nothing is published: the node file publishes only with the digest of the file";
    assert_eq!(Refused::WhichNodeFile.to_string(), says);
}

/// What the node file gets when it publishes this draft, and that it leaves nothing and asks nobody. Anybody else can publish
/// it then, unless the store has been altered.
fn refused_for_the_file(site: &Site, draft: DraftId) -> DraftRefused {
    let planned = willing(site).plan(draft).unwrap();
    let (part, asked) = meanwhile(Vec::new());
    let publisher = publisher(site, vec![part]);
    let before = site.everything();
    let refused = publishes(&publisher, &planned, by_the_file()).unwrap_err();
    assert_eq!(asked.load(Ordering::SeqCst), 0);
    assert_eq!(site.everything(), before);
    let Refused::Draft(why) = refused else {
        panic!("{refused}");
    };
    why
}

/// The name of the node file on a revision says that it has opened the draft, and nobody else.
#[test]
fn the_node_file_publishes_no_draft_that_somebody_else_has_opened() {
    let named_like_it = |site: &Site| By {
        actor: Who::Person {
            id: id(7),
            name: Name::new(NodeService::NodeFile.name()).unwrap(),
        }
        .into(),
        ..site.by()
    };
    let node = |site: &Site| site.by_service(NodeService::Node, 7);
    let others: [&dyn Fn(&Site) -> By; 3] = [&Site::by, &named_like_it, &node];
    for who in others {
        let (mut site, draft) = renamed_by(who);
        let refused = refused_for_the_file(&site, draft);
        assert_eq!(
            refused,
            DraftRefused::NotOfTheFile(NotOfTheFile::OpenedByAnother)
        );
        let says = "nothing is published: the node file publishes only a draft of its own, and this one was opened by somebody else";
        assert_eq!(Refused::Draft(refused).to_string(), says);
        let publisher = willing(&site);
        let planned = publisher.plan(draft).unwrap();
        assert!(publisher.publishes(&site, &planned).is_ok());
        assert_eq!(state(&mut site, draft), State::Published(2));
    }
    // An id of its own that was damaged is another one by now.
    let (site, draft) = renamed_by(&|site| site.by_service(NodeService::NodeFile, 8));
    let publisher = willing(&site);
    let planned = publisher.plan(draft).unwrap();
    assert!(publishes(&publisher, &planned, by_the_file()).is_ok());
}

/// The head moves while the parts are asked, so all of it is worked out once more. Who has opened the draft is another one by
/// then too.
#[test]
fn who_has_opened_the_draft_is_looked_at_again_when_the_head_has_moved() {
    let (site, draft) = renamed_by(&Site::by_the_file);
    let person = site.by().actor.to_stored();
    let person = person.reveal_personal().to_owned();
    let (moves, folder) = (super::publishes(&site, fan()), site.folder.file());
    let (part, asked) = meanwhile(vec![Box::new(move || {
        moves();
        let store = Connection::open(folder).unwrap();
        let sql = "UPDATE model_draft SET author = ?";
        assert_eq!(store.execute(sql, [person]), Ok(1));
    })]);
    let publisher = publisher(&site, vec![part]);
    let planned = willing(&site).plan(draft).unwrap();
    let refused = publishes(&publisher, &planned, by_the_file());
    let why = DraftRefused::NotOfTheFile(NotOfTheFile::OpenedByAnother);
    assert_eq!(refused, Err(Refused::Draft(why)));
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

/// It would bring back what an older file or somebody else has said, with the digest of this file.
#[test]
fn the_node_file_publishes_no_rollback_also_when_it_has_opened_it() {
    let mut site = Site::empty();
    site.head(None, &fan());
    site.head(
        Some(1),
        &json!({ "point": { pt(1): { "name": "Blower" } } }),
    );
    let publisher = willing(&site);
    for (who, why) in [
        (site.by_the_file(), NotOfTheFile::IsARollback),
        (site.by(), NotOfTheFile::OpenedByAnother),
    ] {
        let site = site.copy();
        let publisher = Publisher {
            store: Mutex::new(writer(site.folder.file())),
            ..willing(&site)
        };
        let back = roll_back(&publisher, &who.actor, id(1), 2, 2).unwrap();
        assert_eq!(back.draft.map(|it| it.id), Some(id(1)));
        let refused = refused_for_the_file(&site, id(1));
        assert_eq!(refused, DraftRefused::NotOfTheFile(why));
        let planned = publisher.plan(id(1)).unwrap();
        assert!(publisher.publishes(&site, &planned).is_ok());
    }
    drop(publisher);
    let says = DraftRefused::NotOfTheFile(NotOfTheFile::IsARollback).to_string();
    assert!(
        says.ends_with("a draft of its own, and this one takes site revisions back"),
        "{says}"
    );
}

#[test]
fn a_draft_of_which_nobody_can_say_who_opened_it_and_why_is_none_of_the_node_file() {
    const ENTRY: &str = "WHERE kind = 'model.draft.opened'";
    let nobody = || DraftRefused::NotOfTheFile(NotOfTheFile::NobodyCanSay);
    let another = || DraftRefused::NotOfTheFile(NotOfTheFile::OpenedByAnother);
    let altered = || DraftRefused::Altered("author");
    let person = Site::empty().by().actor.to_stored();
    let person = person.reveal_personal();
    for (does, expected) in [
        (format!("DELETE FROM base_journal {ENTRY}"), nobody()),
        (
            format!("UPDATE base_journal SET body = '{{}}' {ENTRY}"),
            nobody(),
        ),
        (
            format!("UPDATE base_journal SET body = CAST(x'ff' AS TEXT) {ENTRY}"),
            nobody(),
        ),
        (
            format!("UPDATE base_journal SET actor_name = 'J. Meyer' {ENTRY}"),
            nobody(),
        ),
        (
            format!("UPDATE base_journal SET hash = zeroblob(32) {ENTRY}"),
            nobody(),
        ),
        (
            format!("UPDATE model_draft SET author = '{person}'"),
            another(),
        ),
        ("UPDATE model_draft SET author = '{}'".to_owned(), altered()),
        (
            "UPDATE model_draft SET author = 'node file'".to_owned(),
            altered(),
        ),
        (
            "UPDATE model_draft SET author = CAST(x'ff' AS TEXT)".to_owned(),
            altered(),
        ),
    ] {
        let (site, draft) = renamed_by(&Site::by_the_file);
        let publisher = willing(&site);
        let planned = publisher.plan(draft).unwrap();
        let unchecked = "PRAGMA ignore_check_constraints = ON;";
        by_hand(&site.folder, &format!("{unchecked}{does}"));
        let before = site.everything();
        let refused = publishes(&publisher, &planned, by_the_file());
        assert_eq!(refused, Err(Refused::Draft(expected)), "{does}");
        assert_eq!(site.everything(), before);
    }

    // The entry says that a person has opened it, or there are two that say how.
    let file = Site::empty().by_the_file().actor.to_stored();
    let file = file.reveal_personal();
    let (site, draft) = renamed();
    by_hand(
        &site.folder,
        &format!("UPDATE model_draft SET author = '{file}'"),
    );
    assert_eq!(refused_for_the_file(&site, draft), nobody());
    let (mut site, draft) = renamed_by(&Site::by_the_file);
    let by = site.by_the_file();
    let entry = Entry::of(Act {
        stamp: by.stamp,
        source: None,
        operation: None,
        actor: by.actor,
        subject: Subject::of(draft),
        others: Vec::new(),
        outcome: Some(Outcome::Applied),
        body: DraftOpened {
            reverses: None,
            title: "The node file",
        },
    });
    let entry = entry.unwrap();
    assert!(
        site.writer
            .change(|change| journal::append(change, &entry))
            .is_ok()
    );
    assert_eq!(refused_for_the_file(&site, draft), nobody());
}

/// After every page that a start writes for its draft, from before it is opened until it is whole.
#[test]
fn a_draft_that_a_start_has_left_is_neither_published_nor_filled_on_by_the_next_one() {
    let mut site = Site::empty();
    site.head(None, &json!({}));
    let theirs = site.open(9);
    let file = site.by_the_file();
    let from = site.folder.length_of_log();
    let filler = site.opens_marked(1, of_the_file(3), &file).unwrap();
    let filler = partly(site.fills(filler, 1..3));
    let whole = site.fills(filler, 3..4);
    assert!(matches!(whole, Ok(Filled::Whole(_))), "{whole:?}");
    let to = site.folder.length_of_log();
    let by = by_the_file();
    let mut left_with = BTreeSet::new();
    for log in (from..=to).step_by(FRAME) {
        let mut left = site.on(site.folder.as_after_a_kill(log));
        let publisher = willing(&left);
        let found = left.read(id(1)).ok();
        if let Some(draft) = &found {
            let here = left.first_page(id(1)).changes.len();
            left_with.insert(Some((here, draft.filling.is_some())));
            if let Some(mark) = draft.filling {
                assert_eq!(mark, of_the_file(3));
                let planned = publisher.plan(id(1)).unwrap();
                let refused = publishes(&publisher, &planned, by);
                let is_not_valid =
                    matches!(refused, Err(Refused::Plan(PlanRefused::NotValid { .. })));
                assert!(is_not_valid, "{refused:?}");
                let more = json!([["point", pt(9), { "name": "Pump" }]]);
                let refused = unprepared(left.try_change(draft.at, &more));
                assert_eq!(refused, DraftRefused::BeingFilled(mark));
            }
        } else {
            left_with.insert(None);
        }
        let all = left.discard_all_of_the_file().unwrap();
        assert_eq!(all.discarded, usize::from(found.is_some()));
        assert_eq!(left.read(theirs.id).unwrap().state, State::Open);

        // The next start fills one of its own.
        let filler = left.opens_marked(2, of_the_file(1), &file).unwrap();
        assert!(left.fills(filler, 5..6).is_ok());
        let planned = publisher.plan(id(2)).unwrap();
        assert!(publishes(&publisher, &planned, by).is_ok());
        let only = json!({ "point": { pt(5): { "name": "Fan 5" } } });
        assert_eq!(head(&mut left).1, documents(&only));
    }
    let expected = [None, Some((0, true)), Some((2, true)), Some((3, false))];
    assert_eq!(left_with, expected.into());
}

/// It stays open for good, on rows that the next starts and a person change as well.
#[test]
fn a_draft_of_the_node_file_that_its_index_has_lost_is_in_nobodys_way() {
    let mut site = Site::empty();
    site.head(None, &json!({}));
    let file = site.by_the_file();
    let filler = site.opens_marked(1, of_the_file(3), &file).unwrap();
    let _left = partly(site.fills(filler, 1..3));
    by_hand(&site.folder, &lost(1));
    let publisher = willing(&site);
    let sees_it = |planned: &Planned| {
        let others = planned.plan.other_drafts.drafts.first();
        let others = others.iter().map(|it| (it.draft, it.title.clone()));
        others.collect::<Vec<_>>() == [(id(1), None)]
    };
    for start in 1..3 {
        let all = site.discard_all_of_the_file().unwrap();
        assert_eq!((all.discarded, all.altered), (0, 1), "{start}");
        let filler = site.opens_marked(start + 1, of_the_file(1), &file).unwrap();
        assert!(site.fills(filler, start..start + 1).is_ok());
        let planned = publisher.plan(id(start + 1)).unwrap();
        assert!(sees_it(&planned), "{start}");
        let published = publishes(&publisher, &planned, by_the_file());
        assert!(published.is_ok(), "{start}: {published:?}");
    }
    let theirs = site.open(9);
    site.change(theirs, &json!([["point", pt(1), { "name": "Pump" }]]));
    assert!(sees_it(&publisher.plan(theirs.id).unwrap()));
}

/// The entry of its opening has no revisions that it would reverse, and everybody reads who is at work.
#[test]
fn a_draft_that_the_node_file_fills_is_no_rollback_anywhere() {
    let mut site = Site::empty();
    site.head(None, &json!({}));
    let file = site.by_the_file();
    let _filler = site.opens_marked(1, of_the_file(3), &file).unwrap();
    let (kind, _, body) = site.entries().pop().unwrap();
    assert_eq!(kind, "model.draft.opened");
    assert_eq!(body, json!({ "title": "Roll back" }));
    let findings = willing(&site).plan(id(1)).unwrap().plan.findings;
    let says = findings.first()[0].to_string();
    let expected = "the draft is still being filled by the node file, and 0 of 3 changes are here.";
    assert!(says.starts_with(expected), "{says}");
}
