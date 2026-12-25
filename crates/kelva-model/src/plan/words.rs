//! What changes, as lines for the log and for whoever only looks.
//!
//! Unlike [a plan as text](super::shown), nothing here can name a person. So of a name and of a reason a line says only that
//! it changed, a row that is new or removed is its record and its key, and nothing is told of which nobody knows what it is:
//! a field that is not declared, a value that its field cannot have, a key that is no id and no code.
//!
//! There is one line for each row, those with the strongest class first, and no more than [`MOST_LINES`]. The rest is counted.
//! Whoever wants to see all of it reads the site revision.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use serde_json::Value;

use super::compared::{Compared, compared};
use super::{PlannedField, PlannedRow, record_of};
use crate::record::{FAULT_RULE, Field, RULE_INPUT, Record, SETTING};
use crate::value::{KeyType, LONGEST_TEXT, ValueType};

/// The most rows that have a line of their own. The system journal of a site box takes so many lines in 10 s.
const MOST_LINES: usize = 100;

/// The most bytes that a line shows of one side of a field. Two values of which one is shown in part only are shown from
/// [around their first difference](super::compared) on, and that is always within this. Only a list can be longer.
const LONGEST_SIDE: usize = 1_200;

/// The [texts](ValueType::Text) that a line shows. Any other one can name a person, and so can one that is declared
/// tomorrow.
const TOLD: [(&str, &str); 3] = [
    (FAULT_RULE.name, "program_key"),
    (RULE_INPUT.name, "input"),
    (SETTING.name, "value"),
];

/// What becomes of these rows, which are in the order of their records and keys. There is no line when there is no row. When
/// they are the first revision of the site, that is one line, which counts them.
pub(crate) fn in_words(declared: &[Record], is_first: bool, rows: &[PlannedRow]) -> Vec<String> {
    if is_first && !rows.is_empty() {
        let rows = counted(rows.iter());
        return vec![format!("the first site revision, with {rows}")];
    }
    let mut rows: Vec<_> = rows.iter().collect();
    // Rows of the same class stay in their order.
    rows.sort_by_key(|row| Reverse(strongest(row)));
    let (told, rest) = rows.split_at(rows.len().min(MOST_LINES));
    let mut lines: Vec<_> = told.iter().map(|row| line(declared, row)).collect();
    if !rest.is_empty() {
        lines.push(format!(
            "and {} more: {}",
            rest.len(),
            counted(rest.iter().copied())
        ));
    }
    lines
}

/// The place of the strongest class of the change. The order of [`ChangeClass::ALL`](crate::record::ChangeClass::ALL) is
/// from what changes least to what decides how people reach the node.
fn strongest(row: &PlannedRow) -> Option<u8> {
    row.classes.iter().map(|class| class as u8).max()
}

/// How many of the rows each record has.
fn counted<'a>(rows: impl Iterator<Item = &'a PlannedRow>) -> String {
    let mut counts = BTreeMap::new();
    for row in rows {
        *counts.entry(&*row.row.record).or_insert(0_usize) += 1;
    }
    let counts = counts
        .iter()
        .map(|(record, count)| format!("{count} of {record}"));
    counts.collect::<Vec<_>>().join(", ")
}

fn line(declared: &[Record], row: &PlannedRow) -> String {
    let Some(record) = record_of(declared, &row.row) else {
        return "a row of a record that nobody has declared".to_owned();
    };
    let becomes = match (&row.before, &row.after) {
        (None, _) => "new",
        (_, None) => "removed",
        _ => "changed",
    };
    let key = &row.row.key;
    let is_told = match record.key {
        KeyType::Name => is_code(key),
        id => id.of(key).is_ok(),
    };
    let mut line = format!("{becomes} {}", record.name);
    if is_told {
        line += &format!(" \"{key}\"");
    } else {
        line += " with a key that is no id or code";
    }
    if row.before.is_none() || row.after.is_none() {
        return line;
    }
    let (mut says, mut not_known) = (Vec::new(), 0);
    for it in row.fields().filter(|it| it.before != it.after) {
        match record.configured(it.name) {
            Ok((field, _)) => says.push(field_in_words(record, field, &it)),
            Err(_) => not_known += 1,
        }
    }
    match not_known {
        0 => {}
        1 => says.push("1 field that nobody has declared".to_owned()),
        count => says.push(format!("{count} fields that nobody has declared")),
    }
    format!("{line}: {}", says.join("; "))
}

fn field_in_words(record: &Record, field: &Field, it: &PlannedField<'_>) -> String {
    let mut values = [it.before, it.after].into_iter().flatten();
    if !values.all(|value| is_told(record, field, value)) {
        return format!("{} changed", field.name);
    }
    let Compared {
        left,
        right,
        change,
    } = compared(it.before, it.after);
    let [left, right, change] = [left, right, change].map(|side| cut(&side));
    format!("{} {left} -> {right}{change}", field.name)
}

/// Whether a line shows this value, which stands in `field`.
fn is_told(record: &Record, field: &Field, value: &Value) -> bool {
    match field.value {
        ValueType::Text => TOLD.contains(&(record.name, field.name)),
        ValueType::KeyOf(_) => value.as_str().is_some_and(is_code),
        other => other.of(value).is_ok(),
    }
}

/// Whether a name is a code of the library or of a register, as `AHU-0039/supply_fan` is, and nothing that somebody has
/// written in words.
fn is_code(name: &str) -> bool {
    let is_inside = |byte: u8| byte.is_ascii_alphanumeric() || b"._-/".contains(&byte);
    (1..=LONGEST_TEXT).contains(&name.len()) && name.bytes().all(is_inside)
}

fn cut(side: &str) -> String {
    let start = &side[..side.floor_char_boundary(LONGEST_SIDE)];
    match side.len() - start.len() {
        0 => side.to_owned(),
        left_out => format!("{start}... ({left_out} bytes left out)"),
    }
}
