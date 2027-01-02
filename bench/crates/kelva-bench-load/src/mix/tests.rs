//! What a mix file may say, held against its schema, and that every change of a value can be seen.

use bacnet_types::enums::EngineeringUnits;
use proptest::prelude::*;
use serde_json::{Value as Json, json};

use super::{Class, DAY, MOST_BYTES, Mix, ObjectKind, ReadBy, Value};
use schema::takes;

mod schema;

/// A mix that the reader takes. The rows below change one thing in it.
const PLAIN: &str = r#"{
  "classes": [
    {
      "name": "warm-1",
      "points": 2,
      "object": "analog-input",
      "change_every_seconds": 60,
      "low": -5,
      "high": 5.5,
      "change": 0.5,
      "read_by": "cov",
      "read_every_seconds": 300
    }
  ]
}
"#;

/// `PLAIN` with the first `old` in it replaced.
fn with(old: &str, new: &str) -> String {
    assert!(PLAIN.contains(old), "{old} is not in the file");
    PLAIN.replacen(old, new, 1)
}

/// `PLAIN` with another object type and other values, each as it stands in a file.
fn with_values(object: &str, low: &str, high: &str, change: &str) -> String {
    let text = with("analog-input", object).replace("\"low\": -5", &format!("\"low\": {low}"));
    let text = text.replace("\"high\": 5.5", &format!("\"high\": {high}"));
    text.replace("\"change\": 0.5", &format!("\"change\": {change}"))
}

/// Each row: the line that the mistake names, who refuses the file, what is replaced, by what, and what is said.
/// `reader` stands where no schema can say it: it sees no key twice, no digits, no bytes, and cannot compare two values.
/// 4294967298 is 2 in the lowest 32 bits.
const REFUSED: &str = r##"
 5 | reader | "points": 2 | "points": 2, "points": 2 | "points" is there twice
 5 | reader | "points": 2 | "points": 2, "p\u006fints": 2 | "points" is there twice
 2 | reader | "classes": [ | "note": "", "note": "", "classes": [ | "note" is there twice
 5 | both | "points": 2 | "points": 2, "note": "secret" | "note" is no key of this object
 2 | both | "classes": [ | "size": "secret", "classes": [ | "size" is no key of this object
 5 | both | "points": 2 | "points": 2, "x": 1, "y": 2 | "x" is no key of this object
 1 | both | "classes" | "size" | "classes" is missing in the object that begins here
 3 | both | "name": "warm-1", | | "name" is missing in the object that begins here
 5 | both | "points": 2 | "points": null | "points" has to be a whole number from 1 to 500
 2 | both | "classes": [ | "classes": [7, | "classes" has to be a list of 1 to 32 objects
 2 | both | "classes": [ | "note": null, "classes": [ | "note" has to be a text of at most 1024 bytes
 5 | reader | "points": 2 | "points": 2.0 | "points" has to be a whole number from 1 to 500
 5 | reader | "points": 2 | "points": 2e0 | "points" has to be a whole number from 1 to 500
 5 | both | "points": 2 | "points": 2.5 | "points" has to be a whole number from 1 to 500
 5 | both | "points": 2 | "points": -2 | "points" has to be a whole number from 1 to 500
 5 | both | "points": 2 | "points": 18446744073709551618 | "points" has to be a whole number from 1 to 500
 5 | both | "points": 2 | "points": 4294967298 | "points" has to be a whole number from 1 to 500
 7 | both | 60 | 4294967298 | "change_every_seconds" has to be a whole number from 1 to 86400
12 | both | 300 | 4294967298 | "read_every_seconds" has to be a whole number from 1 to 86400
12 | both | 300 | 86401 | "read_every_seconds" has to be a whole number from 1 to 86400
 4 | both | warm-1 | \ud800 | this is not JSON: a text has an escape that stands for no character
 5 | both | "points" | "\udc00" | this is not JSON: a text has an escape that stands for no character
 1 | both | { | [{ | the file has to be one object
 2 | both | "classes": [ | // a comment | this is not JSON: a comment stands here, and JSON has none
12 | both | 300 | 300, | this is not JSON: a comma stands behind the last entry
 5 | both | 2, | 02, | this is not JSON: a number is not written as JSON writes one
 8 | both | -5 | NaN | this is not JSON: a value has to stand here
 4 | both | "warm-1" | warm-1 | this is not JSON: a value has to stand here
 6 | both | 2, | 2 | this is not JSON: a comma is missing before this
 7 | both | "change_every_seconds": | "change_every_seconds" | this is not JSON: a colon is missing behind a key
10 | both | "change": | change: | this is not JSON: a key has to be a text in double quotation marks
 4 | both | warm-1 | \x | this is not JSON: a text has an escape that JSON does not have
 5 | both | "points": 2 | "points": [] | "points" has to be a whole number from 1 to 500
 5 | both | "points": 2 | "points": [[]] | the file has more than 4 levels of objects and lists
 4 | both | warm-1 | | "name" has to begin with a letter and be of a to z, 0 to 9 and -
 4 | both | warm-1 | Warm | "name" has to begin with a letter and be of a to z, 0 to 9 and -
 4 | both | warm-1 | 1-warm | "name" has to begin with a letter and be of a to z, 0 to 9 and -
 4 | both | warm-1 | warm_1 | "name" has to begin with a letter and be of a to z, 0 to 9 and -
 6 | both | analog-input | analog-output | "object" has to be analog-input, binary-input, multi-state-input or accumulator
11 | both | cov | push | "read_by" has to be cov or polling
 9 | both | 5.5 | 1e400 | "high" has to be a number from -1000000000 to 1000000000
10 | both | 0.5 | 0 | "change" has to be a number from 0.000001 to 1000000000
10 | both | 0.5 | -0.5 | "change" has to be a number from 0.000001 to 1000000000
10 | reader | 0.5 | 10.6 | "change" has to fit between low and high at least once
 9 | reader | 5.5 | -6 | "high" has to be above low
10 | reader | 5.5 | 500001 | "change" has to be at least a millionth of the larger of low and high
 8 | both | analog-input | binary-input | "low" has to be 0 for a binary-input
 8 | both | analog-input | multi-state-input | "low" has to be 1 for a multi-state-input
 8 | both | analog-input | accumulator | "low" has to be a whole number from 0 for an accumulator
"##;

#[test]
fn each_mistake_is_refused_with_its_line_and_key_and_the_schema_takes_only_what_it_cannot_see() {
    for row in REFUSED.lines().filter(|row| !row.is_empty()) {
        let [line, who, old, new, what] = row.split('|').map(str::trim).collect::<Vec<_>>()[..]
        else {
            panic!("a row has five columns: {row}");
        };
        let text = with(old, new);
        let mistake = Mix::read(text.as_bytes()).expect_err(row);
        assert_eq!(mistake.to_string(), format!("line {line}: {what}"), "{row}");
        assert_eq!(takes(&text), who == "reader", "{row}");
    }
}

/// Each row: the object type, low, high and change, and the key and the line of the one that has to change, if any.
#[test]
fn the_values_of_a_class_fit_its_object_and_the_schema_says_so_too() {
    let (fits, low_is, high_is, change_is) = (
        "",
        "line 8: \"low\" ",
        "line 9: \"high\" ",
        "line 10: \"change\" ",
    );
    for (object, low, high, change, wrong) in [
        ("analog-input", "-1e9", "1e9", "1000", fits),
        ("analog-input", "0", "0.000001", "0.000001", fits),
        ("analog-input", "0", "1e9", "1e9", fits),
        ("analog-input", "0.1", "0.3", "0.2", fits),
        ("analog-input", "20.1", "20.3", "0.2", fits),
        ("analog-input", "0", "1", "0.00000095", change_is),
        ("analog-input", "-1e9", "1e9", "1000000001", change_is),
        ("analog-input", "-1000000001", "0", "1000", low_is),
        ("analog-input", "1000000001", "1e9", "1000", low_is),
        ("analog-input", "-1e9", "-1000000001", "1000", high_is),
        ("analog-input", "0", "1000000001", "1000", high_is),
        ("binary-input", "0", "1", "1", fits),
        ("binary-input", "0.0", "1.0", "1.0", fits),
        ("binary-input", "-1", "1", "1", low_is),
        ("binary-input", "0", "2", "1", high_is),
        ("binary-input", "0", "1", "0.5", change_is),
        ("multi-state-input", "1", "2", "1", fits),
        ("multi-state-input", "1", "1024", "1", fits),
        ("multi-state-input", "0", "4", "1", low_is),
        ("multi-state-input", "1", "1", "1", high_is),
        ("multi-state-input", "1", "1025", "1", high_is),
        ("multi-state-input", "1", "4.5", "1", high_is),
        ("multi-state-input", "1", "4", "2", change_is),
        ("accumulator", "0", "1000000000", "7", fits),
        ("accumulator", "-1", "9", "1", low_is),
        ("accumulator", "0.5", "9", "1", low_is),
        ("accumulator", "0", "9.5", "1", high_is),
        ("accumulator", "0", "9", "1.5", change_is),
    ] {
        let text = with_values(object, low, high, change);
        let said = Mix::read(text.as_bytes())
            .err()
            .map_or(String::new(), |it| it.to_string());
        assert_eq!(said.is_empty(), wrong.is_empty(), "{said}: {text}");
        assert!(said.starts_with(wrong), "{said}: {text}");
        assert_eq!(takes(&text), wrong.is_empty(), "{text}");
    }
}

#[test]
fn every_key_is_needed_and_has_one_kind_and_the_same_bounds_in_the_reader_and_the_schema() {
    let plain: Json = serde_json::from_str(PLAIN).unwrap();
    let holds = |place: &str, key: &str, value: Option<Json>, is_taken: bool| {
        let mut file = plain.clone();
        let object = file.pointer_mut(place).unwrap().as_object_mut().unwrap();
        object.remove(key);
        object.extend(value.map(|value| (key.to_owned(), value)));
        let text = file.to_string();
        let took = (Mix::read(text.as_bytes()).is_ok(), takes(&text));
        assert_eq!(took, (is_taken, is_taken), "{text}");
    };
    let (top, class) = ("", "/classes/0");
    let keys = plain["classes"][0].as_object().unwrap().keys();
    let mut all: Vec<_> = keys.map(|key| (class, key.as_str())).collect();
    all.extend([(top, "$schema"), (top, "note"), (top, "classes")]);
    for (place, key) in all {
        holds(place, key, None, place == top && key != "classes");
        let is_text = !plain.pointer(place).unwrap()[key].is_number();
        let other = if is_text { json!(7) } else { json!("7") };
        for wrong in [json!(null), json!(true), json!([]), json!({}), other] {
            holds(place, key, Some(wrong), false);
        }
    }
    for (key, most) in [
        ("points", 500),
        ("change_every_seconds", DAY),
        ("read_every_seconds", DAY),
    ] {
        for (value, is_taken) in [(0, false), (1, true), (most, true), (most + 1, false)] {
            holds(class, key, Some(json!(value)), is_taken);
        }
    }
    for (place, key, most) in [
        (class, "name", 40),
        (top, "$schema", 1024),
        (top, "note", 1024),
    ] {
        holds(place, key, Some(json!("a".repeat(most))), true);
        holds(place, key, Some(json!("a".repeat(most + 1))), false);
    }
}

/// The names that the protocol gives its units, in the one spelling that a file has. Which of them there are, only the
/// reader can say, and which objects have units the schema says too.
#[test]
fn a_point_has_the_unit_that_the_protocol_names_and_only_where_its_object_has_one() {
    let refusal = |object: &str, units: Json| {
        let (low, high) = if object == "multi-state-input" {
            ("1", "2")
        } else {
            ("0", "1")
        };
        let text = with_values(object, low, high, "1");
        let text = text.replacen(
            "\"points\": 2",
            &format!("\"points\": 2, \"units\": {units}"),
            1,
        );
        let mix = Mix::read(text.as_bytes()).map(|mix| mix.classes()[0].units);
        (mix.map_err(|it| it.to_string()), takes(&text))
    };
    for (known, units) in EngineeringUnits::ALL_NAMED {
        let name = json!(known.to_ascii_lowercase().replace('_', "-"));
        assert_eq!(refusal("analog-input", name), (Ok(*units), true));
    }
    let percent = EngineeringUnits::PERCENT;
    assert_eq!(
        refusal("accumulator", json!("percent")),
        (Ok(percent), true)
    );
    let plain = Mix::read(PLAIN.as_bytes()).unwrap();
    assert_eq!(plain.classes()[0].units, EngineeringUnits::NO_UNITS);

    let (unknown, long) = (
        "has to be a unit by its BACnet name, such as degrees-celsius",
        "a".repeat(65),
    );
    let no_text = "has to be a text of at most 64 bytes";
    let other_object = "is for an analog-input or an accumulator";
    for (object, units, what, schema_takes) in [
        ("analog-input", json!("kelvins"), unknown, true),
        ("analog-input", json!("62"), unknown, false),
        ("analog-input", json!("DEGREES_CELSIUS"), unknown, false),
        ("analog-input", json!("Degrees-Celsius"), unknown, false),
        ("analog-input", json!("degreescelsius"), unknown, true),
        ("analog-input", json!(""), unknown, false),
        ("analog-input", json!(62), no_text, false),
        ("analog-input", json!(null), no_text, false),
        ("analog-input", json!(long), no_text, false),
        ("binary-input", json!("percent"), other_object, false),
        ("multi-state-input", json!("percent"), other_object, false),
    ] {
        let said = Err(format!("line 5: \"units\" {what}"));
        assert_eq!(refusal(object, units), (said, schema_takes));
    }
}

/// 0.3 / 0.1 is a hair below 3 in binary. 1.9999998 is close to 2 without being a rounded one, and an accumulator
/// has no such hair to give.
#[test]
fn the_highest_value_is_reached_where_a_division_rounds_and_never_passed() {
    for (object, high, change, places, highest) in [
        ("analog-input", "0.3", "0.1", 4, Value::Analog(0.3)),
        ("analog-input", "0.35", "0.1", 4, Value::Analog(0.3)),
        (
            "analog-input",
            "0.9999999",
            "0.5",
            3,
            Value::Analog(0.9999999),
        ),
        (
            "accumulator",
            "999999999",
            "500000000",
            2,
            Value::Total(500_000_000),
        ),
    ] {
        let mix = Mix::read(with_values(object, "0", high, change).as_bytes()).unwrap();
        let class = &mix.classes()[0];
        assert_eq!(class.places(), places, "{high} by {change}");
        assert_eq!(class.value(places - 1), highest);
    }
}

/// `count` classes of `points` points each.
fn classes(count: usize, points: u32) -> String {
    let class = &PLAIN[PLAIN.find("    {").unwrap()..PLAIN.find("\n  ]").unwrap()];
    let named = |place| {
        let class = class.replace("warm-1", &format!("c{place}"));
        class.replace("\"points\": 2", &format!("\"points\": {points}"))
    };
    let all: Vec<_> = (0..count).map(named).collect();
    PLAIN.replace(class, &all.join(",\n"))
}

#[test]
fn the_last_size_within_each_bound_is_taken_and_the_first_past_it_refused() {
    let padded = |bytes: usize| format!("{PLAIN}{}", " ".repeat(bytes - PLAIN.len()));
    let noted = |note: &str| with("\"classes\"", &format!("\"note\": \"{note}\", \"classes\""));
    let deep = |levels: usize| "[".repeat(levels) + &"]".repeat(levels);
    let twice = classes(2, 1).replace("c1", "c0");
    let refusal = |text: &str| Mix::read(text.as_bytes()).err().map(|it| it.to_string());
    for (text, refused, schema_takes) in [
        (padded(MOST_BYTES), None, true),
        (
            padded(MOST_BYTES + 1),
            Some("line 1: the file has more than 65536 bytes"),
            true,
        ),
        (classes(32, 1), None, true),
        (
            classes(33, 1),
            Some("line 2: \"classes\" has to be a list of 1 to 32 objects"),
            false,
        ),
        (
            classes(0, 1),
            Some("line 2: \"classes\" has to be a list of 1 to 32 objects"),
            false,
        ),
        (classes(1, 500), None, true),
        (classes(2, 250), None, true),
        (
            classes(2, 251),
            Some("line 16: \"points\" gives a device more than 500 points"),
            true,
        ),
        (
            twice,
            Some("line 15: \"name\" is the name of another class too"),
            true,
        ),
        // The bound is in bytes, and each of these letters has two.
        (noted(&"é".repeat(512)), None, true),
        (
            noted(&"é".repeat(513)),
            Some("line 2: \"note\" has to be a text of at most 1024 bytes"),
            true,
        ),
        // The schema's own reader gives up at 128 levels.
        (
            with("2,", &format!("{},", deep(30_000))),
            Some("line 5: the file has more than 4 levels of objects and lists"),
            false,
        ),
        (
            with(
                "\"points\"",
                &format!("\"deep\": {}, \"points\"", deep(30_000)),
            ),
            Some("line 5: the file has more than 4 levels of objects and lists"),
            false,
        ),
    ] {
        assert_eq!(refusal(&text).as_deref(), refused);
        assert_eq!(takes(&text), schema_takes, "{refused:?}");
    }
}

#[test]
fn a_file_that_is_no_text_or_no_single_object_is_refused() {
    for (bytes, said) in [
        (&b""[..], "line 1: the file has to be one object"),
        (b"[]", "line 1: the file has to be one object"),
        (b"7", "line 1: the file has to be one object"),
        (
            b"\xef\xbb\xbf{}",
            "line 1: the file begins with a byte order mark",
        ),
        (
            b"{\n\n\"note\": \"\xff\"}",
            "line 3: this is not UTF-8 text",
        ),
        (
            b"{\n}\n{}",
            "line 3: this is not JSON: something stands behind the object",
        ),
        (
            b"{\n\"note\": \"a\tb\"}",
            "line 2: this is not JSON: a text has a control character, such as a line end or a tab",
        ),
        (
            b"{\n\"note\":\n7}",
            "line 2: \"note\" has to be a text of at most 1024 bytes",
        ),
        (
            b"{\n\"note\":",
            "line 2: this is not JSON: the file ends before the object is closed",
        ),
    ] {
        assert_eq!(Mix::read(bytes).unwrap_err().to_string(), said);
        assert!(!takes(&String::from_utf8_lossy(bytes)), "{said}");
    }
}

#[test]
fn a_hostile_key_is_shown_escaped_and_cut_and_its_value_never() {
    let key = format!("\\u001b[2J\u{202e}{}", "k".repeat(100));
    let text = with("\"points\"", &format!("\"{key}\": \"secret\", \"points\""));
    let shown = format!("\"\\u{{1b}}[2J\\u{{202e}}{}\"", "k".repeat(55));
    let what = Mix::read(text.as_bytes()).unwrap_err().what;
    assert_eq!(what, format!("{shown} is no key of this object"));
}

#[test]
fn no_mistake_shows_a_value_wherever_it_stands() {
    for old in [
        "\"warm-1\"",
        "2",
        "\"analog-input\"",
        "60",
        "-5",
        "5.5",
        "0.5",
        "\"cov\"",
        "300",
    ] {
        for new in [
            "\"Marked\"",
            "[\"Marked\"]",
            "{\"a\": \"Marked\"}",
            "[[\"Marked\"]]",
            "\"Marked",
            "Marked",
            "\"Marked\\x\"",
            "\"Marked\" 7",
        ] {
            let what = Mix::read(with(old, new).as_bytes()).unwrap_err().what;
            assert!(!what.contains("Marked"), "{what}");
        }
    }
}

#[test]
fn the_shipped_mix_is_the_first_one_of_the_issue_and_the_schema_takes_it() {
    let mix = Mix::shipped().unwrap();
    let rows: Vec<_> = mix.classes().iter().map(row).collect();
    fn row(it: &Class) -> (&str, u32, ObjectKind, u32, ReadBy, u32) {
        let every = (it.change_every_seconds, it.read_every_seconds);
        (&it.name, it.points, it.object, every.0, it.read_by, every.1)
    }
    use {ObjectKind::*, ReadBy::*};
    let first = [
        ("temperatures", 16, AnalogInput, 60, Polling, 30),
        ("positions", 10, AnalogInput, 120, Cov, 300),
        ("states", 6, BinaryInput, 1800, Cov, 300),
        ("modes", 14, MultiStateInput, 1800, Polling, 30),
        ("meters", 4, Accumulator, 60, Polling, 300),
    ];
    assert_eq!(rows, first);
    assert_eq!(mix.classes().iter().map(|it| it.points).sum::<u32>(), 50);
    let units: Vec<_> = mix.classes().iter().map(|it| it.units.to_raw()).collect();
    assert_eq!(
        units,
        [62, 98, 95, 95, 19],
        "the numbers that the protocol gives them"
    );
    let states: Vec<_> = mix
        .classes()
        .iter()
        .map(|it| (it.states(), it.pulses()))
        .collect();
    let none = (None, None);
    assert_eq!(states, [none, none, none, (Some(4), None), (None, Some(3))]);
    let rate = |it: &Class| f64::from(it.points) / f64::from(it.change_every_seconds);
    let together: f64 = mix.classes().iter().map(rate).sum();
    assert!((together - 0.428).abs() < 0.0005, "{together} a second");

    let text = include_str!("../../mix.json");
    assert!(takes(text));
    assert!(text.contains("It was not measured at a site."));
}

/// What `REFUSED` marks with `reader`, but for what the texts below do not hold.
const ONLY_THE_READER_SEES: [&str; 3] = ["above low", "has to fit between", "a millionth"];

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn reader_and_schema_agree_but_for_what_only_the_reader_can_see(
        object in prop::sample::select(vec![
            "analog-input", "binary-input", "multi-state-input", "accumulator", "device",
        ]),
        values in prop::array::uniform3(prop::sample::select(vec![
            "-1", "0", "1", "1.0", "2", "4", "0.5", "1e3", "1024", "1025", "1e9", "2e9", "1e-6", "1e-7", "null",
        ])),
        points in prop::sample::select(vec!["1", "500", "501", "true"]),
        units in prop::sample::select(vec!["", ", \"units\": \"percent\""]),
    ) {
        let [low, high, change] = values;
        let text = with_values(object, low, high, change);
        let text = text.replace("\"points\": 2", &format!("\"points\": {points}{units}"));
        match Mix::read(text.as_bytes()) {
            Ok(_) => prop_assert!(takes(&text), "{text}"),
            Err(it) if ONLY_THE_READER_SEES.iter().any(|only| it.what.contains(only)) => {}
            Err(mistake) => prop_assert!(!takes(&text), "{mistake}: {text}"),
        }
    }

    #[test]
    fn no_file_panics_or_gives_more_than_the_bounds(
        noise in prop::collection::vec(any::<u8>(), 0..40),
        token in prop::sample::select(vec!["", "\"", "{", "[", "\\u", "\\ud800", "\"note\":", "\n", ",", "-", "1e999"]),
        at in any::<prop::sample::Index>(),
        cut in 0_usize..60,
        text in prop::sample::select(vec![PLAIN, include_str!("../../mix.json")]),
    ) {
        let begins = at.index(text.len());
        let ends = text.len().min(begins + cut);
        let hurt = [&text.as_bytes()[..begins], token.as_bytes(), &noise, &text.as_bytes()[ends..]].concat();
        for bytes in [&hurt[..], &noise, &hurt[..begins]] {
            match Mix::read(bytes) {
                Ok(mix) => {
                    prop_assert!((1..=32).contains(&mix.classes().len()));
                    prop_assert!(mix.classes().iter().map(|it| it.points).sum::<u32>() <= 500);
                }
                Err(mistake) => {
                    let lines = 1 + bytes.iter().filter(|byte| **byte == b'\n').count();
                    prop_assert!((1..=lines).contains(&mistake.line));
                    // 60 characters of a key, each as long as an escape gets, and the longest sentence.
                    prop_assert!(mistake.what.chars().count() <= 60 * 10 + 100);
                    prop_assert!(!mistake.what.contains(char::is_control));
                }
            }
        }
    }

    #[test]
    fn neighbouring_values_of_an_analog_input_differ_by_its_cov_increment_and_stay_in_range(
        low in prop_oneof![Just(-1e9), Just(0.0), Just(999_999_000.0), -1e9..9e8_f64, -1.0..1.0_f64],
        width in prop_oneof![1.5..10.0_f64, 1.5..1e6_f64],
        share in prop_oneof![Just(0.0), Just(1.0), 0.0..1e-5_f64, 0.0..1.0_f64],
    ) {
        // From the smallest change that the reader takes for the range up to the whole range.
        let high = (low + width * (low.abs() * 1e-6).max(1e-6)).min(1e9);
        let least = (low.abs().max(high.abs()) * 1e-6).max(1e-6);
        let change = (least + share * (high - low - least)).min(high - low);
        let [low_text, high_text, change] = [low, high, change].map(|it| format!("{it:?}"));
        let text = with_values("analog-input", &low_text, &high_text, &change);
        let mix = Mix::read(text.as_bytes()).unwrap();
        let class = &mix.classes()[0];
        let last = class.places() - 1;
        prop_assert!(class.cov_increment() > 0.0);
        let value = |place| match class.value(place) {
            Value::Analog(value) => value,
            other => panic!("{other:?}"),
        };
        prop_assert!(value(0) == low as f32 && value(last) <= high as f32);
        for place in [0, last / 2, last - 1] {
            let moved = value(place + 1) - value(place);
            prop_assert!(moved >= class.cov_increment(), "{moved} at {place} of {last}");
        }
    }
}
