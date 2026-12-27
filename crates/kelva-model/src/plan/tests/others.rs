//! The other open drafts on the rows of a plan, and how far a plan looks for them.

use super::*;
use crate::draft::MOST_IN_A_DRAFT;
use crate::draft::tests::lost;
use crate::revision::tests::by_hand;

/// A site with two points, and a draft that renames the first one.
fn renamed() -> (Site, DraftRef) {
    let mut site = Site::empty();
    site.head(None, &json!({ "point": { pt(1): { "name": "Fan" } } }));
    let draft = site.open(1);
    let draft = site.change(draft, &json!([["point", pt(1), { "name": "Blower" }]]));
    (site, draft)
}

fn row(number: u8) -> RowId {
    RowId {
        record: "point".to_owned(),
        key: pt(number),
    }
}

/// Another draft with the title that every one here has.
fn other(number: u8, rows: &[u8]) -> OtherDraft {
    let mut both = Listed::default();
    both.extend(rows.iter().map(|number| row(*number)));
    OtherDraft {
        draft: id(number),
        title: Some("Rename the fans".to_owned()),
        rows: both,
    }
}

/// Opens this many drafts without this crate, all of them older than those that it opens, and each with these many
/// changes of `pt(1)`.
fn open_old(site: &Site, drafts: usize, changes: usize) {
    let does = format!(
        "WITH RECURSIVE number (n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM number WHERE n < {drafts}) \
         INSERT INTO model_draft (id, title, author, opened_utc_us, state, revision) \
         SELECT printf('dr_0%025d', n), 'Old', '{{\"kind\":\"at_the_device\"}}', n, 'open', 2 FROM number; \
         WITH RECURSIVE number (n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM number WHERE n < {changes}) \
         INSERT INTO model_draft_change (draft, ordinal, at_utc_us, actor, source, record, key, after) \
         SELECT id, n, 0, author, 'node', 'point', '{}', '{{}}' FROM model_draft, number \
         WHERE title = 'Old' AND {changes} > 0",
        pt(1)
    );
    by_hand(&site.folder, &does);
}

#[test]
fn another_open_draft_on_the_same_row_is_named_and_blocks_nothing() {
    let (mut site, mine) = renamed();
    let mine = site.change(mine, &json!([["point", pt(2), { "name": "Pump" }]]));
    let mut theirs = Vec::new();
    for (number, keys) in [
        (2, [1, 2]),
        (3, [1, 1]),
        (4, [1, 1]),
        (5, [3, 3]),
        (6, [1, 3]),
    ] {
        let draft = site.open(number);
        // The second one can be of the same row, which is named once all the same.
        let two = json!([["point", pt(keys[0]), { "name": "A" }], ["point", pt(keys[1]), { "name": "B" }]]);
        theirs.push(site.change(draft, &two));
    }
    // One gives up, and one takes back what it has done to the row.
    site.discard(theirs[1]);
    let draft = site.take_back(theirs[2], 2);
    site.take_back(draft, 1);
    let plan = site.plan(mine);
    // All of them were opened at the same time, and so the order is that of their ids.
    assert_eq!(
        plan.other_drafts.drafts.first(),
        [other(6, &[1]), other(2, &[1, 2])]
    );
    assert_eq!(plan.other_drafts.not_looked_through, 0);
    assert!(site.sections_for(&plan.token).is_ok());
}

/// A point, what it means and that it may be commanded are three rows with one key.
#[test]
fn another_draft_on_another_record_with_the_same_key_is_not_named() {
    let (mut site, mine) = renamed();
    let edits = [
        json!(["point", pt(1), { "name": "Fan of the hall" }]),
        json!(["point_meaning", pt(1), { "class": "Fan_Status" }]),
        json!(["allow_list_entry", pt(1), {}]),
    ];
    for (number, edit) in (2..).zip(&edits) {
        let draft = site.open(number);
        site.change(draft, &json!([edit]));
    }
    let drafts = |plan: Plan| plan.other_drafts.drafts.first().to_vec();
    assert_eq!(drafts(site.plan(mine)), [other(2, &[1])]);
    // Now with two of the three.
    let mine = site.change(mine, &json!([edits[2]]));
    let named = drafts(site.plan(mine));
    let named = named.iter().map(|it| (it.draft, it.rows.first()));
    let allowed = RowId {
        record: "allow_list_entry".to_owned(),
        key: pt(1),
    };
    assert_eq!(
        named.collect::<Vec<_>>(),
        [(id(4), [allowed].as_slice()), (id(2), &[row(1)])]
    );
}

/// Somebody has altered it, or the disk has, or its index has lost it. Nobody could plan anything on its rows until it is
/// mended.
#[test]
fn a_draft_that_is_altered_does_not_keep_others_from_their_plan() {
    let long = "x".repeat(300);
    let (title, blank) = (Some("Rename the fans".to_owned()), None);
    let on = format!(
        "WHERE draft = '{}' AND ordinal = 1",
        text_id::<kind::Draft>(2)
    );
    let of = format!("WHERE id = '{}'", text_id::<kind::Draft>(2));
    for (does, found) in [
        (
            format!("UPDATE model_draft SET title = '' {of}"),
            Some((blank.clone(), [1, 2].as_slice())),
        ),
        (
            format!("UPDATE model_draft SET author = 'x' {of}"),
            Some((blank, &[1, 2])),
        ),
        (lost(2), Some((None, &[1, 2]))),
        // The row is another one then, and nobody knows which.
        (
            format!("UPDATE model_draft_change SET key = '{long}' {on}"),
            Some((title.clone(), &[2])),
        ),
        (
            format!("UPDATE model_draft_change SET key = CAST(x'ff' AS TEXT) {on}"),
            Some((title, &[2])),
        ),
        // Nobody can name it.
        (format!("UPDATE model_draft SET id = 'x' {of}"), None),
    ] {
        let (mut site, mine) = renamed();
        let mine = site.change(mine, &json!([["point", pt(2), { "name": "Pump" }]]));
        let theirs = site.open(2);
        let two = json!([["point", pt(1), { "name": "A" }], ["point", pt(2), { "name": "B" }]]);
        site.change(theirs, &two);
        by_hand(&site.folder, &format!("PRAGMA foreign_keys = OFF; {does}"));
        let others = site.plan(mine).other_drafts;
        let expected = found.map(|(title, rows)| OtherDraft {
            title,
            ..other(2, rows)
        });
        assert_eq!(others.drafts.first(), expected.as_slice(), "{does}");
        assert_eq!(
            others.not_looked_through,
            usize::from(expected.is_none()),
            "{does}"
        );
    }
}

#[test]
fn a_plan_looks_through_the_newest_drafts_and_says_how_many_it_left_out() {
    for (drafts, changes, looked_through) in [
        (MOST_DRAFTS - 1, 0, MOST_DRAFTS - 1),
        (MOST_DRAFTS, 0, MOST_DRAFTS - 1),
        // One change is in the new draft.
        (5, MOST_IN_A_DRAFT, 4),
        (4, MOST_IN_A_DRAFT, 4),
    ] {
        let (mut site, mine) = renamed();
        let newest = site.open(2);
        site.change(newest, &json!([["point", pt(1), { "name": "A" }]]));
        open_old(&site, drafts, changes);
        let others = site.plan(mine).other_drafts;
        assert_eq!(others.not_looked_through, drafts - looked_through);
        let found = others.drafts;
        assert_eq!(found.first()[0], other(2, &[1]));
        let old = if changes == 0 { 0 } else { looked_through };
        assert_eq!(found.first().len() + found.more(), 1 + old);
        // Of the old ones, the newest.
        let ids = found.first()[1..].iter().map(|it| it.draft.to_string());
        let newest = (0..old).map(|at| format!("dr_0{:025}", drafts - at));
        assert!(ids.eq(newest));
        // Without a row there is nothing to look for.
        let empty = site.open(3);
        assert_eq!(site.plan(empty).other_drafts, OtherDrafts::default());
    }
}

/// Neither the plan nor what is published of it waits for a writer, or keeps one waiting.
#[test]
fn a_plan_is_made_while_somebody_else_writes() {
    let (mut site, draft) = renamed();
    let before = site.plan(draft);
    let other = rusqlite::Connection::open(site.folder.file()).unwrap();
    other
        .execute_batch("BEGIN IMMEDIATE; UPDATE model_draft SET title = 'Another'")
        .unwrap();
    assert_eq!(site.plan(draft), before);
    assert!(site.sections_for(&before.token).is_ok());
    let answer = site.writer.read(|moment| {
        let (plan, _) = plan_of(&RULES, moment, draft.id)?;
        other.execute_batch("COMMIT").map_err(StoreError::from)?;
        Ok::<_, PlanRefused>(plan)
    });
    assert_eq!(answer, Ok(before));
    assert_eq!(site.plan(draft).title, "Another");
}

/// Prints how long a plan of one row takes beside as many changes of others as it looks through.
#[test]
#[ignore = "it measures and checks nothing"]
fn time_to_look_through_the_other_drafts() {
    let (mut site, mine) = renamed();
    open_old(&site, 5, MOST_IN_A_DRAFT);
    let clock = kelva_base::clock::Clock::system();
    let times = (0..20).map(|_| {
        let start = clock.now();
        assert_eq!(site.plan(mine).other_drafts.not_looked_through, 0);
        crate::tests::lock_time::since(&clock, start)
    });
    let times = times.collect();
    println!(
        "{MOST_CHANGES} changes: {}",
        crate::tests::lock_time::shown(times)
    );
}
