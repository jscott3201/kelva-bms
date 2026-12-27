//! That a difference is what the plan of a draft with the same changes shows, and that a draft can hold all of it.

use super::*;
use crate::draft::tests::{Site, unprepared};
use crate::draft::{Bound, DraftRefused, LARGEST_CALL, LARGEST_DRAFT, MOST_IN_A_DRAFT, NotAChange};
use crate::load::{beside_the_fields, weight};
use crate::plan::tests::size::section as many;
use crate::plan::tests::{RULES, grant, gt, pt};
use crate::plan::{PlanRefused, PlannedRow, Rules, plan_of};
use crate::value::LONGEST_TEXT;

fn head_of(site: &mut Site, sections: &[Section]) -> HeadRows {
    let read = |moment: &Transaction<'_>| HeadRows::read_by(&RULES, moment, sections);
    site.writer.read(read).unwrap()
}

/// What makes the whole head to these rows.
fn difference(site: &mut Site, wanted: &SiteRows) -> Result<Difference, NoDifference> {
    let head = head_of(site, &Section::ALL);
    Difference::of_by(&RULES, head, wanted)
}

/// The rows of a plan of a draft with these changes, made by hand.
fn planned(site: &mut Site, changes: &Value) -> Vec<PlannedRow> {
    let draft = site.open(1);
    let draft = site.change(draft, changes);
    let plan = |moment: &Transaction<'_>| plan_of(&RULES, moment, draft.id);
    site.writer.read(plan).unwrap().0.rows
}

fn id_of(record: &str, key: &str) -> RowId {
    let (record, key) = (record.to_owned(), key.to_owned());
    RowId { record, key }
}

#[test]
fn a_difference_has_the_rows_the_classes_and_the_words_of_a_plan_of_the_same_changes() {
    let mut site = Site::empty();
    site.head(None, &json!({}));
    let unchanged = grant(Some("operator"));
    let was = json!({
        "device": { "dv_1": { "name": "Controller" } },
        "point": {
            pt(1): { "name": "Fan", "unit": "K", "device": "dv_1" },
            pt(2): { "name": "Pump" },
            pt(3): { "name": "Valve", "unit": "K" },
        },
        "role": { "operator": { "rights": ["read"] } },
        "grant": { gt(1): unchanged },
    });
    site.head(Some(1), &was);
    let mut wanted = was.clone();
    let blower = json!({ "name": "Blower", "device": "dv_1", "stale_after_ms": 90 });
    wanted["point"][pt(1)] = blower.clone();
    wanted["point"][pt(4)] = json!({ "name": "Sensor" });
    drop(wanted["point"].as_object_mut().unwrap().remove(&pt(2)));
    wanted["role"]["operator"] = json!({ "rights": ["read", "command"] });
    wanted["point_meaning"] = json!({ pt(1): { "class": "Fan" } });
    let found = difference(&mut site, &rows_of(&wanted)).unwrap();
    // In another order than the difference has them.
    let changes = json!([
        ["role", "operator", { "rights": ["read", "command"] }],
        ["point", pt(4), { "name": "Sensor" }],
        ["point", pt(2), null],
        ["point_meaning", pt(1), { "class": "Fan" }],
        ["point", pt(1), blower],
    ]);
    let planned = planned(&mut site, &changes);
    assert_eq!(found.rows(), planned);
    let shown = |rows: &[PlannedRow]| rows.iter().map(ToString::to_string).collect::<String>();
    assert_eq!(shown(found.rows()), shown(&planned));
    let expected = [
        (r#"~ changed point "#, r#"{"label", "read_behaviour"}"#),
        (r#"- removed point "#, r#"{"binding_basis"}"#),
        (r#"+ new point "#, r#"{"additive"}"#),
        (r#"+ new point_meaning "#, r#"{"additive"}"#),
        (r#"~ changed role "#, r#"{"authority"}"#),
    ];
    assert_eq!(found.rows().len(), expected.len());
    for (row, (says, classes)) in found.rows().iter().zip(expected) {
        assert!(row.to_string().starts_with(says), "{row}");
        assert_eq!(format!("{:?}", row.classes), classes, "{row}");
        assert!(!row.has_moved() && row.read_in == Some(2), "{row}");
    }
    assert_eq!(found.read_in(), Some(2));
}

#[test]
fn a_head_that_is_as_it_is_wanted_has_no_difference_and_one_that_is_not_there_has_every_row() {
    let mut site = Site::empty();
    let wanted = rows_of(&json!({ "point": { pt(1): { "name": "Fan" } } }));
    let of_none = difference(&mut site, &wanted).unwrap();
    assert_eq!((of_none.read_in(), of_none.rows().len()), (None, 1));
    assert_eq!(
        (&of_none.rows()[0].before, of_none.calls().count()),
        (&None, 1)
    );
    assert_eq!(
        of_none.in_words(),
        ["the first site revision, with 1 of point"]
    );
    site.head(None, &json!({ "point": { pt(1): { "name": "Fan" } } }));
    let found = difference(&mut site, &wanted).unwrap();
    assert_eq!((found.read_in(), found.rows()), (Some(1), &[][..]));
    assert_eq!(found.calls().count(), 0);
    assert!(found.in_words().is_empty());
    let other = rows_of(&json!({ "point": { pt(1): { "name": "Pump" } } }));
    let found = difference(&mut site, &other).unwrap();
    let says = format!("changed point \"{}\": name changed", pt(1));
    assert_eq!(found.in_words(), [says]);
}

/// One row that the head has, and the same one as somebody wants it. Whatever a draft makes of the pair, the difference makes
/// the same of it: nothing to change, a change with the rows of the plan, or a refusal for the same reason.
#[test]
fn two_rows_are_the_same_when_a_draft_says_so() {
    let says = |range: Value| Some(json!({ "name": "Fan", "range": range }));
    let deep = |levels| (0..levels).fold(json!(1), |inside, _| json!([inside]));
    let long = |bytes| Some(json!({ "name": "n".repeat(bytes) }));
    let around = r#"{"name":""}"#.len();
    let longest = crate::draft::LONGEST_ROW - around;
    let same = [
        (says(json!(1)), says(json!(1.0))),
        (says(json!(0)), says(json!(-0.0))),
        (
            says(json!([100, { "a": 2 }])),
            says(json!([1e2, { "a": 2.0 }])),
        ),
        (
            says(json!(9_007_199_254_740_991_i64)),
            says(json!(9_007_199_254_740_991.0)),
        ),
        (says(json!("1.0")), says(json!("1.0"))),
        (Some(json!({})), Some(json!({}))),
    ];
    let other = [
        (says(json!(1)), says(json!(1.5))),
        (says(json!(1)), says(json!("1"))),
        (says(json!(1)), says(json!(true))),
        (says(json!([1, 2])), says(json!([2, 1]))),
        (says(json!([])), says(json!({}))),
        (says(json!("")), Some(json!({ "name": "Fan" }))),
        (says(json!("a")), says(json!("a "))),
        // Written in two ways, which nobody sees.
        (says(json!("\u{e9}")), says(json!("e\u{301}"))),
        (Some(json!({ "name": "Fan" })), Some(json!({}))),
        (Some(json!({})), None),
        (None, Some(json!({}))),
        (None, says(json!(1.0))),
        (None, says(deep(7))),
        (None, long(longest)),
    ];
    let refused = [
        (says(json!(1)), says(Value::Null)),
        (Some(json!({ "name": "Fan" })), says(Value::Null)),
        (None, says(json!([{ "a": null }]))),
        (says(json!(1)), says(json!(9_007_199_254_740_992_i64))),
        (None, says(json!(1e300))),
        (None, says(deep(8))),
        (None, long(longest + 1)),
        (None, Some(json!({ "size": 1 }))),
        // It is operated, and in no revision.
        (None, Some(json!({ "held_value": "on" }))),
    ];
    let of = |key: &str, row: Option<&Value>| match row {
        Some(row) => json!({ "point": { key: row } }),
        None => json!({}),
    };
    let ends = [
        (same.to_vec(), 0),
        (other.to_vec(), 1),
        (refused.to_vec(), 2),
    ];
    for ((before, after), expected) in ends
        .iter()
        .flat_map(|(all, end)| all.iter().map(move |it| (it, *end)))
    {
        let case = format!("{before:?} {after:?}")
            .chars()
            .take(300)
            .collect::<String>();
        let mut site = Site::empty();
        site.head(None, &of(&pt(1), before.as_ref()));
        let found = difference(&mut site, &rows_of(&of(&pt(1), after.as_ref())));
        let changes = json!([["point", pt(1), after]]);
        let draft = site.open(9);
        let end = match site.try_change(draft, &changes) {
            Ok(_) => {
                assert_eq!(
                    found.unwrap().rows(),
                    planned(&mut site, &changes),
                    "{case}"
                );
                1
            }
            Err(DraftRefused::Change {
                why: NotAChange::Nothing,
                ..
            }) => {
                assert_eq!(found.unwrap().rows(), [], "{case}");
                0
            }
            Err(DraftRefused::Change { why, .. }) => {
                let row = id_of("point", &pt(1));
                assert_eq!(found, Err(NoDifference::Row { row, why }), "{case}");
                2
            }
            Err(refused) => panic!("{refused:?}"),
        };
        assert_eq!(end, expected, "{case}");
    }
}

/// The key and the record, of a row that is wanted and of one that is to go.
#[test]
fn a_row_that_no_draft_can_name_has_no_difference_unless_it_stays_as_it_is() {
    let long = "k".repeat(LONGEST_TEXT + 1);
    for (record, key) in [
        ("point", "two\nlines"),
        ("point", ""),
        ("point", &long),
        ("sensor", "pt_1"),
    ] {
        let rows = json!({ record: { key: { "name": "Fan" } } });
        let row = id_of(record, key);
        let mut site = Site::empty();
        let draft = site.open(1);
        let change = json!([[record, key, { "name": "Fan" }]]);
        let refused = unprepared(site.try_change(draft, &change));
        let DraftRefused::Change { at: 0, why } = refused else {
            panic!("{refused:?}");
        };
        let expected = Err(NoDifference::Row { row, why });
        assert_eq!(difference(&mut site, &rows_of(&rows)), expected);
        // Now the head has it, as one that another node has published.
        let head = SectionDocument::with(Section::Drivers, rows.to_string());
        publish_on(&mut site.writer, None, &[head]).unwrap();
        assert_eq!(difference(&mut site, &SiteRows::new()), expected);
        assert_eq!(difference(&mut site, &rows_of(&rows)).unwrap().rows(), []);
    }
}

/// It would be told as a new one, and the row that the head has there would be overwritten without a word.
#[test]
fn a_row_of_a_section_that_was_not_read_is_never_taken_for_a_new_one() {
    let mut site = Site::empty();
    let records = json!({
        "point": { pt(1): { "name": "Fan" } },
        "role": { "operator": { "rights": ["read"] } },
    });
    site.head(None, &records);
    let head = head_of(&mut site, &[Section::Drivers]);
    let refused = Difference::of_by(&RULES, head.clone(), &rows_of(&records)).unwrap_err();
    let (row, section) = (id_of("role", "operator"), Section::Access);
    assert_eq!(refused, NoDifference::NotRead { row, section });
    let says = r#"role "operator" is wanted, and the section access of the site configuration was not read"#;
    assert_eq!(refused.to_string(), says);
    // And one that nobody has read is not taken away.
    let point = rows_of(&json!({ "point": records["point"] }));
    assert_eq!(Difference::of_by(&RULES, head, &point).unwrap().rows(), []);
}

/// The row of the head comes from a node that let it grow longer than a draft can. The change just fits into a call, and
/// with one byte more it does not.
#[test]
fn a_change_that_is_too_large_for_a_call_has_no_difference() {
    let around = r#"{"name":""}"#.len() + pt(1).len();
    for (more, is_refused) in [(0, false), (1, true)] {
        let row = json!({ "name": "n".repeat(LARGEST_CALL - around + more) }).to_string();
        let mut site = Site::empty();
        let head = many(Section::Drivers, "point", 1, &row);
        publish_on(&mut site.writer, None, &[head]).unwrap();
        let found = difference(&mut site, &SiteRows::new());
        if is_refused {
            let row = id_of("point", &format!("pt_{:026}", 0));
            let why = NotAChange::TooLong;
            assert_eq!(found, Err(NoDifference::Row { row, why }));
        } else {
            assert_eq!(found.unwrap().calls().count(), 1);
        }
    }
}

/// So many wanted rows of this name.
fn many_points(count: usize, name: &str) -> SiteRows {
    let row = fields(json!({ "name": name }));
    let rows = (0..count).map(|it| (id_of("point", &format!("pt_{it:026}")), row.clone()));
    rows.collect()
}

#[test]
fn more_changes_or_bytes_than_a_draft_can_have_are_refused_before_there_is_a_draft() {
    let mut site = Site::empty();
    let too_much = |bound| Err(NoDifference::Draft(DraftRefused::TooMuch(bound)));
    let most = difference(&mut site, &many_points(MOST_IN_A_DRAFT, "a")).unwrap();
    assert_eq!(
        (most.rows().len(), most.calls().count()),
        (MOST_IN_A_DRAFT, 60)
    );
    let more = difference(&mut site, &many_points(MOST_IN_A_DRAFT + 1, "a"));
    assert_eq!(more, too_much(Bound::ChangesInADraft));
    let name = "n".repeat(60_000);
    let each = name.len() + r#"{"name":""}"#.len() + pt(1).len();
    let count = LARGEST_DRAFT / each;
    assert!(difference(&mut site, &many_points(count, &name)).is_ok());
    let more = difference(&mut site, &many_points(count + 1, &name));
    assert_eq!(more, too_much(Bound::BytesInADraft));
}

/// It counts what the plan counts, so that a start is not refused here for what a plan would take, nor the other way round.
#[test]
fn a_difference_is_too_large_exactly_when_the_plan_of_its_draft_is() {
    let mut site = Site::empty();
    site.head(None, &json!({ "point": { pt(1): { "name": "Fan" } }, "device": { "dv_1": { "name": "Controller" } } }));
    let head = head_of(&mut site, &Section::ALL);
    let wanted = json!({ "point": { pt(1): { "name": "Blower" } }, "device": { "dv_1": { "name": "Controller" } } });
    let texts = [r#"{"name":"Fan"}"#, r#"{"name":"Blower"}"#].map(weight);
    let load = head.weight + beside_the_fields(&pt(1)) + texts.iter().sum::<usize>();
    let draft = site.open(1);
    let draft = site.change(draft, &json!([["point", pt(1), { "name": "Blower" }]]));
    for (heaviest_load, by) in [(load, None), (load - 1, Some(1)), (load - 300, Some(300))] {
        let rules = Rules {
            heaviest_load,
            ..RULES
        };
        let found = Difference::of_by(&rules, head.clone(), &rows_of(&wanted)).err();
        assert_eq!(found, by.map(|by| NoDifference::TooLarge { by }));
        let plan = site.writer.read(|moment| plan_of(&rules, moment, draft.id));
        assert_eq!(plan.err(), by.map(|by| PlanRefused::TooLarge { by }));
    }
}

/// What it says is for the log.
#[test]
fn a_refusal_names_the_row_and_the_debug_form_shows_none_of_what_it_says() {
    let row = id_of("point", "pt_1\u{202e}");
    let refused = NoDifference::Row {
        row,
        why: NotAChange::Key,
    }
    .to_string();
    assert!(
        refused.starts_with(r#"point "pt_1\u{202e}" cannot be changed: "#),
        "{refused}"
    );
    // Somebody has altered the store, and this goes into the log.
    let long = "k".repeat(3_000_000);
    let row = id_of(&long, &long);
    let why = NotAChange::Key;
    let refused = NoDifference::Row { row, why }.to_string();
    let cut = format!(r#""{}... (3000000 bytes)""#, &long[..LONGEST_TEXT]);
    let named = format!("{cut} {cut} cannot be changed: ");
    assert!(refused.starts_with(&named), "{refused}");
    let large = NoDifference::TooLarge { by: 1 }.to_string();
    assert_eq!(
        large,
        "the site configuration and what is to change are 0.1 MB too large for one plan"
    );
    let mut site = Site::empty();
    let found = difference(&mut site, &many_points(1, "Fan")).unwrap();
    assert!(!format!("{found:?}").contains("Fan"));
}
