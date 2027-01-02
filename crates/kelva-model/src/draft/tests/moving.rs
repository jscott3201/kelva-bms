//! A site that moves on while somebody edits a draft: nobody undoes in silence what somebody else has published.

use super::*;
use crate::revision::{Part, Unreadable};

/// That the change `at` is of a row that is another one in the revision `head`.
fn row_moved(at: usize, (record, key): (&str, &str), head: u64) -> DraftRefused {
    let (record, key) = (record.to_owned(), key.to_owned());
    let row = RowId { record, key };
    let why = NotAChange::RowMoved { row, head };
    DraftRefused::Change { at, why }
}

/// The revision that the row of each change was read in, and what it was.
fn read(site: &mut Site) -> Vec<(Option<u64>, Option<Fields>)> {
    let changes = site.changes(id(1)).into_iter();
    changes.map(|it| (it.read_in, it.before)).collect()
}

/// On the records of the node: somebody takes a right away while the author adds another one to what they have read
/// before.
#[test]
fn a_right_that_somebody_has_taken_away_does_not_come_back_with_an_edit_of_what_was_there_before() {
    let mut site = Site::new();
    let role = |rights: Value| fields(json!({ "rights": rights }));
    let access = |rights: Value| {
        let document = json!({ "role": { "operator": role(rights) } });
        SectionDocument::of(RECORDS, Section::Access, &document).unwrap()
    };
    let publish = |site: &mut Site, base, rights| {
        publish_on(&mut site.writer, Some(base), &[access(rights)]).unwrap();
    };
    publish(&mut site, 1, json!(["read", "command"]));
    let draft = site.open(1);
    publish(&mut site, 2, json!(["read"]));

    let by = site.by();
    let mut edit = |read_in, rights| {
        let after = role(rights);
        let change = RowChange {
            record: "role",
            key: "operator",
            after: Some(&after),
            reason: None,
        };
        let (writer, source) = (&mut site.writer, Source::Workspace);
        writer.read(|moment| add(moment, draft, Some(read_in), &[change], source, &by))
    };
    let stale = edit(2, json!(["read", "command", "acknowledge"]));
    let moved = row_moved(0, ("role", "operator"), 3);
    assert_eq!(unprepared(stale), moved);
    // Whoever has read the head can add it to what is there now.
    let step = edit(3, json!(["read", "acknowledge"])).unwrap();
    site.store(&step).unwrap();
    let kept = site.writer.read(|moment| changes(moment, id(1), 0));
    assert_eq!(kept.unwrap().changes[0].before, Some(role(json!(["read"]))));
}

/// That is so for whatever the author wants of the row.
#[test]
fn a_change_of_a_row_that_somebody_has_edited_removed_or_created_since_is_refused() {
    let blower = named("Blower");
    let pump = ("pt_2", "Pump");
    for (what, key, now) in [
        ("edited", "pt_1", vec![("pt_1", "Theirs"), pump]),
        ("removed", "pt_1", vec![pump]),
        (
            "created",
            "pt_3",
            vec![("pt_1", "Fan"), pump, ("pt_3", "Theirs")],
        ),
    ] {
        let mut site = Site::new();
        let draft = site.open(1);
        site.publish(&now);
        let before = site.everything();
        for after in [Some(&blower), None] {
            let change = point(key, after);
            let stale = site.prepared_on(draft, Some(1), &[change]);
            assert_eq!(unprepared(stale), row_moved(0, ("point", key), 2), "{what}");
            // It is told apart from the others of its call, of which none is taken.
            let changes = [point("pt_2", None), change];
            let stale = site.prepared_on(draft, Some(1), &changes);
            assert_eq!(unprepared(stale), row_moved(1, ("point", key), 2), "{what}");
        }
        assert_eq!(site.everything(), before);
        let read_again = site.prepared_on(draft, Some(2), &[point(key, Some(&blower))]);
        assert!(read_again.is_ok(), "{what}");
    }
}

/// Also when somebody has changed the row and put it back.
#[test]
fn a_change_goes_through_when_only_other_rows_have_moved() {
    let mut site = Site::new();
    let draft = site.open(1);
    let blower = named("Blower");
    site.publish(&[("pt_1", "Theirs"), ("pt_2", "Pump")]);
    site.publish(&[("pt_1", "Fan"), ("pt_2", "Another pump"), ("pt_3", "New")]);
    // The device has the key of a point that is new.
    let device = RowChange {
        record: "device",
        ..point("pt_3", Some(&blower))
    };
    let changes = [
        point("pt_1", Some(&blower)),
        point("pt_4", Some(&blower)),
        device,
    ];
    let step = site.prepared_on(draft, Some(1), &changes).unwrap();
    let draft = site.store(&step).unwrap();

    // Another section, which nobody has touched.
    let meaning = fields(json!({ "class": "Fan_Status" }));
    let change = RowChange {
        record: "point_meaning",
        ..point("pt_1", Some(&meaning))
    };
    let step = site.prepared_on(draft, Some(1), &[change]).unwrap();
    site.store(&step).unwrap();
    let new = (Some(1), None);
    let expected = [(Some(1), Some(named("Fan"))), new.clone(), new.clone(), new];
    assert_eq!(read(&mut site), expected);
}

/// Whoever has read a site without a revision has read no row.
#[test]
fn a_change_from_before_the_first_revision_brings_only_what_nobody_else_has_brought() {
    let mut site = Site::new();
    let draft = site.open(1);
    let blower = named("Blower");
    let stale = site.prepared_on(draft, None, &[point("pt_1", Some(&blower))]);
    assert_eq!(unprepared(stale), row_moved(0, ("point", "pt_1"), 1));
    let step = site.prepared_on(draft, None, &[point("pt_3", Some(&blower))]);
    let draft = site.store(&step.unwrap()).unwrap();
    // It stays so with a later change.
    let step = site.prepared_on(draft, Some(1), &[point("pt_3", None)]);
    site.store(&step.unwrap()).unwrap();
    assert_eq!(read(&mut site), [(None, None), (None, Some(blower))]);
}

/// What the caller has read of the row is what the draft has made of it, or its revision would be another one. A client
/// that always names the newest revision does not hide from the plan that somebody else has published the row since.
#[test]
fn every_change_of_a_row_keeps_the_revision_that_the_first_one_was_read_in() {
    let mut site = Site::new();
    let draft = site.open(1);
    let (one, two, three) = (named("One"), named("Two"), named("Three"));
    let draft = site.add(draft, &[point("pt_1", Some(&one))]);
    site.publish(&[("pt_1", "Theirs"), ("pt_2", "Pump")]);
    // Twice in one call too. The other row is read in the newest one.
    let changes = [
        point("pt_1", Some(&two)),
        point("pt_1", Some(&three)),
        point("pt_2", Some(&two)),
        point("pt_2", None),
    ];
    let step = site.prepared_on(draft, Some(2), &changes).unwrap();
    let draft = site.store(&step).unwrap();
    let mut expected = vec![
        (Some(1), Some(named("Fan"))),
        (Some(1), Some(one)),
        (Some(1), Some(two.clone())),
        (Some(2), Some(named("Pump"))),
        (Some(2), Some(two.clone())),
    ];
    assert_eq!(read(&mut site), expected);

    // An older one that the caller has read by then is as good, because the row is the draft's.
    let older = site.prepared_on(draft, Some(1), &[point("pt_1", Some(&two))]);
    assert!(older.is_ok());

    // Once every change of it is taken back it is a row of the site again, and is read anew.
    let draft = site.take_back(draft, 3);
    let draft = site.take_back(draft, 2);
    let step = site.prepared_on(draft, Some(2), &[point("pt_1", Some(&two))]);
    // The first one still counts.
    let Ok(Prepared {
        step: Step::Add { rows, .. },
        ..
    }) = step
    else {
        panic!("it was refused");
    };
    assert_eq!(rows[0].read_in, Some(1));
    let draft = site.take_back(draft, 1);
    let stale = site.prepared_on(draft, Some(1), &[point("pt_1", Some(&two))]);
    assert_eq!(unprepared(stale), row_moved(0, ("point", "pt_1"), 2));
    let step = site.prepared_on(draft, Some(2), &[point("pt_1", Some(&two))]);
    site.store(&step.unwrap()).unwrap();
    expected.push((Some(2), Some(named("Theirs"))));
    assert_eq!(read(&mut site), expected);
}

#[test]
fn a_change_says_what_the_row_was_in_the_head_of_that_time() {
    let mut site = Site::new();
    let draft = site.open(1);
    let blower = named("Blower");
    site.publish(&[("pt_1", "Second"), ("pt_2", "Pump")]);
    let draft = site.add(draft, &[point("pt_1", Some(&blower))]);
    let draft = site.take_back(draft, 1);
    site.publish(&[("pt_1", "Third"), ("pt_2", "Pump")]);
    let draft = site.add(draft, &[point("pt_1", Some(&blower))]);
    let draft = site.take_back(draft, 2);
    site.publish(&[("pt_2", "Pump")]);
    site.add(draft, &[point("pt_1", Some(&blower))]);
    let expected = [
        (Some(2), Some(named("Second"))),
        (Some(3), Some(named("Third"))),
        (Some(4), None),
    ];
    assert_eq!(read(&mut site), expected);
}

/// The step is stored with what its caller has read, and the plan finds that the head has another one.
#[test]
fn a_head_that_moves_between_the_two_parts_of_a_step_does_not_change_what_the_row_was() {
    let mut site = Site::new();
    let draft = site.open(1);
    let blower = named("Blower");
    let step = site.prepared(draft, &[point("pt_1", Some(&blower))]);
    site.publish(&[("pt_1", "Theirs"), ("pt_2", "Pump")]);
    site.store(&step.unwrap()).unwrap();
    assert_eq!(read(&mut site), [(Some(1), Some(named("Fan")))]);
}

#[test]
fn a_change_on_a_revision_that_there_is_not_or_that_is_altered_is_refused() {
    let mut site = Site::new();
    let draft = site.open(1);
    let blower = named("Blower");
    // The row is the same in both.
    site.publish(&[("pt_1", "Fan"), ("pt_2", "Another pump")]);
    let changes = [point("pt_1", Some(&blower))];
    for read_in in [0, 3, u64::MAX] {
        let refusal = unprepared(site.prepared_on(draft, Some(read_in), &changes));
        let none = Unreadable::NeverPublished(read_in);
        assert_eq!(refusal, DraftRefused::Revision(none));
    }
    let mut alter = |does: &str, part| {
        by_hand(&site.folder, does);
        let altered = Unreadable::Altered { revision: 1, part };
        let refusal = unprepared(site.prepared_on(draft, Some(1), &changes));
        assert_eq!(refusal, DraftRefused::Revision(altered), "{does}");
        // Whoever has read the head can go on.
        assert!(site.prepared_on(draft, Some(2), &changes).is_ok());
    };
    let of_the_first = "WHERE document LIKE '%\"Pump\"%'";
    let fan = "SET document = replace(document, 'Fan', 'Van')";
    let drivers = Part::OfSection(Section::Drivers, PartName::WITHOUT_ID);
    alter(
        &format!("UPDATE model_section_part {fan} {of_the_first}"),
        drivers,
    );
    alter(
        &format!("DELETE FROM model_section_part {of_the_first}"),
        drivers,
    );
    let summary = "UPDATE model_revision SET summary = 'nothing' WHERE number = 1";
    alter(summary, Part::Record);
    alter("DELETE FROM model_revision WHERE number = 1", Part::Row);
}

/// Its digest is right, so somebody has worked it out for something that no node writes.
#[test]
fn a_section_that_is_not_made_of_rows_is_altered() {
    let blower = named("Blower");
    for text in ["[]", "1", r#"{"point":[]}"#, r#"{"point":{"pt_1":"Fan"}}"#] {
        let mut site = Site::new();
        let draft = site.open(1);
        let section = of_text(Section::Drivers, text);
        publish_on(&mut site.writer, Some(1), &[section]).unwrap();
        let add = site.prepared(draft, &[point("pt_1", Some(&blower))]);
        let part = Part::OfSection(Section::Drivers, PartName::WITHOUT_ID);
        let altered = Unreadable::Altered { revision: 2, part };
        assert_eq!(unprepared(add), DraftRefused::Revision(altered), "{text}");
    }
}
