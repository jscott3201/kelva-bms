//! What the reader takes, and what it refuses with which line. `judge` holds it against `serde_json`.

use super::MistakeKind::*;
use super::{Bounds, Document, MistakeKind, NotWhole, Object, Value, read};

mod deep;
mod judge;
mod longest;
mod refused;
mod repeated;

/// The bounds of the longest file that the node is meant to take: that of its own settings.
const NODE_FILE: Bounds = Bounds {
    bytes: 256 * 1024,
    levels: 8,
    repeated_keys: 100,
};

/// The line and the kind of the mistake in a text.
fn mistake(text: impl AsRef<[u8]>) -> (usize, MistakeKind) {
    let mistake = read(text.as_ref(), NODE_FILE).expect_err("there is a mistake in it");
    (mistake.line, mistake.kind)
}

/// The object of a text with no key twice.
fn object(text: &str) -> Object<'_> {
    let document = read(text.as_bytes(), NODE_FILE).expect(text);
    document.refusing_repeated_keys().expect(text)
}

/// A value without its lines, in one form for each.
fn outline(value: &Value<'_>) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Boolean(is) => is.to_string(),
        Value::Number(number) => number.as_written().to_owned(),
        Value::Text(text) => format!("{text:?}"),
        Value::List(values) => {
            let values = values.iter().map(|node| outline(&node.value));
            format!("[{}]", values.collect::<Vec<_>>().join(", "))
        }
        Value::Object(object) => outline_of(object),
    }
}

fn outline_of(object: &Object<'_>) -> String {
    let entries = object.entries.iter();
    let entries = entries.map(|it| format!("{:?}: {}", it.key, outline(&it.value.value)));
    format!("{{{}}}", entries.collect::<Vec<_>>().join(", "))
}

#[test]
fn every_kind_of_value_is_given_as_it_stands_in_the_text() {
    let text = r#"{ "none" : null, "on":true,"off":false , "n":[-0, 1.50, 2E+3, 1e999],
        "o": {"": {}, "l": [ ], "brackets": "[{[{[{[{[{"}, "t": "// no /* comment # ,]}" }"#;
    let expected = r#"{"none": null, "on": true, "off": false, "n": [-0, 1.50, 2E+3, 1e999], "#
        .to_owned()
        + r#""o": {"": {}, "l": [], "brackets": "[{[{[{[{[{"}, "t": "// no /* comment # ,]}"}"#;
    assert_eq!(outline_of(&object(text)), expected);
    assert_eq!(outline_of(&object("\r\n\t {\r}\n \t\r\n")), "{}");
}

#[test]
fn each_escape_stands_for_its_character_in_a_key_and_in_a_value() {
    for (written, read) in [
        (r#"\"\\\/\b\f\n\r\t"#, "\"\\/\u{8}\u{c}\n\r\t"),
        (
            r"\u0000\u001f\u0041\u00e9\u00E9\uffff",
            "\0\u{1f}Aéé\u{ffff}",
        ),
        (
            r"\ud83d\ude00\uD800\uDC00\udbff\udfff",
            "😀\u{10000}\u{10ffff}",
        ),
        (r"\ud7ff\ue000", "\u{d7ff}\u{e000}"),
        ("a\u{7f}é€😀\u{a0}\u{2028}", "a\u{7f}é€😀\u{a0}\u{2028}"),
        ("\u{feff}a\u{feff}", "\u{feff}a\u{feff}"),
        ("", ""),
    ] {
        let text = format!("{{\"{written}\":\"{written}\"}}");
        assert_eq!(
            outline_of(&object(&text)),
            format!("{{{read:?}: {read:?}}}")
        );
    }
}

#[test]
fn the_object_and_each_key_and_value_have_the_line_on_which_they_begin() {
    let text = "\n\n{\"a\":1,\r\n\"b\"\n:\n[\n2, {\n}],\"c\"\r:\r\"d\"}";
    let object = object(text);
    let lines: Vec<_> = object
        .entries
        .iter()
        .map(|it| (it.line, it.value.line))
        .collect();
    assert_eq!((object.line, lines), (3, vec![(3, 3), (4, 6), (8, 8)]));
    let Value::List(list) = &object.entries[1].value.value else {
        panic!("b is a list");
    };
    let Value::Object(inner) = &list[1].value else {
        panic!("its second value is an object");
    };
    assert_eq!((list[0].line, list[1].line, inner.line), (7, 7, 7));
}

#[test]
fn a_whole_number_is_read_from_its_digits_and_one_that_is_none_is_told_from_one_that_does_not_fit()
{
    use NotWhole::{FractionOrExponent, OutOfRange};
    let long = "9".repeat(50_000);
    for (written, whole) in [
        ("0", Ok(0)),
        ("-0", Ok(0)),
        ("-40", Ok(-40)),
        // A double makes it even.
        ("9007199254740993", Ok(9_007_199_254_740_993)),
        ("9223372036854775807", Ok(i64::MAX)),
        ("-9223372036854775808", Ok(i64::MIN)),
        ("9223372036854775808", Err(OutOfRange)),
        ("-9223372036854775809", Err(OutOfRange)),
        ("18446744073709551615", Err(OutOfRange)),
        ("12345678901234567890", Err(OutOfRange)),
        (&long, Err(OutOfRange)),
        ("1.0", Err(FractionOrExponent)),
        ("-2.5", Err(FractionOrExponent)),
        ("2e0", Err(FractionOrExponent)),
        ("1E2", Err(FractionOrExponent)),
        ("1e999", Err(FractionOrExponent)),
    ] {
        let text = format!("{{\"a\":{written}}}");
        let Value::Number(number) = object(&text).entries[0].value.value else {
            panic!("{written} is a number");
        };
        assert_eq!((number.as_written(), number.whole()), (written, whole));
    }
}

#[test]
fn no_debug_form_shows_a_value() {
    let text =
        br#"{"a":"marked","b":4711,"c":["marked",4711,true],"d":{"e":"marked"},"a":"marked"}"#;
    let document = read(text, NODE_FILE).unwrap();
    let mut forms = vec![format!("{document:?} {document:#?}")];
    let (object, repeated) = document.with_repeated_keys();
    forms.push(format!("{object:?} {repeated:?}"));
    for entry in &object.entries {
        forms.push(format!("{entry:?} {:?}", entry.value.value));
        match &entry.value.value {
            Value::Number(number) => forms.push(format!("{number:?}")),
            Value::List(values) => forms.push(format!("{values:?}")),
            Value::Object(inner) => forms.push(format!("{inner:?}")),
            _ => {}
        }
    }
    for form in forms {
        for value in ["marked", "4711", "true"] {
            assert!(!form.contains(value), "{value} in {form}");
        }
    }
}
