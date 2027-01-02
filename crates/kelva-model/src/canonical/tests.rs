//! That one document has one text, and that no other text or value passes for a document.

use proptest::collection::{btree_map, vec};
use proptest::prelude::*;
use serde_json::json;

use super::*;

fn reason<T>(refused: Result<T, Refused>) -> Option<Reason> {
    refused.err().map(|refused| refused.reason)
}

/// The numbers are those of the scheme's own table of samples (RFC 8785, appendix B) that a document can hold,
/// and some at the edges of the rules here.
#[test]
fn a_number_has_the_fewest_digits_that_give_it_back() {
    for (number, text) in [
        (0.0, "0"),
        (-0.0, "0"),
        (1.0, "1"),
        (-21.5, "-21.5"),
        (0.1 + 0.2, "0.30000000000000004"),
        (f64::from_bits(1), "5e-324"),
        (
            f64::from_bits(0x3eb0_c6f7_a0b5_ed8c),
            "9.999999999999997e-7",
        ),
        (f64::from_bits(0x3eb0_c6f7_a0b5_ed8d), "0.000001"),
        (f64::from_bits(0x41b3_de43_5555_5553), "333333333.3333332"),
        (f64::from_bits(0x41b3_de43_5555_5554), "333333333.33333325"),
        (f64::from_bits(0x41b3_de43_5555_5555), "333333333.3333333"),
        (
            f64::from_bits(0xbecb_f647_612f_3696),
            "-0.0000033333333333333333",
        ),
        (f64::from_bits(0x4314_3ff3_c1cb_0959), "1424953923781206.2"),
        (LARGEST_NUMBER, "9007199254740991"),
        (-LARGEST_NUMBER, "-9007199254740991"),
    ] {
        assert_eq!(write(&json!(number)).as_deref(), Ok(text));
        assert_eq!(read(text).unwrap().as_f64(), Some(number), "{text}");
    }
    for same in [json!(7), json!(7.0), json!(7_i64), read("0.7e1").unwrap()] {
        assert_eq!(write(&same).as_deref(), Ok("7"));
    }
}

/// The two examples of the scheme itself, without the `null` and the number that are not taken here (RFC 8785,
/// 3.2.2 and 3.2.3).
#[test]
fn texts_and_the_order_of_keys_are_those_of_the_scheme() {
    let texts = r#"{
        "string": "\u20ac$\u000F\u000aA'\u0042\u0022\u005c\\\"\/",
        "numbers": [333333333.33333329, 4.50, 2e-3, 0.000000000000000000000000001],
        "literals": [true, false]
    }"#;
    let canonical = r#"{"literals":[true,false],"numbers":[333333333.3333333,4.5,0.002,1e-27],"string":"€$\u000f\nA'B\"\\\\\"/"}"#;
    assert_eq!(write(&read(texts).unwrap()).as_deref(), Ok(canonical));
    let keys = r#"{
        "\u20ac": "Euro", "\r": "Return", "\ufb33": "Dalet", "1": "One", "\ud83d\ude00": "Emoji",
        "\u0080": "Control", "\u00f6": "O"
    }"#;
    let canonical = "{\"\\r\":\"Return\",\"1\":\"One\",\"\u{80}\":\"Control\",\"ö\":\"O\",\"€\":\"Euro\",\
        \"😀\":\"Emoji\",\"\u{fb33}\":\"Dalet\"}";
    assert_eq!(write(&read(keys).unwrap()).as_deref(), Ok(canonical));
}

#[test]
fn a_control_character_is_escaped_in_the_shortest_way() {
    let text = write(&json!("\t\u{8}\u{c}\r\n\u{1f}")).unwrap();
    assert_eq!(text, r#""\t\b\f\r\n\u001f""#);
}

/// So it is refused, although it was read.
#[test]
fn a_canonical_text_can_be_longer_than_the_one_that_was_read() {
    let numbers = "1e15,".repeat(MAX_VALUES / 2);
    let rest = MAX_BYTES - numbers.len() - 4;
    let text = format!("[{numbers}\"{}\"]", "x".repeat(rest));
    assert_eq!(reason(write(&read(&text).unwrap())), Some(Reason::TooLong));
}

/// Characters that a text from outside has lost by the time it is stored. A document that has one all the same
/// is not the one without it.
#[test]
fn a_character_that_nobody_can_see_stays_and_makes_another_document() {
    let plain = write(&json!("Fan 1")).unwrap();
    for ch in [
        '\0',
        '\u{1b}',
        '\u{7f}',
        '\u{85}',
        '\u{200b}',
        '\u{202e}',
        '\u{2028}',
        '\u{2066}',
        '\u{feff}',
        '\u{e0041}',
    ] {
        let document = json!(format!("Fan{ch} 1"));
        let text = write(&document).unwrap();
        assert_ne!(text, plain);
        assert_eq!(read(&text), Ok(document));
        assert_eq!(text.contains(ch), ch >= ' ', "{ch:?}");
    }
}

#[test]
fn a_text_that_is_no_document_is_refused_with_the_place() {
    for (text, reason, at) in [
        ("", Reason::NotJson, (1, 0)),
        ("{\"a\":1} x", Reason::NotJson, (1, 9)),
        ("{\"a\":1,}", Reason::NotJson, (1, 8)),
        ("{\"a\":\n NaN}", Reason::NotJson, (2, 2)),
        ("[Infinity]", Reason::NotJson, (1, 2)),
        ("[1e400]", Reason::NotJson, (1, 6)),
        ("[01]", Reason::NotJson, (1, 3)),
        ("\u{feff}{}", Reason::NotJson, (1, 1)),
        ("\"\\ud800\"", Reason::NotJson, (1, 8)),
        ("{\"a\":null}", Reason::Null, (1, 9)),
        ("[9007199254740992]", Reason::NumberTooLarge, (1, 17)),
        ("[-9007199254740993]", Reason::NumberTooLarge, (1, 18)),
        ("[1e300]", Reason::NumberTooLarge, (1, 6)),
        ("{\"a\":1,\n\"a\":1}", Reason::KeyTwice, (2, 3)),
        ("{\"b\":{\"a\":1,\"\\u0061\":2}}", Reason::KeyTwice, (1, 20)),
        ("{\"a\":1,\"b\":2,\"a\":1}", Reason::KeyTwice, (1, 16)),
    ] {
        let refused = read(text).unwrap_err();
        assert_eq!((refused.reason, refused.at), (reason, Some(at)), "{text}");
        assert!(refused.to_string().contains(&format!("line {}", at.0)));
    }
}

#[test]
fn a_document_in_another_spelling_has_the_same_canonical_text() {
    let canonical = r#"{"a":[1,"A/é"],"b":0}"#;
    assert_eq!(write(&read(canonical).unwrap()).as_deref(), Ok(canonical));
    for other in [
        r#"{"b":0,"a":[1,"A/é"]}"#,
        r#"{"a":[1, "A/é"],"b":0}"#,
        r#"{"a":[1,"A/é"],"b":0} "#,
        r#"{"a":[1.0,"A/é"],"b":0}"#,
        r#"{"a":[1e0,"A/é"],"b":0}"#,
        r#"{"a":[1,"A/é"],"b":-0}"#,
        r#"{"a":[1,"\u0041/é"],"b":0}"#,
        r#"{"a":[1,"A\/é"],"b":0}"#,
        r#"{"a":[1,"A/\u00e9"],"b":0}"#,
    ] {
        assert_eq!(write(&read(other).unwrap()).as_deref(), Ok(canonical));
    }
}

/// `serde_json` makes a `null` of a number that is not finite before anybody can look at it.
#[test]
fn a_number_that_is_not_finite_has_no_text() {
    for number in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            reason(write(&json!({ "limit": number }))),
            Some(Reason::Null)
        );
    }
    for number in [1e300, -1e300, LARGEST_NUMBER + 1.0] {
        assert_eq!(reason(write(&json!(number))), Some(Reason::NumberTooLarge));
    }
    assert_eq!(
        reason(write(&json!(u64::MAX))),
        Some(Reason::NumberTooLarge)
    );
    assert_eq!(
        reason(write(&json!(i64::MIN))),
        Some(Reason::NumberTooLarge)
    );
}

/// Also one at which a reader without a bound would run out of its stack.
#[test]
fn the_first_text_past_each_bound_is_refused_and_the_one_before_is_read() {
    let nested = |depth| "[".repeat(depth) + &"]".repeat(depth);
    let objects = |depth| "{\"a\":".repeat(depth - 1) + "{}" + &"}".repeat(depth - 1);
    let values = |values| format!("[{}0]", "0,".repeat(values - 2));
    let long = |bytes| format!("\"{}\"", "x".repeat(bytes - 2));
    for (reason, last, first) in [
        (Reason::TooDeep, nested(MAX_DEPTH), nested(MAX_DEPTH + 1)),
        (Reason::TooDeep, nested(1), nested(1_000_000)),
        (Reason::TooDeep, objects(MAX_DEPTH), objects(MAX_DEPTH + 1)),
        (
            Reason::TooManyValues,
            values(MAX_VALUES),
            values(MAX_VALUES + 1),
        ),
        (Reason::TooLong, long(MAX_BYTES), long(MAX_BYTES + 1)),
    ] {
        assert!(read(&last).is_ok(), "{reason:?}");
        assert_eq!(self::reason(read(&first)), Some(reason));
    }
}

#[test]
fn the_first_value_past_each_bound_has_no_text_and_the_one_before_has() {
    let nested = |depth| (1..depth).fold(json!([]), |inside, _| json!([inside]));
    let objects = |depth| (1..depth).fold(json!({}), |inside, _| json!({ "a": inside }));
    let values = |values| json!(vec![0; values - 1]);
    let long = |bytes| json!("x".repeat(bytes - 2));
    for (reason, last, first) in [
        (Reason::TooDeep, nested(MAX_DEPTH), nested(MAX_DEPTH + 1)),
        (Reason::TooDeep, objects(MAX_DEPTH), objects(MAX_DEPTH + 1)),
        (
            Reason::TooManyValues,
            values(MAX_VALUES),
            values(MAX_VALUES + 1),
        ),
        (Reason::TooLong, long(MAX_BYTES), long(MAX_BYTES + 1)),
    ] {
        assert!(write(&last).is_ok(), "{reason:?}");
        assert_eq!(self::reason(write(&first)), Some(reason));
    }
}

/// Every row of `document`, where it is.
fn rows_of(document: &Value) -> SomeRows<'_> {
    let records = document.as_object().unwrap().iter();
    let records = records.map(|(name, rows)| {
        let rows = rows.as_object().unwrap().iter();
        let rows = rows.map(|(key, row)| (key.as_str(), row));
        (name.as_str(), rows.collect())
    });
    records.collect()
}

/// How many values there are in this one, and itself.
fn count(value: &Value) -> usize {
    1 + match value {
        Value::Array(items) => items.iter().map(count).sum(),
        Value::Object(members) => members.values().map(count).sum(),
        _ => 0,
    }
}

/// The document has two records and three rows, and the value stands in one of them.
#[test]
fn the_rows_of_a_document_have_its_text_and_its_bounds() {
    let document =
        |value: Value| json!({ "b": { "1": {}, "2": { "it": value } }, "a": { "1": {} } });
    let nested = |depth| (1..depth).fold(json!([]), |inside, _| json!([inside]));
    let values = |values| json!(vec![0; values - 1]);
    let long = |bytes| json!("x".repeat(bytes - 2));
    // What the document has beside the value: its bytes, and itself, two records and three rows.
    let bytes = write(&document(json!(0))).unwrap().len() - 1;
    for (reason, last, first) in [
        (
            Reason::TooDeep,
            nested(MAX_DEPTH - 3),
            nested(MAX_DEPTH - 2),
        ),
        (
            Reason::TooManyValues,
            values(MAX_VALUES - 6),
            values(MAX_VALUES - 5),
        ),
        (
            Reason::TooLong,
            long(MAX_BYTES - bytes),
            long(MAX_BYTES - bytes + 1),
        ),
    ] {
        let last = document(last);
        let whole = write(&last);
        assert!(whole.is_ok(), "{reason:?}");
        let whole = whole.map(|text| (text, count(&last)));
        assert!(
            whole == write_rows(rows_of(&last)),
            "{reason:?}: another text, or another number of values"
        );
        let first = document(first);
        let rows = write_rows(rows_of(&first)).map(|(text, _)| text);
        for refused in [write(&first), rows] {
            assert_eq!(self::reason(refused), Some(reason));
        }
    }
}

/// What is written of a value that is too long takes no more memory than one that fits.
#[test]
fn a_text_for_which_there_is_no_room_is_not_begun() {
    let most = 100;
    let long = "x".repeat(MAX_BYTES);
    for value in [
        json!(long),
        json!(["x", long]),
        json!({ "x": long }),
        json!({ long: 1 }),
        json!(vec!["x"; 1_000]),
    ] {
        let mut writer = Writer::up_to(most);
        assert_eq!(writer.value(&value, 0), Err(Reason::TooLong));
        // The marks around the last text that had room.
        assert!(writer.text.len() <= most + 3, "{}", writer.text.len());
    }
}

fn document() -> impl Strategy<Value = Value> {
    let number = -LARGEST_NUMBER..=LARGEST_NUMBER;
    let one = prop_oneof![
        any::<bool>().prop_map(Value::from),
        number.prop_map(Value::from),
        (-1e-3..1e-3).prop_map(Value::from),
        (-9_i64..9).prop_map(Value::from),
        any::<String>().prop_map(Value::from),
    ];
    one.prop_recursive(4, 40, 6, |inside| {
        prop_oneof![
            vec(inside.clone(), 0..6).prop_map(Value::from),
            btree_map(any::<String>(), inside, 0..6)
                .prop_map(|members| Value::Object(members.into_iter().collect())),
        ]
    })
}

/// The same document as somebody else may write it: its keys the other way round, and with space between.
fn otherwise(document: &Value) -> String {
    match document {
        Value::Array(items) => {
            let items: Vec<_> = items.iter().map(otherwise).collect();
            format!("[ {}\n]", items.join(" ,"))
        }
        Value::Object(members) => {
            let members = members.iter().rev();
            let members: Vec<_> = members
                .map(|(key, value)| format!("{} : {}", Value::from(key.as_str()), otherwise(value)))
                .collect();
            format!("{{\t{} }}", members.join(",\r\n"))
        }
        Value::Number(number) => format!("{:e}", number.as_f64().unwrap()),
        other => other.to_string(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn a_document_has_one_text_however_somebody_writes_it(document in document()) {
        let text = write(&document).unwrap();
        prop_assert_eq!(write(&read(&text).unwrap()).unwrap(), &text[..]);
        let other = read(&otherwise(&document)).unwrap();
        prop_assert_eq!(write(&other).unwrap(), text);
    }

    #[test]
    fn a_number_comes_back_as_the_same_double_or_is_refused(bits in any::<u64>()) {
        let number = f64::from_bits(bits);
        prop_assume!(number.is_finite());
        match write(&json!(number)) {
            Ok(text) => prop_assert_eq!(read(&text).unwrap().as_f64(), Some(number)),
            Err(refused) => {
                prop_assert_eq!(refused.reason, Reason::NumberTooLarge);
                prop_assert!(number.abs() > LARGEST_NUMBER);
            }
        }
    }

    #[test]
    fn whatever_short_text_is_read_has_a_canonical_one(text in "[\\[\\]{}:, \"a\\\\u0-9eE.+-]{0,40}") {
        if let Ok(document) = read(&text) {
            let text = write(&document).unwrap();
            prop_assert_eq!(write(&read(&text).unwrap()).unwrap(), text);
        }
    }
}
