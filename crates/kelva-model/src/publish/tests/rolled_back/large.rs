//! A rollback that takes several calls is there as a whole or is not published, whatever comes between.

use std::fs;

use super::*;
use crate::draft::filling::{FilledBy, Filling, NotFilled};
use crate::draft::tests::unprepared;
use crate::draft::{Draft, LARGEST_CALL};
use crate::plan::tests::size::section;
use crate::revision::tests::by_hand;
use crate::section::Section;

/// How many points the first revision has, and how many the second one. It renames the first ones and adds the others.
const POINTS: [usize; 2] = [1_500, 2_500];

/// How many calls that takes.
const CALLS: usize = 3;

fn large() -> Node {
    let mut node = Node::after(&[]);
    let revisions = POINTS
        .into_iter()
        .zip([r#"{"name":"Fan"}"#, r#"{"name":"Blower"}"#]);
    for (base, (count, row)) in [None, Some(1)].into_iter().zip(revisions) {
        let points = section(Section::Drivers, "point", count, row);
        publish_on(&mut node.site.writer, base, &[points]).unwrap();
    }
    node
}

fn mark() -> Filling {
    let by = FilledBy::Rollback { first: 2, last: 2 };
    let changes = POINTS[1];
    Filling { by, changes }
}

/// The draft, and how many changes it has.
fn found(site: &mut Site, draft: DraftId) -> (Draft, usize) {
    let found = site.read(draft).unwrap();
    let count = site.writer.read(|moment| draft::count(moment, draft));
    (found, count.unwrap())
}

/// The lengths of the log after each change from `start` on: the frame of its last page says how many pages there are then.
fn ends_of_changes(site: &Site, start: u64) -> Vec<u64> {
    let file = site.folder.file();
    let log = fs::read(file.with_extension("db-wal")).unwrap();
    let (frames, start) = (log[32..].chunks(4096 + 24), (start - 32) / (4096 + 24));
    let frames = frames.enumerate().skip(usize::try_from(start).unwrap());
    let ends = frames.filter(|(_, frame)| frame[4..8] != [0; 4]);
    ends.map(|(at, _)| 32 + (at as u64 + 1) * (4096 + 24))
        .collect()
}

/// The node is killed after any of the changes of the store. Only the last one leaves a draft that can be published.
#[test]
fn a_kill_between_two_calls_leaves_a_draft_that_is_only_good_to_be_discarded() {
    let mut node = large();
    let start = node.site.folder.length_of_log();
    let whole = node.rolls_back(2, 2).unwrap();
    assert_eq!(whole.left_out, []);
    let draft = whole.draft.unwrap().id;
    let ends = ends_of_changes(&node.site, start);
    // The opening and each call.
    assert_eq!(ends.len(), 1 + CALLS);
    for (end, expected) in ends.into_iter().zip([0, 1_000, 2_000, POINTS[1]]) {
        let mut site = node.site.on(node.site.folder.as_after_a_kill(end));
        let (left, count) = found(&mut site, draft);
        assert_eq!((left.state, count), (State::Open, expected));
        if expected == POINTS[1] {
            assert_eq!((left.at, left.filling), (whole.draft.unwrap(), None));
            continue;
        }
        assert_eq!(left.filling, Some(mark()));
        let publisher = willing(&site);
        let mut left_over = Node {
            site,
            publisher,
            drafts: 100,
        };
        let planned = left_over.publisher.plan(draft).unwrap();
        let [finding @ Finding::BeingFilled { .. }] = planned.plan.findings.first() else {
            panic!("{:?}", planned.plan.findings);
        };
        let finding = finding.to_string();
        assert!(
            finding.contains(&format!("and {expected} of {} changes", POINTS[1])),
            "{finding}"
        );
        let refused = left_over.publisher.publishes(&left_over.site, &planned);
        let not_valid = matches!(refused, Err(Refused::Plan(PlanRefused::NotValid { .. })));
        assert!(not_valid, "{refused:?}");
        // Nobody adds to it by hand or takes a part of it back.
        let edit = left_over
            .site
            .try_change(left.at, &json!([point(1, "Fan")]));
        assert_eq!(unprepared(edit), DraftRefused::BeingFilled(mark()));
        let taken_back = left_over.site.taking_back(left.at, 1);
        assert_eq!(unprepared(taken_back), DraftRefused::BeingFilled(mark()));
        left_over.site.discard(left.at);
        assert!(left_over.is_back());
    }
    node.publishes_draft(draft).unwrap();
    assert!(node.is_the_first());
}

impl Node {
    fn is_the_first(&mut self) -> bool {
        let writer = &mut self.site.writer;
        let mut digest = |number| {
            let record = writer.read(|moment| revision::read_record(moment, number));
            record.unwrap().digests.digest()
        };
        digest(3) == digest(1)
    }

    /// Rolls the second revision back and publishes that, and looks whether the first one is there again.
    fn is_back(&mut self) -> bool {
        self.is_rolled_back(2, 2).is_empty() && self.is_the_first()
    }
}

/// A trigger that fires for the change with this number only.
fn at_change(sql: &str, number: usize) -> String {
    let fires = format!("ON model_draft_change WHEN NEW.ordinal = {number} BEGIN");
    let sql_there = sql.replace("ON model_draft_change BEGIN", &fires);
    assert_ne!(sql_there, sql);
    sql_there
}

/// The store refuses a call, or nobody knows whether it is stored: the second one, and the last one. The same with the
/// opening.
#[test]
fn a_call_that_does_not_come_through_leaves_no_open_draft() {
    let refuses = |table: &str| {
        let sql = format!(
            "CREATE TRIGGER late AFTER INSERT ON {table} BEGIN SELECT RAISE(ABORT, 'no'); END"
        );
        [sql, "DROP TRIGGER late".to_owned()]
    };
    let changes = "model_draft_change";
    for (is_known, of) in [
        (true, refuses as fn(&str) -> _),
        (false, stored::nobody_knows),
    ] {
        for number in [0, 1_500, POINTS[1]] {
            let mut node = large();
            let [fails, goes] = if number == 0 {
                of("model_draft")
            } else {
                let [fails, goes] = of(changes);
                [at_change(&fails, number), goes]
            };
            let before = node.site.everything();
            by_hand(&node.site.folder, &fails);
            let back = node.rolls_back(2, 2);
            let Err(NotRolledBack::NotFilled { why, .. }) = back else {
                panic!("{back:?}");
            };
            let NotFilled { why, left } = why;
            assert_eq!(
                matches!(why, ChangeError::NotStored(_)),
                is_known,
                "{why:?}"
            );
            assert_eq!(left, None);
            by_hand(&node.site.folder, &goes);
            if number == 0 {
                assert_eq!(node.site.everything(), before);
            } else {
                let (found, count) = found(&mut node.site, id(1));
                assert_eq!(
                    (found.state, found.filling),
                    (State::Discarded, Some(mark()))
                );
                assert_eq!(count, (number - 1) / 1_000 * 1_000);
            }
            assert!(node.is_back());
        }
    }
}

/// The journal takes no entry of a discarded draft, so the draft stays there, and the answer names it.
#[test]
fn a_draft_that_is_left_is_named() {
    let mut node = large();
    let refuses = "SELECT RAISE(ABORT, 'no'); END";
    by_hand(
        &node.site.folder,
        &format!(
            "CREATE TRIGGER call BEFORE INSERT ON model_draft_change WHEN NEW.ordinal = 1500 BEGIN {refuses}; \
             CREATE TRIGGER entry BEFORE INSERT ON base_journal WHEN NEW.kind = 'model.draft.discarded' \
             BEGIN {refuses}"
        ),
    );
    let refused = node.rolls_back(2, 2).unwrap_err();
    let NotRolledBack::NotFilled { why, left_out } = &refused else {
        panic!("{refused:?}");
    };
    assert_eq!((why.left, &left_out[..]), (Some(id(1)), &[][..]));
    let (left, count) = found(&mut node.site, id(1));
    assert_eq!(
        (left.state, left.filling, count),
        (State::Open, Some(mark()), 1_000)
    );
    let text = refused.to_string();
    assert!(
        text.starts_with("nothing is rolled back: the draft is not filled: "),
        "{text}"
    );
    assert!(text.contains(&left.at.id.to_string()), "{text}");
    assert!(!text.contains("leaves out"), "{text}");
}

/// Nobody knows whether the last call is stored, and the look at it afterwards fails too. The draft can be whole then, so
/// what it leaves out is not lost.
#[test]
fn a_draft_that_may_be_whole_is_named_with_what_it_leaves_out() {
    let since = [
        json!([point(1, "Fan 3")]),
        json!([point(1, "Fan 4"), ["point_meaning", pt(3), { "class": "Fan" }]]),
    ];
    let cases = [
        (
            vec![left("point", &pt(1), 3)],
            "one row that was changed since",
        ),
        (
            vec![left("point", &pt(1), 4), left("point_meaning", &pt(3), 4)],
            "2 rows that were changed since",
        ),
    ];
    for (count, (expected, text)) in (1..).zip(cases) {
        let mut node = Node::after(&[&two_revisions()[..], &since[..count]].concat());
        // The second revision has changed four rows.
        let changes = 4 - expected.len();
        let [fails, _] = stored::nobody_knows("model_draft_change");
        let keeps = "CREATE TRIGGER entry BEFORE INSERT ON base_journal \
                     WHEN NEW.kind = 'model.draft.discarded' BEGIN SELECT RAISE(ABORT, 'no'); END";
        let fails = at_change(&fails, changes);
        by_hand(&node.site.folder, &format!("{fails}; {keeps}"));
        let refused = node.rolls_back(2, 2).unwrap_err();
        let NotRolledBack::NotFilled { why, left_out } = &refused else {
            panic!("{refused:?}");
        };
        assert!(matches!(why.why, ChangeError::NotKnown(_)), "{why:?}");
        assert_eq!((why.left, left_out), (Some(id(node.drafts)), &expected));
        let says = refused.to_string();
        assert!(
            says.ends_with(&format!(". The rollback leaves out {text}")),
            "{says}"
        );
    }
}

/// The disk has room for so many more pages: for the opening and none, some or all of the calls.
#[test]
fn a_disk_that_fills_up_leaves_the_whole_rollback_or_none_that_can_be_published() {
    let mut are_whole = Vec::new();
    for room in [0, 8, 32, 64, 512] {
        let mut node = large();
        let limit = node.publisher.store().change(|change| {
            let pages = change.pragma_query_value(None, "page_count", |row| row.get::<_, i64>(0));
            let most = pages.map_err(StoreError::from)? + room;
            let set = change.pragma_update_and_check(None, "max_page_count", most, |_| Ok(()));
            set.map_err(StoreError::from)
        });
        limit.unwrap();
        let back = node.rolls_back(2, 2);
        let (found, count) = found(&mut node.site, id(1));
        let is_whole = back.is_ok();
        if let Err(refused) = back {
            let NotRolledBack::NotFilled { why, .. } = refused else {
                panic!("{refused:?}");
            };
            let state = why.left.map_or(State::Discarded, |_| State::Open);
            assert_eq!((found.state, found.filling), (state, Some(mark())));
            assert!(count < POINTS[1]);
        } else {
            assert_eq!((found.state, found.filling), (State::Open, None));
            assert_eq!(count, POINTS[1]);
        }
        are_whole.push(is_whole);
    }
    // So that this does not go quiet when a page holds more one day.
    assert_eq!((are_whole[0], are_whole.last()), (false, Some(&true)));
}

/// Few rows, and each so long that a call has room for two of them.
#[test]
fn a_call_brings_no_more_bytes_than_it_may() {
    let row = |letter: &str| format!(r#"{{"name":"{}"}}"#, letter.repeat(60_000));
    let mut node = Node::after(&[]);
    for (base, letter) in [(None, "o"), (Some(1), "n")] {
        let points = section(Section::Drivers, "point", 7, &row(letter));
        publish_on(&mut node.site.writer, base, &[points]).unwrap();
    }
    const { assert!(3 * 2 * 60_000 > LARGEST_CALL) };
    let start = node.site.folder.length_of_log();
    let draft = node.rolls_back(2, 2).unwrap().draft.unwrap();
    assert_eq!(ends_of_changes(&node.site, start).len(), 1 + 4);
    assert_eq!(found(&mut node.site, draft.id).1, 7);
}
