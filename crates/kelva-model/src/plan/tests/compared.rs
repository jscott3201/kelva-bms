//! That the text of a plan never hides in what two values differ, however long they are.

use proptest::prelude::*;

use super::super::compared::{Compared, compared};
use super::*;

/// The rights of a role, with more characters in them than are shown of a value.
pub(super) const RIGHTS: [&str; 15] = [
    "acknowledge",
    "capture",
    "diagnose",
    "edit_drafts",
    "engineer_alarms",
    "export_site_configuration",
    "fault_work",
    "invoke",
    "operate_alarms",
    "out_of_service",
    "read",
    "read_logic",
    "run_replay",
    "tune_alarm_limits",
    "write",
];

fn role(rights: &[&str]) -> Value {
    json!({ "role": { "operator": { "rights": rights } } })
}

/// What the plan says under a row in which a field has these values.
fn lines(read: &Value, before: &Value, after: &Value) -> String {
    let of = |value: &Value| Some(fields(json!({ "note": value })));
    let row = PlannedRow {
        row: RowId {
            record: "point".to_owned(),
            key: "pt_1".to_owned(),
        },
        read_in: Some(1),
        read: of(read),
        before: of(before),
        after: of(after),
    };
    let text = row.to_string();
    let lines = text.lines().filter(|line| line.contains("note: "));
    lines.map(|line| format!("{}\n", line.trim())).collect()
}

/// The two sides have the same first 200 characters, and both have 15 rights when one is replaced by another.
#[test]
fn a_right_that_a_long_role_gets_or_loses_is_named() {
    let mut more = RIGHTS.to_vec();
    more.push("administer_access");
    let less = &RIGHTS[..14];
    let mut other = less.to_vec();
    other.push("purge");
    let mut turned = RIGHTS.to_vec();
    turned.swap(0, 1);
    let mut both = turned.clone();
    both[14] = "purge";
    for (after, says) in [
        (&*more, "16 values (added \"administer_access\")"),
        (less, "14 values (taken away \"write\")"),
        (&*other, "15 values (added \"purge\"; taken away \"write\")"),
        (&*turned, "15 values (only the order differs)"),
        (
            &*both,
            "15 values (added \"purge\"; taken away \"write\"; the others are in another order)",
        ),
        (
            &["read"],
            "1 value (taken away \"acknowledge\", \"capture\", \"diagnose\", \"edit_drafts\", \
          \"engineer_alarms\", \"export_site_configuration\", \"fault_work\", \"invoke\", \"operate_alarms\", \
          \"out_of_service\", \"read_logic\", \"run_replay\", \"tune_alarm_limits\", \"write\")",
        ),
    ] {
        let mut site = Site::empty();
        site.head(None, &role(&RIGHTS));
        let draft = site.open(1);
        let draft = site.change(draft, &json!([["role", "operator", { "rights": after }]]));
        let row = site.plan(draft).rows[0].to_string();
        let expected = format!("~ role \"operator\"\n    rights: 15 values -> {says}\n");
        assert_eq!(row, expected);
    }
}

/// Somebody has taken a right away since, and the draft gives it back beside the one that it adds.
#[test]
fn a_long_role_that_moved_says_what_somebody_did_and_what_the_draft_does() {
    let mut site = Site::empty();
    site.head(None, &role(&RIGHTS));
    let draft = site.open(1);
    let mut more = RIGHTS.to_vec();
    more.push("administer_access");
    let draft = site.change(draft, &json!([["role", "operator", { "rights": more }]]));
    site.head(Some(1), &role(&RIGHTS[..14]));
    let row = site.plan(draft).rows[0].to_string();
    let (_, line) = row.trim_end().rsplit_once('\n').unwrap();
    assert_eq!(
        line,
        "    rights: was 15 values, is 14 values (taken away \"write\") -> \
         16 values (added \"write\", \"administer_access\")"
    );
}

/// With nothing beside it, there is no difference to name. So nothing of it is left out either.
#[test]
fn a_new_role_shows_every_right_that_it_gives() {
    let rights: Vec<_> = (0..80).map(|it| format!("right_number_{it:02}")).collect();
    let after = json!({ "rights": rights });
    let mut site = Site::empty();
    let draft = site.open(1);
    let draft = site.change(draft, &json!([["role", "operator", after]]));
    let row = site.plan(draft).rows[0].to_string();
    let expected = format!(
        "+ role \"operator\"\n    rights: nothing -> {}\n",
        after["rights"]
    );
    assert_eq!(row, expected);
}

#[test]
fn a_short_list_is_shown_with_what_was_added_and_what_was_taken_away() {
    for (before, after, says) in [
        (json!(["a"]), json!(["a", "b"]), "(added \"b\")"),
        (json!([1, 2, 2]), json!([2]), "(taken away 1, 2)"),
        (
            json!([true, 1]),
            json!([1, true]),
            "(only the order differs)",
        ),
        // Of these the text says as much.
        (json!([[1]]), json!([[2]]), ""),
        (json!([]), json!("a"), ""),
    ] {
        let line = lines(&before, &before, &after);
        let space = if says.is_empty() { "" } else { " " };
        assert_eq!(line, format!("note: {before} -> {after}{space}{says}\n"));
    }
}

/// It would turn the line round, and what stands behind it would look like something else.
#[test]
fn a_hidden_character_is_spelled_out_also_where_a_value_is_named() {
    let list = |values: &[&str]| json!(values);
    let line = lines(&list(&["a"]), &list(&["a"]), &list(&["a", "b\u{202e}c"]));
    assert_eq!(
        line,
        "note: [\"a\"] -> [\"a\",\"b\\u{202e}c\"] (added \"b\\u{202e}c\")\n"
    );
}

/// Never cut before the first difference, wherever that is, and never without saying what is left out.
#[test]
fn a_long_text_is_cut_so_that_its_first_difference_is_seen() {
    let text = |start: usize, middle: &str, end: usize| {
        json!(format!("{}{middle}{}", "x".repeat(start), "z".repeat(end)))
    };
    let (x, y, z) = ("x".repeat(100), "y".repeat(100), "z".repeat(99));
    for (before, after, expected) in [
        (
            text(5_000, "a", 0),
            text(5_000, "b", 0),
            format!(
                "(4901 bytes left out, the same in both) ...{x}a\" -> \
                 (4901 bytes left out, the same in both) ...{x}b\""
            ),
        ),
        // The one is the start of the other.
        (
            text(5_000, "", 0),
            text(5_000, "b", 0),
            format!(
                "(4901 bytes left out, the same in both) ...{x}\" -> \
                 (4901 bytes left out, the same in both) ...{x}b\""
            ),
        ),
        (
            text(5_000, "a", 900),
            text(5_000, "b", 900),
            format!(
                "(4901 bytes left out, the same in both) ...{x}a{z}... (802 bytes left out, the same in both) -> \
                 (4901 bytes left out, the same in both) ...{x}b{z}... (802 bytes left out, the same in both)"
            ),
        ),
        // There is more in it than can be shown.
        (
            text(5_000, "", 900),
            text(5_000, &"y".repeat(101), 900),
            format!(
                "(4901 bytes left out, the same in both) ...{x}{z}z... (801 bytes left out, the same in both) -> \
                 (4901 bytes left out, the same in both) ...{x}{y}... (902 bytes left out, and it differs there)"
            ),
        ),
        // And here just as much as can be.
        (
            text(5_000, "", 900),
            text(5_000, &y, 900),
            format!(
                "(4901 bytes left out, the same in both) ...{x}{z}z... (801 bytes left out, the same in both) -> \
                 (4901 bytes left out, the same in both) ...{x}{y}... (901 bytes left out, the same in both)"
            ),
        ),
        // It is near the start, which is shown then.
        (
            text(1, "a", 196),
            text(1, "b", 197),
            format!(
                "\"xa{}\" -> \"xb{}... (1 byte left out, the same in both)",
                "z".repeat(196),
                "z".repeat(197)
            ),
        ),
        // Nothing is cut when both can be shown whole.
        (
            text(196, "a", 1),
            text(196, "b", 1),
            format!("\"{0}az\" -> \"{0}bz\"", "x".repeat(196)),
        ),
    ] {
        assert_eq!(
            lines(&before, &before, &after),
            format!("note: {expected}\n")
        );
    }
}

/// Where the head differs from what was read is at the start, and where the draft differs from the head is at the end.
/// One cut for all three would hide the second.
#[test]
fn a_long_value_that_moved_shows_both_differences() {
    let text = |start: &str, end: &str| json!(format!("{start}{}{end}", "x".repeat(5_000)));
    let (x, long) = ("x".repeat(99), "x".repeat(198));
    let (read, head, draft) = (text("a", "a"), text("b", "a"), text("b", "b"));
    let was = format!(
        "note: was \"a{long}... (4804 bytes left out, the same in both), \
         is \"b{long}... (4804 bytes left out, the same in both)\n"
    );
    let cut = "(4902 bytes left out, the same in both)";
    assert_eq!(
        lines(&read, &head, &draft),
        format!("{was}note: is {cut} ...x{x}a\" -> {cut} ...x{x}b\"\n")
    );
    // The head has what the draft wants.
    assert_eq!(
        lines(&read, &head, &head),
        format!("{was}note: is \"b{long}... (4804 bytes left out) -> the same\n")
    );
    // Only another field of the row has moved.
    let mut row = lines(&head, &head, &draft);
    assert_eq!(row, format!("note: {cut} ...x{x}a\" -> {cut} ...x{x}b\"\n"));
    let both = compared(Some(&head), Some(&head));
    row = format!("{} {}", both.left, both.right);
    assert_eq!(row, format!("\"b{long}... (4804 bytes left out) the same"));
    // It is in the same place in both.
    let last = |end: &str| text("b", end);
    let cut = "(4902 bytes left out, the same in both)";
    assert_eq!(
        lines(&last("a"), &last("b"), &last("c")),
        format!("note: was {cut} ...x{x}a\", is {cut} ...x{x}b\" -> {cut} ...x{x}c\"\n")
    );
}

/// Somebody hides one value between many others, or makes them so long that they cannot be named.
#[test]
fn a_list_with_more_than_can_be_shown_says_how_much_is_left_out() {
    let many: Vec<_> = (0..1_000).map(|it| json!(it + 1_000)).collect();
    let named: Vec<_> = (1_000..1_500).map(|it| it.to_string()).collect();
    assert_eq!(
        lines(&json!([]), &json!([]), &json!(many)),
        format!(
            "note: 0 values -> 1000 values (added {} and 500 more)\n",
            named.join(", ")
        )
    );
    let long = |end: &str| json!(["a", format!("{}{end}", "x".repeat(3_000))]);
    let x = "x".repeat(1_000);
    let cut = "(2006 bytes left out, the same in both)";
    assert_eq!(
        lines(&long("a"), &long("a"), &long("b")),
        format!("note: {cut} ...{x}a\"] -> {cut} ...{x}b\"]\n")
    );
}

/// No revision and no draft has one. If a plan ever does, nobody takes it for an empty one.
#[test]
fn a_value_that_cannot_be_written_is_not_shown_as_an_empty_one() {
    let (null, fan) = (json!([null]), json!("Fan"));
    let says = "a value that cannot be shown";
    assert_eq!(
        lines(&fan, &fan, &null),
        format!("note: \"Fan\" -> {says}\n")
    );
    let long = json!("x".repeat(300));
    let cut = format!("\"{}... (102 bytes left out)", "x".repeat(199));
    assert_eq!(
        lines(&null, &null, &long),
        format!("note: {says} -> {cut}\n")
    );
}

/// Values that have much in common, at the lengths at which something is cut.
fn value() -> impl Strategy<Value = Value> {
    let length = || prop::sample::select(vec![0_usize, 1, 98, 99, 100, 198, 199, 200, 2_000]);
    let text = (length(), "[ab\u{202e}\u{e9}\"\\\\]{0,3}", length());
    let text =
        text.prop_map(|(x, middle, z)| format!("{}{middle}{}", "x".repeat(x), "z".repeat(z)));
    let plain = prop_oneof![
        4 => text.clone().prop_map(Value::from),
        2 => (0..3).prop_map(Value::from),
        1 => any::<bool>().prop_map(Value::from),
    ];
    let words = prop::sample::subsequence(RIGHTS.to_vec(), 12..=15).prop_shuffle();
    prop_oneof![
        4 => plain.clone(),
        2 => prop::collection::vec(plain.clone(), 0..4).prop_map(Value::from),
        2 => words.prop_map(|words| json!(words)),
        1 => plain.prop_map(|inside| json!({ "a": inside, "b": [[1]] })),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn two_values_that_differ_never_look_the_same((left, right) in (value(), value())) {
        let Compared { left: one, right: other, change } = compared(Some(&left), Some(&right));
        if left == right {
            prop_assert!(one == other || other == "the same");
            prop_assert_eq!(&change, "");
        } else {
            prop_assert!(one != other || !change.is_empty(), "{one} {other}");
            prop_assert_ne!(&other, "the same");
        }
        // Of each at most its 2,000 characters, or of the values that are named, and a few words. One that is spelled out
        // here takes eight.
        for text in [&one, &other, &change] {
            prop_assert!(text.chars().count() < 2 * 2_000 + 8 * 3 * 3 + 200, "{text}");
            let shows_it = text.contains('\u{202e}');
            prop_assert!(!shows_it, "{text}");
        }
        // It does not go by which of the two comes first.
        let turned = compared(Some(&right), Some(&left));
        if left != right {
            prop_assert_eq!((turned.left, turned.right), (other, one));
        }
    }
}
