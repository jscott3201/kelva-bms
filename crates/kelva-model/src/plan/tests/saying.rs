//! The text of a plan.

use super::*;

/// Byte by byte: this is what a person reads before the change is published.
#[test]
fn the_text_of_a_plan_shows_every_change_and_hides_nothing() {
    let mut site = Site::empty();
    let points =
        json!({ pt(1): { "name": "Fan" }, pt(2): { "name": "Pump" }, pt(3): { "name": "Valve" } });
    let rights = super::compared::RIGHTS;
    let long =
        |end: &str| json!({ "name": "Chiller", "address": format!("{}{end}", "a".repeat(300)) });
    let mut points = fields(points);
    points.insert(pt(5), long("1"));
    let role = json!({ "guest": { "rights": rights } });
    site.head(None, &json!({ "point": points, "role": role }));
    let draft = site.open(1);
    let more: Vec<_> = rights.iter().chain(&["administer_access"]).collect();
    let changes = json!([
        ["role", "guest", { "rights": more }],
        ["point", pt(5), long("2")],
        ["point", pt(1), { "name": "Blower", "unit": "a\u{202e}b" }],
        ["point", pt(2), null],
        ["point", pt(3), { "name": "Damper" }],
        ["point", pt(4), { "name": "n".repeat(300) }],
        ["grant", gt(1), grant(Some("operator"))],
    ]);
    let draft = site.change(draft, &changes);
    let other = site.open(2);
    site.change(other, &json!([["point", pt(2), { "name": "Second pump" }]]));
    points.insert(pt(1), json!({ "name": "Exhaust fan" }));
    points.insert(pt(3), json!({ "name": "Damper" }));
    site.head(Some(1), &json!({ "point": points, "role": role }));
    let text = site.plan(draft).to_string();
    assert_eq!(text, include_str!("saying/plan.txt"), "{text}");
}

/// The draft was begun before the first revision, and somebody else has published one with the same row since.
#[test]
fn the_text_of_a_plan_says_when_there_is_no_revision_or_was_none() {
    let mut site = Site::empty();
    let draft = site.open(1);
    let draft = site.change(draft, &json!([["point", pt(1), { "name": "Blower" }]]));
    let (id, row) = (draft.id, pt(1));
    let text = site.plan(draft).to_string();
    let expected = format!(
        "{id}, revision 2, on a site without a revision: \"Rename the fans\"\n\
         + point \"{row}\", \"Blower\"\n    name: nothing -> \"Blower\"\n"
    );
    assert_eq!(text, expected);
    site.head(None, &json!({ "point": { pt(1): { "name": "Fan" } } }));
    let text = site.plan(draft).to_string();
    let expected = format!(
        "{id}, revision 2, on the site revision 1: \"Rename the fans\"\n\
         ~ point \"{row}\", \"Fan\"\n    \
         Somebody has changed this row since it was read on a site without a revision:\n    \
         name: was nothing, is \"Fan\" -> \"Blower\"\n"
    );
    assert_eq!(text, expected);
}

/// Whoever reads the text knows as well as from the plan that there can be more than it names.
#[test]
fn the_text_of_the_other_drafts_says_what_it_leaves_out_and_what_nobody_can_read() {
    let row = |number: usize| RowId {
        record: "point".to_owned(),
        key: format!("p{number:03}"),
    };
    let other = |number: u8, title: Option<&str>, rows: usize| {
        let mut both = Listed::default();
        both.extend((1..=rows).map(row));
        OtherDraft {
            draft: id(number),
            title: title.map(str::to_owned),
            rows: both,
        }
    };
    let mut others = OtherDrafts {
        not_looked_through: 3,
        ..OtherDrafts::default()
    };
    let left_out = "Open drafts that were not looked through: 3\n";
    assert_eq!(others.to_string(), left_out);
    let many = Listed::<RowId>::MOST + 2;
    others
        .drafts
        .extend([other(1, None, 1), other(2, Some("Two\nlines"), many)]);
    let rows = (1..=100).map(|number| format!("\n    point \"p{number:03}\""));
    let expected = format!(
        "Also in other open drafts:\n  {}, which is altered and cannot be read\n    point \"p001\"\n  \
         {}, \"Two\\nlines\"{}\n    and 2 more\n{left_out}",
        text_id::<kind::Draft>(1),
        text_id::<kind::Draft>(2),
        rows.collect::<String>()
    );
    assert_eq!(others.to_string(), expected);
    assert_eq!(OtherDrafts::default().to_string(), "");
}

/// Nothing that stands in a title, in the name of a field or in a value turns the line round or begins another, also when the value
/// is cut.
#[test]
fn no_character_in_a_plan_changes_a_line_of_its_text() {
    let mut site = Site::empty();
    let draft = site.open(1);
    let hidden = "a\u{202e}b\nc";
    let draft = site.change(draft, &json!([["point", pt(1), { "name": hidden }]]));
    let mut plan = site.plan(draft);
    plan.title = hidden.to_owned();
    let lines = plan.to_string().lines().count();
    for name in [hidden.to_owned(), format!("{hidden}{}", "n".repeat(300))] {
        plan.rows[0].after = Some(fields(json!({ "name": name, hidden: 1 })));
        let text = plan.to_string();
        assert_eq!(text.lines().count(), lines + 1, "{text}");
        assert!(!text.contains('\u{202e}'), "{text}");
        // In the title, beside the key, and as the field and its value.
        assert_eq!(text.matches("a\\u{202e}b").count(), 4, "{text}");
    }
}
