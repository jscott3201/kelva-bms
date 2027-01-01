//! A restart, a kill, a store that refuses, a file that somebody has altered, and where a person's name goes.

use super::*;
use crate::plan::tests::pt;
use crate::publish::tests::willing;
use crate::publish::{PublishedBy, Request};
use crate::revision::{Part, Unreadable};

/// What somebody does to a draft, inside a change.
type Does = Box<dyn Fn(&Transaction<'_>) -> Result<(), DraftRefused>>;

/// Everything that somebody can do who has seen `draft`, which has one change. To publish it is a revision as well.
fn steps(site: &mut Site, draft: DraftRef) -> [(&'static str, Does); 5] {
    let by = site.by();
    let blower = named("Blower");
    let add = site.prepared(draft, &[point("pt_2", Some(&blower))]);
    let [open, add, take_back, discard] = [
        open(id(2), "Another one", &by),
        add,
        site.taking_back(draft, 1),
        discard(draft, &by),
    ]
    .map(|step| {
        let step = step.unwrap();
        Box::new(move |change: &Transaction<'_>| step.store(change).map(drop)) as Does
    });
    [
        ("open", open),
        ("add", add),
        ("take back", take_back),
        ("discard", discard),
        ("publish", Box::new(move |change| publish_as(change, draft))),
    ]
}

/// A site with a draft that has one change, of `pt_1`.
fn drafted() -> (Site, DraftRef) {
    let mut site = Site::new();
    let draft = site.open(1);
    let blower = named("Blower");
    let draft = site.add(draft, &[point("pt_1", Some(&blower))]);
    (site, draft)
}

/// Without the draft the sections say what a revision has made of a row. A store that fails is another matter.
#[test]
fn what_a_revision_has_made_of_a_row_is_an_error_only_when_the_store_fails() {
    let mut site = Site::empty();
    let draft = site.open(1);
    let point = pt(1);
    let draft = site.change(draft, &json!([["point", point, named("Blower")]]));
    // It is held against the entry of its publication.
    let publisher = willing(&site);
    let published = publisher.publish(&Request {
        plan: publisher.plan(draft.id).unwrap().plan.token,
        by: PublishedBy::Actor(&site.by().actor),
        summary: "Fan renamed",
        operation: None,
    });
    assert!(published.is_ok());
    let is_known = |site: &mut Site| {
        let rows = [("point", &*point)].into_iter();
        let made = |moment: &Transaction<'_>| made_in(moment, 1, rows).map(|it| it.is_some());
        site.writer.read(made)
    };
    assert_eq!(is_known(&mut site), Ok(true));
    by_hand(&site.folder, &lost(1));
    assert_eq!(is_known(&mut site), Ok(false));
    by_hand(&site.folder, "ALTER TABLE model_draft RENAME title TO it");
    let refused = is_known(&mut site);
    assert!(
        matches!(refused, Err(DraftRefused::Store(_))),
        "{refused:?}"
    );
}

#[test]
fn a_draft_is_there_as_it_was_after_the_node_starts_again() {
    let (mut site, draft) = drafted();
    let draft = site.take_back(draft, 1);
    let blower = named("Blower");
    let draft = site.add(draft, &[point("pt_2", Some(&blower))]);
    let step = site.taking_back(draft, 2).unwrap();
    let (before, found, changes) = (
        site.everything(),
        site.read(id(1)).unwrap(),
        site.changes(id(1)),
    );
    let mut site = site.after_a_restart();
    assert_eq!(site.everything(), before);
    assert_eq!(site.read(id(1)), Ok(found));
    assert_eq!(site.changes(id(1)), changes);
    // It goes on from there.
    assert_eq!(site.store(&step).unwrap().revision, 5);
}

/// The first of the two moments is when everything of the step is done and nothing is stored.
#[test]
fn a_kill_leaves_a_draft_without_the_step_or_with_all_of_it() {
    for at in 0..5 {
        let (mut site, draft) = drafted();
        let (what, step) = &steps(&mut site, draft)[at];
        let before = site.everything();
        let mut killed = None;
        let stored = site.writer.change(|change| {
            step(change)?;
            let log = site.folder.length_of_log();
            killed = Some(site.folder.as_after_a_kill(log));
            Ok::<_, DraftRefused>(())
        });
        assert!(stored.is_ok(), "{what}");
        let after = site.everything();
        let left = site.folder.as_after_a_kill(site.folder.length_of_log());
        for (folder, expected) in [(killed.unwrap(), before), (left, after)] {
            let writer = writer(&folder);
            let site = Site {
                folder,
                writer,
                clock: site.clock.clone(),
                stamps: site.stamps.clone(),
            };
            assert!(site.everything() == expected, "{what}");
        }
    }
}

/// Each of the four tables in turn takes nothing more, wherever the step is by then.
#[test]
fn a_step_of_which_the_store_refuses_a_part_leaves_neither_the_draft_nor_the_entry() {
    let writes = [
        ("open", ["INSERT ON model_draft", "INSERT ON base_journal"]),
        (
            "add",
            ["UPDATE ON model_draft", "INSERT ON model_draft_change"],
        ),
        (
            "take back",
            ["UPDATE ON model_draft", "UPDATE ON model_draft_change"],
        ),
        (
            "discard",
            ["UPDATE ON model_draft", "INSERT ON base_journal"],
        ),
        // The revision is there by the time that the draft is refused.
        (
            "publish",
            [
                "UPDATE ON model_draft",
                "UPDATE OF site_revision ON model_draft",
            ],
        ),
    ];
    for (at, (name, statements)) in writes.into_iter().enumerate() {
        for statement in statements {
            let (mut site, draft) = drafted();
            let (what, step) = &steps(&mut site, draft)[at];
            assert_eq!(*what, name);
            let before = site.everything();
            // It lets the row in first.
            let trigger = format!(
                "CREATE TRIGGER refuses AFTER {statement} BEGIN SELECT RAISE(ABORT, 'no'); END"
            );
            by_hand(&site.folder, &trigger);
            let refusal = refused(site.writer.change(step));
            let of_the_store = match &refusal {
                DraftRefused::Store(_) => statement.contains("model"),
                DraftRefused::Journal(_) => statement.contains("journal"),
                _ => false,
            };
            assert!(of_the_store, "{what}, {statement}: {refusal:?}");
            assert_eq!(site.everything(), before, "{what}, {statement}");
            by_hand(&site.folder, "DROP TRIGGER refuses");
            // The same step is taken when the store takes it.
            assert!(site.writer.change(step).is_ok(), "{what}, {statement}");
        }
    }
}

/// Some drafts still fit. The first one that does not is not there, and neither is its entry.
#[test]
fn a_disk_that_fills_up_has_every_draft_with_its_entry() {
    let mut site = Site::new();
    let mut pages = None;
    let mut full = false;
    for number in 1..=250 {
        let step = open(id(number), "Rename the fans", &site.by()).unwrap();
        let answer = site.writer.change(|change| {
            let count = change.pragma_query_value(None, "page_count", |row| row.get::<_, i64>(0));
            let most = *pages.get_or_insert(count.map_err(StoreError::from)?);
            let set = change.pragma_update_and_check(None, "max_page_count", most, |_| Ok(()));
            set.map_err(StoreError::from)?;
            step.store(change)
        });
        let entries = site.entries().len();
        if answer.is_ok() {
            assert_eq!(entries, usize::from(number));
            continue;
        }
        let refusal = refused(answer);
        let is_full = matches!(
            refusal,
            DraftRefused::Store(StoreError::Full)
                | DraftRefused::Journal(journal::NotAppended::Store(StoreError::Full))
        );
        assert!(is_full, "{refusal:?}");
        assert_eq!(entries, usize::from(number) - 1);
        assert_eq!(
            site.read(id(number)),
            Err(DraftRefused::NoSuchDraft(id(number)))
        );
        assert!(site.read(id(number - 1)).is_ok());
        full = true;
        break;
    }
    assert!(full);
}

/// Nobody can say what a row was then.
#[test]
fn a_change_on_a_head_that_is_altered_is_refused() {
    for (does, part) in [
        (
            "UPDATE model_section_part SET document = replace(document, 'Fan', 'Van')",
            Part::OfSection(Section::Drivers, PartName::WITHOUT_ID),
        ),
        (
            "UPDATE model_revision SET publisher = 'somebody else'",
            Part::Record,
        ),
        ("DELETE FROM model_revision", Part::Row),
    ] {
        let (mut site, draft) = drafted();
        by_hand(
            &site.folder,
            &format!("PRAGMA ignore_check_constraints = ON; {does}"),
        );
        let blower = named("Blower");
        let add = site.prepared(draft, &[point("pt_2", Some(&blower))]);
        let altered = Unreadable::Altered { revision: 1, part };
        assert_eq!(unprepared(add), DraftRefused::Revision(altered), "{does}");
        // The draft itself is as it was.
        assert_eq!(site.changes(id(1)).len(), 1);
    }
}

#[test]
fn tables_of_another_shape_are_refused_before_anything_is_written() {
    for does in [
        "ALTER TABLE model_draft ADD COLUMN colour TEXT",
        "ALTER TABLE model_draft_change ADD COLUMN colour TEXT",
        "DROP INDEX model_draft_change_by_draft",
    ] {
        let (site, _) = drafted();
        let Site { folder, writer, .. } = site;
        drop(writer);
        by_hand(&folder, does);
        let store = Store::open(&folder.file()).unwrap();
        let writer = store.writer(&tables());
        assert!(matches!(writer, Err(StoreError::OtherShape(_))), "{does}");
    }
}

/// It is in the columns that say who somebody is, and nowhere else. What goes into the log has none of it.
#[test]
fn a_persons_name_is_only_where_somebody_asks_who_it_was() {
    let (mut site, draft) = drafted();
    let draft = site.take_back(draft, 1);
    let by = site.by();
    let shown = format!(
        "{by:?} {:?} {:?}",
        site.read(id(1)).unwrap(),
        site.changes(id(1))
    );
    assert!(!shown.contains("Ada"), "{shown}");
    let name = Personal::new(PERSON.to_owned());
    assert_eq!(site.changes(id(1))[0].by.name, Some(name));

    let reader = Connection::open(site.folder.file()).unwrap();
    let elsewhere = "SELECT (SELECT group_concat(id || title || state) FROM model_draft) || \
         (SELECT group_concat(source || record || key || before || after) FROM model_draft_change) || \
         (SELECT group_concat(kind || subject || body) FROM base_journal)";
    let elsewhere: String = reader.query_row(elsewhere, [], |row| row.get(0)).unwrap();
    assert!(!elsewhere.contains("Ada"), "{elsewhere}");

    // Also when a step is refused.
    let moved = discard(
        DraftRef {
            revision: 1,
            ..draft
        },
        &by,
    )
    .unwrap();
    let refusal = refused(site.store(&moved));
    assert!(!format!("{refusal} {refusal:?}").contains("Ada"));
}
