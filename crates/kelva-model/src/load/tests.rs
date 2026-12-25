//! That what is counted is at least what is there, whatever the text is.

use proptest::prelude::*;
use serde_json::json;

use super::*;
use crate::canonical;

/// What the standard library needs for this value at least: every list with the room that it has when it has grown one by
/// one, and every node full.
fn least(value: &Value) -> usize {
    match value {
        Value::String(text) => text.len(),
        Value::Array(items) => {
            let room = match items.len() {
                0 => 0,
                count => count.next_power_of_two().max(4),
            };
            room * SLOT + items.iter().map(least).sum::<usize>()
        }
        Value::Object(fields) => {
            let inside = fields.iter().map(|(key, value)| key.len() + least(value));
            fields.len().div_ceil(IN_A_NODE) * NODE + inside.sum::<usize>()
        }
        _ => 0,
    }
}

fn values() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        any::<i32>().prop_map(Value::from),
        any::<bool>().prop_map(Value::from),
        ".{0,40}".prop_map(Value::from),
    ];
    leaf.prop_recursive(5, 200, 30, |inside| {
        let items = prop::collection::vec(inside.clone(), 0..30).prop_map(Value::from);
        let fields = prop::collection::btree_map(".{0,6}", inside, 0..30);
        prop_oneof![
            items,
            fields.prop_map(|it| Value::Object(it.into_iter().collect()))
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn no_value_takes_more_than_is_counted(value in values()) {
        let text = canonical::write(&value).unwrap();
        prop_assert!(weight(&text) >= text.len() + least(&value));
    }

    /// Somebody can have altered it.
    #[test]
    fn a_text_that_is_no_json_is_counted_too(text in r#"[\[\]{}",:\\a\u{e9}]{0,200}"#) {
        prop_assert!(weight(&text) >= text.len());
    }
}

/// The ones that take the most for their length.
#[test]
fn no_call_of_changes_takes_more_than_there_is_room_for_beside_the_largest_head() {
    let of = |unit: &str| unit.repeat(LARGEST_CALL / unit.len());
    let nested = |depth: usize| {
        format!(
            "[{},",
            r#"{"":"#.repeat(depth) + "1" + &"}".repeat(depth) + "]"
        )
    };
    for text in [
        of(&nested(1)),
        of(&nested(20)),
        of(r#"{"":1},"#),
        of("[],"),
        of("[1],"),
        of("1,"),
        of(r#""a","#),
        of(r#""a":1,"#),
    ] {
        for start in ["[", "{", ""] {
            let weight = weight(&format!("{start}{text}"));
            assert!(
                weight + MOST_IN_A_CALL * ROW <= HEAVIEST_CALL,
                "{}: {weight}",
                &text[..20]
            );
        }
    }
    assert_eq!(HEAVIEST_HEAD + HEAVIEST_CALL, HEAVIEST_LOAD);
}

/// Once the text, once the values.
#[test]
fn what_a_few_texts_take() {
    let node = allocated(NODE);
    for (value, expected) in [
        (json!(1), 0),
        (json!({}), 0),
        (json!({ "a": 1 }), node + 32),
        (json!([1, 2, 3, 4]), allocated(4 * SLOT)),
        (json!([1, 2, 3, 4, 5]), allocated(8 * SLOT)),
        (json!(vec![0; 32]), allocated(32 * SLOT)),
        (json!(vec![0; 33]), allocated(64 * SLOT)),
        (json!({ "a\"b": "c\\" }), node + 32 + 32),
    ] {
        let text = canonical::write(&value).unwrap();
        assert_eq!(weight(&text), allocated(text.len()) + expected, "{text}");
    }
    assert_eq!(
        weight(&"[".repeat(1 << 20)),
        allocated(1 << 20) + MAX_DEPTH * allocated(4 * SLOT)
    );
}

/// The longest one is as much as the rest of what a row takes beside its fields.
#[test]
fn the_key_of_a_row_counts_as_often_as_it_is_there() {
    let key = "k".repeat(crate::value::LONGEST_TEXT);
    assert!(beside_the_fields(&key) >= beside_the_fields("") + 3 * key.len());
    // The limit was measured with this much for each row.
    assert_eq!(beside_the_fields(""), 512);
}

/// A node with the six rows that it has after a split has room for eleven.
#[test]
fn a_row_by_itself_takes_the_name_of_its_record_and_a_wider_place() {
    let wider = size_of::<(RowId, Fields)>() - size_of::<(String, Value)>();
    let long = "n".repeat(100);
    for name in ["", "point", &long] {
        let least = AFTER_A_SPLIT * name.len() + IN_A_NODE * wider;
        assert!(AFTER_A_SPLIT * by_itself(name) >= least, "{name}");
    }
    assert_eq!(by_itself("point"), 32 + 2 * wider);
}
