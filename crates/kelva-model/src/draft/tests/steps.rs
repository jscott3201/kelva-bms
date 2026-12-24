//! The state of a draft, its revision, and what the journal says of it.

use super::*;

/// Every step on a draft, as somebody prepares it who has seen `draft`. The draft has one change, of `pt_1`.
fn every_step(site: &mut Site, draft: DraftRef) -> [(&'static str, Prepared); 3] {
    let blower = named("Blower");
    let add = site.prepared(draft, &[point("pt_2", Some(&blower))]);
    let take_back = site.taking_back(draft, 1);
    let discard = discard(draft, &site.by());
    [("add", add), ("take back", take_back), ("discard", discard)]
        .map(|(what, step)| (what, step.unwrap()))
}

/// Says of `draft` that it is the present head, as whoever publishes does.
fn publish_draft(site: &mut Site, draft: DraftRef) -> Result<Digests, ChangeError<DraftRefused>> {
    site.writer.change(|change| {
        let head = revision::head_record(change)?.unwrap();
        published(change, draft, &head.digests)?;
        Ok(head.digests)
    })
}

#[test]
fn a_new_draft_is_open_and_says_who_opened_it_and_when() {
    let mut site = Site::new();
    let by = site.by();
    let draft = site.open(1);
    let expected = DraftRef {
        id: id(1),
        revision: 1,
    };
    assert_eq!(draft, expected);
    let found = site.read(id(1)).unwrap();
    assert_eq!(found.at, draft);
    assert_eq!(found.title, "Rename the fans");
    assert_eq!(found.author, by.actor.words());
    assert_eq!(found.author.name, Some(Personal::new(PERSON.to_owned())));
    assert_eq!(found.opened_at, site.clock.clock().now().civil());
    assert_eq!(found.state, State::Open);
    assert_eq!(found.discarded, None);
    assert_eq!(site.changes(id(1)), []);
}

/// Whoever it was that gave it up, and also after a restart. The one who opened it is somebody else.
#[test]
fn a_draft_that_is_discarded_says_who_did_it_and_when_as_its_entry_does() {
    let name = || Name::new("Grace \"Example\"").unwrap();
    let person = Who::Person {
        id: id(3),
        name: name(),
    };
    let agent = Who::Agent {
        id: id(4),
        name: name(),
        sponsor: Some(id(9)),
    };
    for who in [person, agent, Who::AtTheDevice] {
        let mut site = Site::new();
        let draft = site.open(1);
        site.clock.advance(Duration::from_micros(61_000_001));
        let by = By {
            actor: Actor {
                who,
                session: None,
                origin: Some(Personal::new(Mark::new("192.0.2.7").unwrap())),
            },
            ..site.by()
        };
        let step = discard(draft, &by).unwrap();
        site.store(&step).unwrap();
        let found = site.read(id(1)).unwrap();
        let (who, at) = found.discarded.clone().unwrap();
        assert_eq!(who, by.actor.words());
        assert_eq!(at, site.clock.clock().now().civil());
        assert_ne!((&who, at), (&found.author, found.opened_at));

        let sql = "SELECT actor_kind, actor, actor_name, actor_sponsor, actor_session, actor_origin, actor_known, \
                   at_utc_us FROM base_journal WHERE kind = 'model.draft.discarded'";
        let reader = Connection::open(site.folder.file()).unwrap();
        let entry = reader.query_row(sql, [], |row| {
            let entry = ActorWords {
                kind: row.get(0)?,
                id: row.get(1)?,
                name: row.get::<_, Option<_>>(2)?.map(Personal::new),
                sponsor: row.get(3)?,
                session: row.get(4)?,
                origin: row.get::<_, Option<_>>(5)?.map(Personal::new),
                known: row.get(6)?,
            };
            Ok((entry, revision::time_from_micros(row.get(7)?).unwrap()))
        });
        assert_eq!(entry.unwrap(), (who, at));

        let mut site = site.after_a_restart();
        assert_eq!(site.read(id(1)), Ok(found));
    }
}

#[test]
fn a_draft_that_nobody_opened_can_be_neither_read_nor_changed() {
    let mut site = Site::new();
    let draft = DraftRef {
        id: id(1),
        revision: 1,
    };
    let before = site.everything();
    let none = DraftRefused::NoSuchDraft(id(1));
    assert_eq!(site.read(id(1)), Err(none.clone()));
    assert_eq!(site.page(id(1), 0), Err(none.clone()));
    let blower = named("Blower");
    let add = site.prepared(draft, &[point("pt_1", Some(&blower))]);
    assert_eq!(unprepared(add), none);
    assert_eq!(unprepared(site.taking_back(draft, 1)), none);
    let discard = discard(draft, &site.by()).unwrap();
    assert_eq!(refused(site.store(&discard)), none);
    assert_eq!(refused(publish_draft(&mut site, draft)), none);
    assert_eq!(site.everything(), before);
}

/// The journal has the two ends of a draft's life. What is between them is in the rows of the draft.
#[test]
fn a_draft_that_is_opened_or_discarded_has_an_entry_and_its_changes_have_none() {
    let mut site = Site::new();
    let draft = site.open(1);
    let blower = named("Blower");
    let draft = site.add(draft, &[point("pt_1", Some(&blower))]);
    let draft = site.take_back(draft, 1);
    let opened = (
        "model.draft.opened".to_owned(),
        id::<kelva_base::id::kind::Draft>(1).to_string(),
        json!({ "title": "Rename the fans" }),
    );
    assert_eq!(site.entries(), std::slice::from_ref(&opened));
    site.clock.advance(Duration::from_secs(60));
    site.discard(draft);
    let discarded = (
        "model.draft.discarded".to_owned(),
        opened.1.clone(),
        json!({ "revision": 3 }),
    );
    assert_eq!(site.entries(), [opened, discarded]);

    // Who, how the node knows it, with what, what came of it and when, each as the step was given it.
    let reader = Connection::open(site.folder.file()).unwrap();
    let sql = "SELECT concat_ws(' ', actor_kind, actor, actor_name, actor_known, actor_session, operation, outcome, \
               at_utc_us - 1766400000000000) FROM base_journal ORDER BY sequence";
    let mut query = reader.prepare(sql).unwrap();
    let entries = query.query_map([], |row| row.get(0)).unwrap();
    let entries: Vec<String> = entries.map(Result::unwrap).collect();
    let person: kelva_base::id::PersonId = id(9);
    let by = format!("person {person} {PERSON} signed_in session-4 draft.change applied");
    assert_eq!(entries, [format!("{by} 0"), format!("{by} 60000000")]);
}

#[test]
fn a_draft_that_is_published_names_the_site_revision_and_has_no_entry_of_its_own() {
    let mut site = Site::new();
    let draft = site.open(1);
    let blower = named("Blower");
    let draft = site.add(draft, &[point("pt_1", Some(&blower))]);
    publish_draft(&mut site, draft).unwrap();
    let found = site.read(id(1)).unwrap();
    assert_eq!(found.state, State::Published(1));
    // The revision says who and when.
    assert_eq!(found.discarded, None);
    assert_eq!(found.at.revision, 3);
    assert_eq!(site.changes(id(1)).len(), 1);
    // The one of the opening.
    assert_eq!(site.entries().len(), 1);
}

#[test]
fn a_draft_that_is_discarded_or_published_stays_readable_and_takes_nothing_any_more() {
    for state in [State::Discarded, State::Published(1)] {
        let mut site = Site::new();
        let draft = site.open(1);
        let blower = named("Blower");
        let draft = site.add(draft, &[point("pt_1", Some(&blower))]);
        // Whoever has prepared a step before that comes too late.
        let mut late = every_step(&mut site, draft).to_vec();
        let end = DraftRef {
            revision: 3,
            ..draft
        };
        if state == State::Discarded {
            assert_eq!(site.discard(draft), end);
        } else {
            publish_draft(&mut site, draft).unwrap();
        }
        let before = site.everything();
        let found = site.read(id(1)).unwrap();
        assert_eq!((found.at, found.state), (end, state));
        assert_eq!(found.title, "Rename the fans");
        let kept = site.changes(id(1));
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].after, Some(blower.clone()));

        let closed = DraftRefused::NotOpen(state);
        for (what, step) in &late {
            assert_eq!(refused(site.store(step)), closed, "{what}");
        }
        // Also with the revision that it has now.
        for draft in [draft, end] {
            let add = site.prepared(draft, &[point("pt_2", Some(&blower))]);
            assert_eq!(unprepared(add), closed);
            assert_eq!(unprepared(site.taking_back(draft, 1)), closed);
            let discard = discard(draft, &site.by()).unwrap();
            assert_eq!(refused(site.store(&discard)), closed);
            assert_eq!(refused(publish_draft(&mut site, draft)), closed);
        }
        late.clear();
        assert_eq!(site.everything(), before);
    }
}

/// Each step is on what its caller has seen. Nothing of the second one is stored, and it is told the present revision.
#[test]
fn of_two_steps_on_the_same_revision_of_a_draft_the_second_is_refused() {
    for first in 0..3 {
        for second in 0..3 {
            let mut site = Site::new();
            let draft = site.open(1);
            let blower = named("Blower");
            let draft = site.add(draft, &[point("pt_1", Some(&blower))]);
            let steps = every_step(&mut site, draft);
            let after = site.store(&steps[first].1).unwrap();
            assert_eq!(after.revision, 3);
            let before = site.everything();
            // Another connection, as another person has one.
            let mut other = writer(&site.folder);
            let answer = refused(other.change(|change| steps[second].1.store(change)));
            let (first, second) = (steps[first].0, steps[second].0);
            if first == "discard" {
                let closed = DraftRefused::NotOpen(State::Discarded);
                assert_eq!(answer, closed, "{first}, {second}");
            } else {
                let moved = DraftRefused::Moved {
                    given: 2,
                    present: 3,
                };
                assert_eq!(answer, moved, "{first}, {second}");
            }
            assert_eq!(site.everything(), before, "{first}, {second}");
        }
    }
}

#[test]
fn a_step_on_another_revision_than_the_present_one_is_refused() {
    let mut site = Site::new();
    let draft = site.open(1);
    let blower = named("Blower");
    let present = site.add(draft, &[point("pt_1", Some(&blower))]);
    let before = site.everything();
    for given in [0, 1, 3, u64::MAX] {
        let draft = DraftRef {
            revision: given,
            ..present
        };
        let moved = DraftRefused::Moved { given, present: 2 };
        let add = site.prepared(draft, &[point("pt_2", Some(&blower))]);
        assert_eq!(unprepared(add), moved);
        assert_eq!(unprepared(site.taking_back(draft, 1)), moved);
        let discard = discard(draft, &site.by()).unwrap();
        assert_eq!(refused(site.store(&discard)), moved);
        assert_eq!(refused(publish_draft(&mut site, draft)), moved);
    }
    assert_eq!(site.everything(), before);
}

/// Whoever publishes a draft publishes what they have seen of it. A revision without its draft would be one that nobody
/// can account for, so it goes as well.
#[test]
fn a_draft_that_has_moved_takes_the_revision_along_that_was_to_be_made_of_it() {
    let mut site = Site::new();
    let seen = site.open(1);
    let blower = named("Blower");
    let present = site.add(seen, &[point("pt_1", Some(&blower))]);
    let before = site.everything();
    let moved = DraftRefused::Moved {
        given: 1,
        present: 2,
    };
    let done = site.writer.change(|change| publish_as(change, seen));
    assert_eq!(refused(done), moved);
    assert_eq!(site.everything(), before);
    // With what it is now, both are stored.
    let done = site.writer.change(|change| publish_as(change, present));
    assert!(done.is_ok());
    assert_eq!(site.read(id(1)).unwrap().state, State::Published(2));
    let head = site.writer.read(revision::head_record).unwrap().unwrap();
    assert_eq!(head.digests.revision(), 2);
}

/// Nobody can say of a draft that it is an older revision, one that is not stored, or the one that another draft is.
#[test]
fn a_draft_becomes_only_the_head_and_no_two_drafts_become_the_same() {
    let mut site = Site::new();
    let old = site.writer.read(revision::head_record).unwrap().unwrap();
    let (one, two) = (site.open(1), site.open(2));
    let mut gone = None;
    let given_up = site.writer.change(|change| {
        gone = Some(publish_next(change));
        Err::<(), _>(DraftRefused::Title)
    });
    assert_eq!(refused(given_up), DraftRefused::Title);
    let gone = gone.unwrap();
    let head = site.publish(&[("pt_1", "Theirs")]);
    // The revision that was given up had the number of the head, and something else in it.
    assert_eq!(gone.revision(), head.revision());
    let before = site.everything();
    for (digests, number) in [(&old.digests, 1), (&gone, 2)] {
        let done = site.writer.change(|change| published(change, one, digests));
        assert_eq!(refused(done), DraftRefused::NotTheHead(number));
    }
    assert_eq!(site.everything(), before);

    let done = site.writer.change(|change| published(change, one, &head));
    assert!(done.is_ok());
    let before = site.everything();
    let done = site.writer.change(|change| published(change, two, &head));
    assert_eq!(refused(done), DraftRefused::IsAnotherDraft(2));
    assert_eq!(site.everything(), before);
}

/// Eight at once, each with a connection of its own.
#[test]
fn of_many_writers_with_the_same_revision_one_is_stored() {
    let mut site = Site::new();
    let draft = site.open(1);
    let names: Vec<_> = (0..8).map(|at| named(&format!("Fan {at}"))).collect();
    let steps: Vec<_> = names
        .iter()
        .map(|name| site.prepared(draft, &[point("pt_1", Some(name))]).unwrap())
        .collect();
    let folder = &site.folder;
    let start = std::sync::Barrier::new(steps.len());
    let answers: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = steps
            .iter()
            .map(|step| {
                let start = &start;
                scope.spawn(move || {
                    let mut writer = writer(folder);
                    start.wait();
                    writer.change(|change| step.store(change))
                })
            })
            .collect();
        threads.into_iter().map(|it| it.join().unwrap()).collect()
    });
    let stored: Vec<_> = (0..8).filter(|at| answers[*at].is_ok()).collect();
    assert_eq!(stored.len(), 1, "{answers:?}");
    for answer in answers.into_iter().filter(Result::is_err) {
        let moved = DraftRefused::Moved {
            given: 1,
            present: 2,
        };
        assert_eq!(refused(answer), moved);
    }
    let kept = site.changes(id(1));
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].after.as_ref(), Some(&names[stored[0]]));
}

/// As somebody does who does not know whether the first try was stored.
#[test]
fn a_step_that_is_tried_again_is_not_taken_twice() {
    let mut site = Site::new();
    let opening = open(id(1), "Rename the fans", &site.by()).unwrap();
    let draft = site.store(&opening).unwrap();
    let before = site.everything();
    assert_eq!(refused(site.store(&opening)), DraftRefused::IdTaken(id(1)));
    // Also when it has gone on since.
    let blower = named("Blower");
    let adding = site
        .prepared(draft, &[point("pt_1", Some(&blower))])
        .unwrap();
    assert_eq!(site.everything(), before);
    site.store(&adding).unwrap();
    assert_eq!(refused(site.store(&opening)), DraftRefused::IdTaken(id(1)));
    let moved = DraftRefused::Moved {
        given: 1,
        present: 2,
    };
    assert_eq!(refused(site.store(&adding)), moved);
    assert_eq!(site.changes(id(1)).len(), 1);
    assert_eq!(site.entries().len(), 1);
}

#[test]
fn a_draft_is_not_told_apart_from_another_one_by_its_title() {
    let mut site = Site::new();
    let (one, two) = (site.open(1), site.open(2));
    let blower = named("Blower");
    let one = site.add(one, &[point("pt_1", Some(&blower))]);
    site.discard(one);
    assert_eq!(site.read(id(2)).unwrap().at, two);
    assert_eq!(site.read(id(2)).unwrap().state, State::Open);
    assert_eq!(site.changes(id(2)), []);
}
