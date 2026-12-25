//! What somebody has changed since stays as it is, and is named with the revision that changed it last.

use super::*;
use crate::draft::tests::{leads_to, lost};
use crate::draft::{digest_of_row, made_in};
use crate::plan::tests::size::section;
use crate::revision::tests::by_hand;
use crate::section::Section;

/// The first revision has five points. The second one is what is rolled back: it changes the first four, takes the fifth
/// away and brings a sixth and a role.
fn changed() -> Vec<Value> {
    let first = (1..6).map(|number| point(number, "Fan"));
    let mut second: Vec<_> = (1..5).map(|number| point(number, "Blower")).collect();
    second.extend([no_point(5), point(6, "Valve"), role("operator", "read")]);
    vec![first.collect(), Value::Array(second)]
}

/// Every way in which a row can have gone on.
#[test]
fn a_row_that_was_changed_since_is_left_as_it_is_and_named_with_its_last_change() {
    let mut revisions = changed();
    revisions.extend([
        // 3: one is changed, and one is as before again.
        json!([point(1, "Fan 3"), point(3, "Fan")]),
        // 4: one goes, and one comes back as something else.
        json!([no_point(2), point(5, "Fan 4")]),
        // 5: the first one once more, and the new one.
        json!([point(1, "Fan 5"), point(6, "Valve 5")]),
        // 6: a row that has nothing to do with it.
        json!([point(9, "Sensor")]),
    ]);
    let mut node = Node::after(&revisions);
    let RolledBack { draft, left_out } = node.rolls_back(2, 2).unwrap();
    let expected = [(1, 5), (2, 4), (5, 4), (6, 5)];
    assert_eq!(
        left_out,
        expected.map(|(number, at)| left("point", &pt(number), at))
    );
    let draft = draft.unwrap().id;
    let goes_back = json!([["point", pt(4), named("Fan")], ["role", "operator", null]]);
    assert_eq!(node.drafted(draft), goes_back);
    // They were held against the head, and not against the revision that is rolled back.
    let changes = node.site.first_page(draft).changes.into_iter();
    assert!(changes.map(|it| it.read_in).eq([Some(6); 2]));
    node.publishes_draft(draft).unwrap();
    let points = [
        (1, "Fan 5"),
        (3, "Fan"),
        (4, "Fan"),
        (5, "Fan 4"),
        (6, "Valve 5"),
        (9, "Sensor"),
    ];
    let points = points.map(|(number, name)| (pt(number), named(name)));
    assert!(node.says(&json!({ "point": Value::Object(points.into_iter().collect()) })));
}

/// It is as it was left, and then once more as it was after the first change since. Each revision is held against the one
/// before it, so that this is not taken for nothing.
#[test]
fn a_row_that_goes_back_and_forth_is_named_with_its_last_change() {
    let names = ["Fan", "Blower", "Fan 3", "Blower", "Fan 3"];
    let mut node = Node::after(&names.map(|name| json!([point(1, name)])));
    let left_out = node.rolls_back(2, 2).unwrap().left_out;
    assert_eq!(left_out, [left("point", &pt(1), 5)]);
}

/// The names are in one order, whatever section the rows are in and whichever revision changed them.
#[test]
fn what_is_left_out_is_in_the_order_of_the_records_and_then_of_the_keys() {
    let row = |name: &str| {
        json!([
            ["role", "operator", { "rights": [name] }],
            point(2, name),
            ["point_meaning", pt(1), { "class": name }],
            point(1, name),
        ])
    };
    let mut node = Node::after(&[row("a"), row("b"), row("c")]);
    let RolledBack { draft, left_out } = node.rolls_back(2, 2).unwrap();
    let expected = [
        left("point", &pt(1), 3),
        left("point", &pt(2), 3),
        left("point_meaning", &pt(1), 3),
        left("role", "operator", 3),
    ];
    assert_eq!((draft, left_out), (None, expected.into()));
}

/// The third revision gives the point its last name. The draft of the fourth one has a change of the point as well, which
/// comes to nothing: somebody has put the row back in it, or has taken the change back, or the row was so already when it was
/// published. The draft of the fifth one is of another point.
#[test]
fn a_change_that_comes_to_nothing_is_not_the_last_one_of_a_row() {
    let does: [fn(&mut Node, DraftId); 3] = [
        |node, draft| {
            for name in ["Fan 4", "Fan 3"] {
                let at = node.site.read(draft).unwrap().at;
                node.site.change(at, &json!([point(1, name)]));
            }
        },
        |node, draft| {
            let at = node.site.read(draft).unwrap().at;
            let at = node.site.change(at, &json!([point(1, "Fan 4")]));
            node.site.take_back(at, 2);
        },
        |_, _| (),
    ];
    for (case, does) in does.into_iter().enumerate() {
        let mut node = Node::after(&changed());
        // Whoever makes the fourth one has read the second.
        let early = case == 2;
        let fourth = early.then(|| node.drafts(&json!([point(9, "Sensor"), point(1, "Fan 3")])));
        node.publishes(&json!([point(1, "Fan 3")]));
        let fourth = fourth.unwrap_or_else(|| node.drafts(&json!([point(9, "Sensor")])));
        does(&mut node, fourth);
        let changes = node.site.first_page(fourth).changes.into_iter();
        assert!(
            changes.filter(|it| it.row.key == pt(1)).count() > 0,
            "{case}"
        );
        node.publishes_draft(fourth).unwrap();
        node.publishes(&json!([point(9, "Sensor 5")]));
        let left_out = node.rolls_back(2, 2).unwrap().left_out;
        assert_eq!(left_out, [left("point", &pt(1), 3)], "{case}");
    }
}

/// The draft of the third revision, which has changed the row last, is not what it was: nobody can hold it against its entry.
/// The sections of the revisions say it then.
#[test]
fn a_draft_that_somebody_has_altered_does_not_hide_the_last_change_of_a_row() {
    let of_the_third = "(SELECT id FROM model_draft WHERE site_revision = 3)";
    for alters in [
        format!("DELETE FROM model_draft_change WHERE draft = {of_the_third}"),
        format!(
            "UPDATE model_draft_change SET before = NULL, after = '{{\"name\":\"Blower\"}}' WHERE draft = {of_the_third}"
        ),
        format!(
            "UPDATE model_draft_change SET key = CAST(x'ff' AS TEXT) WHERE draft = {of_the_third}"
        ),
        // With this one every row ends as the head has it.
        format!(
            "UPDATE model_draft_change SET after = '{{\"rights\":[\"write\"]}}' WHERE record = 'role' AND draft = {of_the_third}"
        ),
        format!("DELETE FROM base_journal WHERE subject = {of_the_third}"),
        "UPDATE model_draft SET title = 'a' || char(10) || 'b' WHERE site_revision = 3".to_owned(),
        "UPDATE model_draft SET id = 'dr_none' WHERE site_revision = 3".to_owned(),
        "UPDATE model_draft SET id = CAST(x'ff' AS TEXT) WHERE site_revision = 3".to_owned(),
        "DELETE FROM model_draft WHERE site_revision = 3".to_owned(),
        lost(3),
    ] {
        let mut revisions = changed();
        revisions.push(json!([
            point(1, "Fan 3"),
            no_point(2),
            ["role", "operator", null]
        ]));
        revisions.push(json!([point(9, "Sensor"), role("operator", "write")]));
        let mut node = Node::after(&revisions);
        by_hand(
            &node.site.folder,
            &format!("PRAGMA foreign_keys = OFF; {alters}"),
        );
        let left_out = node.rolls_back(2, 2).unwrap().left_out;
        let expected = [
            left("point", &pt(1), 3),
            left("point", &pt(2), 3),
            left("role", "operator", 4),
        ];
        assert_eq!(left_out, expected, "{alters}");
    }
}

/// Without that each rollback would read whole sections for it, and only the time would tell.
#[test]
fn a_draft_that_is_as_it_was_published_says_what_its_revision_has_made_of_a_row() {
    let mut node = Node::after(&changed());
    let [first, other] = [1, 9].map(pt);
    let rows = [("point", &*first), ("point", &*other)];
    let writer = &mut node.site.writer;
    let made = writer.read(|moment| made_in(moment, 2, rows.into_iter()));
    let blower = digest_of_row(Some(&named("Blower").to_string()));
    let made: Vec<_> = made.unwrap().unwrap().into_iter().collect();
    assert_eq!(made, [(("point", &*first), blower)]);
}

/// The row of the third revision leads to another draft, an open or a published one, that makes of the point what the fourth
/// revision has made of it. So the point ends as the head has it, and only the state of that draft tells.
#[test]
fn a_draft_whose_row_leads_to_another_one_does_not_hide_the_last_change_of_a_row() {
    for other in [4, 5] {
        let mut node = Node::after(&[changed(), vec![json!([point(1, "Fan 3")])]].concat());
        let last = json!([point(1, "Fan 4")]);
        let _open = node.drafts(&last);
        node.publishes(&last);
        by_hand(&node.site.folder, &leads_to(3, other));
        let left_out = node.rolls_back(2, 2).unwrap().left_out;
        assert_eq!(left_out, [left("point", &pt(1), 4)], "{other}");
    }
}

/// Somebody has altered the draft and its entry alike, so nothing tells. What the head has does, and then only the sections
/// are asked. That holds for the only row that is left out, and with another one that a later revision has changed.
#[test]
fn a_draft_that_is_altered_together_with_its_entry_does_not_hide_the_last_change_either() {
    for others in [0, 1] {
        let since = [json!([point(1, "Fan 3")]), json!([point(2, "Fan 4")])];
        let mut node = Node::after(&[&changed(), &since[..=others]].concat());
        let digest = |node: &mut Node| {
            let writer = &mut node.site.writer;
            writer.read(|moment| draft::digest(moment, id(3))).unwrap()
        };
        let was = digest(&mut node);
        // As if it had left the row as it was, which is wrong only at the end.
        let set = "before = NULL, after = '{\"name\":\"Blower\"}'";
        let sql = format!("UPDATE model_draft_change SET {set} WHERE after LIKE '%Fan 3%'");
        by_hand(&node.site.folder, &sql);
        let is = digest(&mut node);
        let sql = format!("UPDATE base_journal SET body = replace(body, '{was}', '{is}')");
        by_hand(&node.site.folder, &sql);
        let left_out = node.rolls_back(2, 2).unwrap().left_out;
        let expected = [left("point", &pt(1), 3), left("point", &pt(2), 4)];
        assert_eq!(left_out, expected[..=others]);
    }
}

/// A row of the same record and key is in two sections, as after a build that has moved the record. Each has its own last
/// change, also when one revision has changed both.
#[test]
fn rows_of_one_name_in_two_sections_are_each_named_with_their_own_last_change() {
    // The rows in the third and in the fourth revision, and which one has changed either last.
    for (since, last) in [
        ([["c", "b"], ["c", "d"]], [3, 4]),
        ([["c", "d"], ["e", "d"]], [4, 3]),
    ] {
        let mut node = Node::after(&[]);
        for (base, rows) in (0..).zip([["a", "a"], ["b", "b"], since[0], since[1]]) {
            let both = [Section::Command, Section::Access].into_iter().zip(rows);
            let both = both.map(|(it, name)| section(it, "role", 1, &named(name).to_string()));
            let base = Some(base).filter(|base| *base > 0);
            publish_on(&mut node.site.writer, base, &both.collect::<Vec<_>>()).unwrap();
        }
        // In the order of the sections.
        let left_out = node.rolls_back(2, 2).unwrap().left_out;
        assert_eq!(
            left_out,
            last.map(|at| left("role", &format!("pt_{:026}", 0), at))
        );
    }
}
