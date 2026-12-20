//! Checks an answer against a schema of the OpenAPI document: as much of JSON Schema as the document uses, and
//! a failure for any more.

use serde_json::{Map, Value};

/// What is wrong with `value`, with where it is. `None` when nothing is.
///
/// It is stricter than the standard: a property that the schema does not name is wrong.
pub fn wrong(value: &Value, schema: &Value, document: &Value) -> Option<String> {
    let schema = schema.as_object().expect("a schema is an object");
    if let Some(reference) = schema.get("$ref") {
        let place = reference.as_str().unwrap().strip_prefix('#').unwrap();
        let referred = document.pointer(place);
        let referred = referred.unwrap_or_else(|| panic!("the document has no {place}"));
        return wrong(value, referred, document);
    }
    schema
        .iter()
        .find_map(|(keyword, says)| breaks(value, keyword, says, schema, document))
}

fn breaks(
    value: &Value,
    keyword: &str,
    says: &Value,
    schema: &Map<String, Value>,
    document: &Value,
) -> Option<String> {
    let unless = |is_right: bool| (!is_right).then(|| format!("{value} breaks {keyword} {says}"));
    match keyword {
        "type" => {
            let is_one = |name: &Value| is_a(value, name.as_str().unwrap());
            unless(
                says.as_array()
                    .map_or_else(|| is_one(says), |names| names.iter().any(is_one)),
            )
        }
        "const" => unless(value == says),
        "enum" => unless(says.as_array().unwrap().contains(value)),
        "minimum" => unless(value.as_f64().is_none_or(|it| it >= says.as_f64().unwrap())),
        "maximum" => unless(value.as_f64().is_none_or(|it| it <= says.as_f64().unwrap())),
        "required" => {
            let mut names = says.as_array().unwrap().iter();
            let missing = names.find(|name| value.get(name.as_str().unwrap()).is_none());
            missing.map(|name| format!("{name} is missing in {value}"))
        }
        "properties" => {
            let known = says.as_object().unwrap();
            value.as_object()?.iter().find_map(|(name, value)| {
                let Some(schema) = known.get(name) else {
                    return Some(format!("{name} is not in the schema"));
                };
                wrong(value, schema, document).map(|wrong| format!("{name}: {wrong}"))
            })
        }
        "items" => value
            .as_array()?
            .iter()
            .find_map(|item| wrong(item, says, document)),
        "oneOf" | "anyOf" => {
            let cases = says.as_array().unwrap().iter();
            let wrongs: Vec<_> = cases.map(|case| wrong(value, case, document)).collect();
            let right = wrongs.iter().filter(|wrong| wrong.is_none()).count();
            let is_right = right == 1 || (keyword == "anyOf" && right > 0);
            (!is_right).then(|| format!("{right} cases of {keyword} fit: {wrongs:?}"))
        }
        "format" => match says.as_str().unwrap() {
            "date-time" => {
                let time = value.as_str().map(str::parse::<jiff::Timestamp>);
                let is_utc = value.as_str().is_none_or(|time| time.ends_with('Z'));
                unless(is_utc && time.is_none_or(|time| time.is_ok()))
            }
            "uint64" | "uint" => unless(!value.is_number() || value.is_u64()),
            "uint16" => unless(!value.is_number() || value.as_u64().is_some_and(|it| it <= 65_535)),
            "uint8" => unless(!value.is_number() || value.as_u64().is_some_and(|it| it <= 255)),
            "double" => None,
            other => panic!("unknown format {other}"),
        },
        // A name that is not there is wrong in any case.
        "additionalProperties" => {
            assert_eq!(says, &Value::Bool(false));
            None
        }
        "description" | "title" | "default" => None,
        other => panic!("unknown keyword {other} in {schema:?}"),
    }
}

fn is_a(value: &Value, name: &str) -> bool {
    match name {
        "null" => value.is_null(),
        "boolean" => value.is_boolean(),
        "integer" => value.is_u64() || value.is_i64(),
        "number" => value.is_number(),
        "string" => value.is_string(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        other => panic!("unknown type {other}"),
    }
}

#[test]
fn the_check_finds_what_is_wrong() {
    let document = serde_json::json!({"a": {
        "type": "object",
        "properties": {
            "kind": {"type": "string", "const": "x"},
            "age": {"type": ["integer", "null"], "format": "uint64", "minimum": 0},
            "at": {"type": "string", "format": "date-time"},
        },
        "required": ["kind"],
    }});
    let schema = serde_json::json!({"$ref": "#/a"});
    let wrong = |text: &str| wrong(&serde_json::from_str(text).unwrap(), &schema, &document);
    assert_eq!(wrong(r#"{"kind": "x", "age": null}"#), None);
    assert_eq!(
        wrong(r#"{"kind": "x", "at": "2026-01-01T00:00:00Z"}"#),
        None
    );
    for text in [
        r#"{"kind": "y"}"#,
        r#"{"age": 1}"#,
        r#"{"kind": "x", "age": -1}"#,
        r#"{"kind": "x", "age": "1"}"#,
        r#"{"kind": "x", "other": 1}"#,
        r#"{"kind": "x", "at": "yesterday"}"#,
        r#"{"kind": "x", "at": "2026-01-01T00:00:00+01:00"}"#,
        "[]",
    ] {
        assert!(wrong(text).is_some(), "{text}");
    }
}
