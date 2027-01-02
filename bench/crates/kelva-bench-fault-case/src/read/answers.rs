//! What a case must not say, because it gives the answer away: the id of a fault rule, and what a label file holds.

use kelva_base::strict_json::{Entry, Object, Value};

use super::fields::{At, LONGEST_NAME, Step};
use crate::CaseError;
use crate::ErrorName::{LabelInCase, NamesARule, UnknownField};

/// The keys that the format has in label files alone.
const LABEL_KEYS: [&str; 5] = ["fault", "state", "basis", "symptom", "judgements"];

/// What the id of a fault rule begins with.
const RULE_FAMILIES: [&str; 14] = [
    "AHU", "CHW", "ERV", "FCU", "FPB", "HP", "HW", "HX", "PMP", "RTU", "SYS", "TOWER", "VAV", "VFD",
];

/// What can stand between the family and the number of a rule: a space, an underscore, and any hyphen, dash or minus.
fn is_mark(ch: char) -> bool {
    matches!(
        ch,
        ' ' | '_' | '-' | '\u{2010}'
            ..='\u{2015}' | '\u{2043}' | '\u{2212}' | '\u{FE58}' | '\u{FE63}' | '\u{FF0D}'
    )
}

/// Whether the id of a fault rule is in `text`, such as `AHU-0021`. In small letters only a number that begins with 0
/// counts, because `vav-2101` is the name of a unit.
pub fn names_a_rule(text: &str) -> bool {
    text.char_indices().any(|(at, mark)| {
        if !is_mark(mark) {
            return false;
        }
        let (before, behind) = (&text[..at], &text[at + mark.len_utf8()..]);
        let digits = behind.bytes().take_while(u8::is_ascii_digit).count();
        digits == 4 && ends_with_a_family(before, behind.starts_with('0'))
    })
}

/// Whether `text` ends with a family that is a word of its own, in capital letters or, with `any_case`, in any.
fn ends_with_a_family(text: &str, any_case: bool) -> bool {
    RULE_FAMILIES.iter().any(|family| {
        let mut before = text.chars().rev();
        let is_there = family.chars().rev().all(|letter| {
            let is_letter = |ch: char| ch == letter || any_case && ch.to_uppercase().eq([letter]);
            before.next().is_some_and(is_letter)
        });
        is_there && !before.next().is_some_and(|ch| ch.is_ascii_alphanumeric())
    })
}

/// Refuses a key that is too long, a key of a label file, and the id of a fault rule in a key or a text, at any depth of
/// `object`.
///
/// The keys of an object are measured before anything in it is looked at. So no pointer has a long one, and the error for
/// it has the pointer of the object and the line of the key.
pub fn none_in(at: At<'_>, object: &Object<'_>) -> Result<(), CaseError> {
    let is_long = |entry: &&Entry<'_>| entry.key.chars().count() > LONGEST_NAME;
    if let Some(Entry { line, .. }) = object.entries.iter().find(is_long) {
        let expected = format!("field names of at most {LONGEST_NAME} characters");
        let error = at.error(UnknownField, expected);
        return Err(CaseError {
            line: *line,
            ..error
        });
    }
    for Entry { line, key, value } in &object.entries {
        let at = at.step(Step::Key(key), *line);
        if LABEL_KEYS.contains(&key.as_str()) {
            return Err(at.error(LabelInCase, "no answer, which belongs to the labels"));
        }
        not_named(at, key)?;
        none_in_value(at, &value.value)?;
    }
    Ok(())
}

fn none_in_value(at: At<'_>, value: &Value<'_>) -> Result<(), CaseError> {
    match value {
        Value::Object(object) => none_in(at, object),
        Value::List(items) => items.iter().enumerate().try_for_each(|(place, item)| {
            none_in_value(at.step(Step::Item(place), item.line), &item.value)
        }),
        Value::Text(text) => not_named(at, text),
        Value::Null | Value::Boolean(_) | Value::Number(_) => Ok(()),
    }
}

fn not_named(at: At<'_>, text: &str) -> Result<(), CaseError> {
    match names_a_rule(text) {
        true => Err(at.error(NamesARule, "no id of a rule, because a case names faults")),
        false => Ok(()),
    }
}
