//! What a draft keeps of a change: the row before and after, who, when, where it came from and why.

use super::*;

/// The number, the row before and the row after of every change.
fn rows(site: &mut Site) -> Vec<(u64, Option<Fields>, Option<Fields>)> {
    let changes = site.changes(id(1)).into_iter();
    let rows = changes.map(|change| (change.ordinal, change.before, change.after));
    rows.collect()
}

#[test]
fn a_change_is_kept_with_everything_that_is_known_of_it() {
    let mut site = Site::new();
    let draft = site.open(1);
    site.clock.advance(Duration::from_millis(1_500));
    let (by, now) = (site.by(), site.clock.clock().now().civil());
    let blower =
        fields(json!({ "name": "Zuluft-Ventilator «A»", "range": [-40, 121.5], "enabled": true }));
    let change = RowChange {
        reason: Some("The label on the unit says so"),
        ..point("pt_1", Some(&blower))
    };
    site.add(draft, &[change]);
    let expected = DraftChange {
        ordinal: 1,
        row: RowId {
            record: "point".to_owned(),
            key: "pt_1".to_owned(),
        },
        by: by.actor.words(),
        at: now,
        source: Source::Workspace,
        reason: Some("The label on the unit says so".to_owned()),
        read_in: Some(1),
        before: Some(named("Fan")),
        after: Some(blower),
        taken_back: None,
    };
    assert_eq!(site.changes(id(1)), [expected]);
}

/// The head has `pt_1` and `pt_2`, and no `pt_3`.
#[test]
fn a_change_says_what_the_row_was_in_the_head_or_what_the_draft_has_made_of_it() {
    let mut site = Site::new();
    let draft = site.open(1);
    let (one, two, three) = (named("One"), named("Two"), named("Three"));
    // Twice in one call too.
    let draft = site.add(
        draft,
        &[
            point("pt_1", Some(&one)),
            point("pt_2", None),
            point("pt_3", Some(&one)),
            point("pt_1", Some(&two)),
        ],
    );
    site.add(
        draft,
        &[
            point("pt_1", None),
            point("pt_2", Some(&three)),
            point("pt_3", None),
            point("pt_1", Some(&three)),
        ],
    );
    let [fan, pump] = [named("Fan"), named("Pump")].map(Some);
    let [one, two, three] = [one, two, three].map(Some);
    let expected = [
        (1, fan, one.clone()),
        (2, pump, None),
        (3, None, one.clone()),
        (4, one.clone(), two.clone()),
        (5, two, None),
        (6, None, three.clone()),
        (7, one, None),
        (8, None, three),
    ];
    assert_eq!(rows(&mut site), expected);
}

#[test]
fn a_change_of_another_draft_does_not_change_what_the_row_was() {
    let mut site = Site::new();
    let (one, two) = (site.open(1), site.open(2));
    let blower = named("Blower");
    let theirs = named("Theirs");
    site.add(two, &[point("pt_1", Some(&theirs))]);
    site.add(one, &[point("pt_1", Some(&blower))]);
    assert_eq!(rows(&mut site), [(1, Some(named("Fan")), Some(blower))]);
}

/// The key alone does not say which row it is.
#[test]
fn rows_of_two_records_with_the_same_key_are_two_rows() {
    let mut site = Site::new();
    let draft = site.open(1);
    let blower = named("Blower");
    let device = RowChange {
        record: "device",
        ..point("pt_1", Some(&blower))
    };
    let draft = site.add(draft, &[device]);
    site.add(draft, &[point("pt_1", Some(&blower))]);
    let expected = [
        (1, None, Some(blower.clone())),
        (2, Some(named("Fan")), Some(blower)),
    ];
    assert_eq!(rows(&mut site), expected);
}

#[test]
fn a_change_on_a_site_without_a_revision_brings_a_new_row() {
    let folder = Folder::new();
    let mut site = Site {
        writer: writer(&folder),
        folder,
        ..Site::new()
    };
    let draft = site.open(1);
    let blower = named("Blower");
    let gone = site.prepared(draft, &[point("pt_1", None)]);
    let nothing = NotAChange::Nothing;
    assert_eq!(
        unprepared(gone),
        DraftRefused::Change {
            at: 0,
            why: nothing
        }
    );
    site.add(draft, &[point("pt_1", Some(&blower))]);
    assert_eq!(rows(&mut site), [(1, None, Some(blower))]);
}

#[test]
fn a_change_that_leaves_the_row_as_it_is_is_refused_with_all_others_of_its_call() {
    let mut site = Site::new();
    let draft = site.open(1);
    let (fan, blower) = (named("Fan"), named("Blower"));
    let before = site.everything();
    for (at, changes) in [
        (0, vec![point("pt_1", Some(&fan))]),
        (0, vec![point("pt_9", None)]),
        (
            1,
            vec![
                point("pt_1", Some(&blower)),
                point("pt_2", Some(&named("Pump"))),
            ],
        ),
        // It is what the call has made of it by then.
        (
            1,
            vec![point("pt_1", Some(&blower)), point("pt_1", Some(&blower))],
        ),
        (
            2,
            vec![
                point("pt_1", Some(&blower)),
                point("pt_1", None),
                point("pt_1", None),
            ],
        ),
        (0, vec![]),
    ] {
        let why = NotAChange::Nothing;
        let refusal = DraftRefused::Change { at, why };
        assert_eq!(unprepared(site.prepared(draft, &changes)), refusal);
    }
    assert_eq!(site.everything(), before);
}

/// Only the last change of a row can be taken back, because each has the whole row.
#[test]
fn a_change_that_is_taken_back_is_marked_and_counts_for_nothing() {
    let mut site = Site::new();
    let draft = site.open(1);
    let (one, two) = (named("One"), named("Two"));
    let changes = [
        point("pt_1", Some(&one)),
        point("pt_2", Some(&one)),
        point("pt_1", Some(&two)),
    ];
    let draft = site.add(draft, &changes);
    let before = site.changes(id(1));

    let later = unprepared(site.taking_back(draft, 1));
    let expected = DraftRefused::LaterChange {
        change: 1,
        later: 3,
    };
    assert_eq!(later, expected);
    let says =
        "take back the change 3 first: it was made after the change 1 and is of the same row";
    assert_eq!(later.to_string(), says);

    site.clock.advance(Duration::from_secs(60));
    let mark = (site.by().actor.words(), site.clock.clock().now().civil());
    let draft = site.take_back(draft, 3);
    let after = site.changes(id(1));
    // Nothing else of any row is another one.
    let mut marked = before;
    marked[2].taken_back = Some(mark.clone());
    assert_eq!(after, marked);

    // The row is what the first change has made of it, and that one can be taken back now.
    let again = site.prepared(draft, &[point("pt_1", Some(&one))]);
    let nothing = NotAChange::Nothing;
    assert_eq!(
        unprepared(again),
        DraftRefused::Change {
            at: 0,
            why: nothing
        }
    );
    let draft = site.take_back(draft, 1);
    // And now it is the row of the head. The numbers go on.
    let draft = site.add(draft, &[point("pt_1", Some(&two))]);
    let last = site.changes(id(1)).pop().unwrap();
    assert_eq!(last.ordinal, 4);
    assert_eq!(last.before, Some(named("Fan")));

    // Each only once.
    for ordinal in [1, 3] {
        let twice = unprepared(site.taking_back(draft, ordinal));
        assert_eq!(twice, DraftRefused::NoSuchChange(ordinal));
    }
    assert_eq!(site.changes(id(1))[2].taken_back, Some(mark));
}

/// Another draft has the same numbers and the same rows, and another record the same key.
#[test]
fn a_change_is_taken_back_in_its_draft_and_its_record_alone() {
    let mut site = Site::new();
    let (one, two) = (site.open(1), site.open(2));
    let (blower, theirs) = (named("Blower"), named("Theirs"));
    let device = |after| RowChange {
        record: "device",
        ..point("pt_1", Some(after))
    };
    let one = site.add(one, &[point("pt_1", Some(&blower)), device(&blower)]);
    let two = site.add(two, &[device(&theirs), point("pt_1", Some(&theirs))]);
    let two = site.add(two, &[point("pt_1", Some(&blower))]);

    // The device comes after the point, and so do the changes of the other draft.
    let one = site.take_back(one, 1);
    let marked = |site: &mut Site, number| {
        let changes = site.changes(id(number)).into_iter();
        let marked = changes.filter(|change| change.taken_back.is_some());
        marked.map(|change| change.ordinal).collect::<Vec<_>>()
    };
    assert_eq!(marked(&mut site, 1), [1]);
    assert_eq!(marked(&mut site, 2), [0; 0]);
    let later = unprepared(site.taking_back(two, 2));
    let expected = DraftRefused::LaterChange {
        change: 2,
        later: 3,
    };
    assert_eq!(later, expected);
    site.take_back(two, 1);
    site.take_back(one, 2);
    assert_eq!(marked(&mut site, 1), [1, 2]);
    assert_eq!(marked(&mut site, 2), [1]);
}

#[test]
fn a_change_that_the_draft_does_not_have_cannot_be_taken_back() {
    let mut site = Site::new();
    let (one, two) = (site.open(1), site.open(2));
    let blower = named("Blower");
    let one = site.add(one, &[point("pt_1", Some(&blower))]);
    // The other draft has no change with the number 1.
    for (draft, ordinal) in [(one, 0), (one, 2), (one, u64::MAX), (two, 1)] {
        let refusal = unprepared(site.taking_back(draft, ordinal));
        assert_eq!(refusal, DraftRefused::NoSuchChange(ordinal));
    }
}

#[test]
fn every_source_is_kept_under_its_one_spelling() {
    let mut site = Site::new();
    let mut draft = site.open(1);
    let by = site.by();
    for (at, source) in Source::ALL.into_iter().enumerate() {
        let name = named(&format!("Fan {at}"));
        let changes = [point("pt_1", Some(&name))];
        let step = site.writer.read(|moment| {
            add_of(
                declared::RECORDS,
                moment,
                draft,
                Some(1),
                &changes,
                source,
                &by,
            )
        });
        draft = site.store(&step.unwrap()).unwrap();
    }
    let kept = site.changes(id(1)).into_iter();
    let kept: Vec<_> = kept.map(|change| change.source).collect();
    assert_eq!(kept, Source::ALL);
    let codes = Source::ALL.map(Source::code);
    let expected = ["workspace", "command_line", "text_file", "agent", "node"];
    assert_eq!(codes, expected);
}

/// With the records of the node and not with those for the tests.
#[test]
fn a_draft_takes_the_records_of_the_node() {
    let mut site = Site::new();
    let draft = site.open(1);
    let by = site.by();
    let grant = fields(json!({ "role": "operator", "scope": "st_1" }));
    let role = fields(json!({ "rights": ["read"] }));
    let entry = Fields::new();
    let change = |record, key, after| RowChange {
        record,
        key,
        after: Some(after),
        reason: None,
    };
    let changes = [
        change("grant", "gt_1", &grant),
        change("role", "operator", &role),
        change("allow_list_entry", "pt_1", &entry),
    ];
    let step = site
        .writer
        .read(|moment| add(moment, draft, Some(1), &changes, Source::Agent, &by));
    let draft = site.store(&step.unwrap()).unwrap();
    let kept = site
        .writer
        .read(|moment| changes_of(RECORDS, moment, id(1), 0));
    let kept = kept.unwrap().into_iter().map(|change| change.after);
    let kept: Vec<_> = kept.map(Option::unwrap).collect();
    assert_eq!(kept, [grant, role, entry]);
    // That one is only in the tests.
    let blower = named("Blower");
    let changes = [point("pt_1", Some(&blower))];
    let step = site
        .writer
        .read(|moment| add(moment, draft, Some(1), &changes, Source::Agent, &by));
    let why = NotAChange::NoSuchRecord("point".to_owned());
    assert_eq!(unprepared(step), DraftRefused::Change { at: 0, why });
}

/// Two spellings of the same number, and the members in another order, say the same.
#[test]
fn a_row_is_the_same_whatever_way_it_is_written() {
    let mut site = Site::new();
    let draft = site.open(1);
    let read = |text| fields(serde_json::from_str(text).unwrap());
    let one = read(r#"{"name": "Fan", "stale_after_ms": 90000}"#);
    let two = read(r#"{"stale_after_ms": 9.0e4, "name": "\u0046an"}"#);
    let draft = site.add(draft, &[point("pt_1", Some(&one))]);
    let same = site.prepared(draft, &[point("pt_1", Some(&two))]);
    let why = NotAChange::Nothing;
    assert_eq!(unprepared(same), DraftRefused::Change { at: 0, why });
}
