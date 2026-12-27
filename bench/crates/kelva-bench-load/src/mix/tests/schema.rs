//! Whether `mix.schema.json` takes a file: as much of JSON Schema as it uses, and a failure for any more.

use serde_json::Value;

/// Whether the schema takes the file `text`. A text that is not JSON is taken by none.
pub fn takes(text: &str) -> bool {
    let schema = serde_json::from_str(include_str!("../../../mix.schema.json")).unwrap();
    serde_json::from_str(text).is_ok_and(|file| fits(&file, &schema, &schema))
}

fn fits(value: &Value, schema: &Value, root: &Value) -> bool {
    // `false` stands for a key that must not be there.
    if schema == &Value::Bool(false) {
        return false;
    }
    let keywords = schema.as_object().unwrap();
    keywords.iter().all(|(keyword, says)| {
        let bound = || says.as_f64().unwrap();
        let length = |text: &str| text.chars().count() as f64;
        let list = || says.as_array().unwrap();
        // As the standard has it, a keyword says nothing about a value of another type.
        match keyword.as_str() {
            "$ref" => {
                let place = says.as_str().unwrap().strip_prefix('#').unwrap();
                fits(value, root.pointer(place).unwrap(), root)
            }
            "type" => match says.as_str().unwrap() {
                "object" => value.is_object(),
                "array" => value.is_array(),
                "string" => value.is_string(),
                "number" => value.is_number(),
                "integer" => value.as_f64().is_some_and(|it| it.fract() == 0.0),
                other => panic!("unknown type {other}"),
            },
            "const" => is_same(value, says),
            "enum" => list().iter().any(|one| is_same(value, one)),
            "minimum" => value.as_f64().is_none_or(|it| it >= bound()),
            "maximum" => value.as_f64().is_none_or(|it| it <= bound()),
            "maxLength" => value.as_str().is_none_or(|it| length(it) <= bound()),
            "minItems" => value.as_array().is_none_or(|it| it.len() as f64 >= bound()),
            "maxItems" => value.as_array().is_none_or(|it| it.len() as f64 <= bound()),
            "pattern" => {
                assert_eq!(says, "^[a-z][a-z0-9-]*$", "the check knows no other one");
                let is_plain = |it| matches!(it, b'a'..=b'z' | b'0'..=b'9' | b'-');
                value.as_str().is_none_or(|it| {
                    it.starts_with(|first: char| first.is_ascii_lowercase())
                        && it.bytes().all(is_plain)
                })
            }
            "items" => value
                .as_array()
                .is_none_or(|all| all.iter().all(|one| fits(one, says, root))),
            "properties" => value.as_object().is_none_or(|fields| {
                let known = says.as_object().unwrap().iter();
                let mut there = known.filter_map(|(key, says)| Some((fields.get(key)?, says)));
                there.all(|(field, says)| fits(field, says, root))
            }),
            "required" => {
                let mut keys = list().iter().map(|key| key.as_str().unwrap());
                !value.is_object() || keys.all(|key| value.get(key).is_some())
            }
            "additionalProperties" => {
                assert_eq!(says, &Value::Bool(false));
                let is_known = |key: &String| schema["properties"].get(key).is_some();
                value.as_object().is_none_or(|it| it.keys().all(is_known))
            }
            "allOf" => list().iter().all(|one| fits(value, one, root)),
            "if" => !fits(value, says, root) || fits(value, &schema["then"], root),
            "then" | "$schema" | "$defs" | "title" | "description" => true,
            other => panic!("unknown keyword {other}"),
        }
    })
}

/// JSON Schema compares numbers by what they are: `1.0` is 1.
fn is_same(one: &Value, other: &Value) -> bool {
    one == other || one.is_number() && one.as_f64() == other.as_f64()
}
