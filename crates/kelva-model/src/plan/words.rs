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

use kelva_base::settings::SITE_TIME_ZONE;
use serde_json::Value;

use super::compared::{Compared, compared};
use super::{PlannedField, PlannedRow, record_of};
use crate::record::{FAULT_RULE, Field, RULE_INPUT, Record, SETTING};
use crate::value::{KeyType, LONGEST_TEXT, ValueType};

/// The most rows that have a line of their own. The system journal of a site box takes so many lines in 10 s.
const MOST_LINES: usize = 100;

/// The most bytes that a line shows of one side of a field, and then it says how many it leaves out.
///
/// Of two values that are shown [in part](super::compared), at most 100 characters stand before the first difference, so the
/// line always has that. Before the difference of two shorter ones there can be 200. When those take more bytes than this,
/// as 160 marks of direction do that are all spelled out, the line does not have the difference itself. A list can be longer
/// too.
const LONGEST_SIDE: usize = 1_200;

/// The [texts](ValueType::Text) that a line shows. Any other one can name a person, and so can one that is declared
/// tomorrow.
const TOLD: [(&str, &str); 2] = [(FAULT_RULE.name, "program_key"), (RULE_INPUT.name, "input")];

/// The one setting of which a line shows the value. Any other one has only changed: it can be whom to call, and nobody has
/// to think of this list when a setting is declared.
const TIME_ZONE: &str = SITE_TIME_ZONE.key();

/// What becomes of these rows, which are in the order of their records and keys. There is no line when there is no row. When
/// they are the first revision of the site, that is one line, which counts them.
pub(crate) fn in_words(declared: &[Record], is_first: bool, rows: &[PlannedRow]) -> Vec<String> {
    if is_first && !rows.is_empty() {
        let rows = counted(declared, rows.iter());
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
            counted(declared, rest.iter().copied())
        ));
    }
    lines
}

/// The place of the strongest class of the change. The order of [`ChangeClass::ALL`](crate::record::ChangeClass::ALL) is
/// from what changes least to what decides how people reach the node.
fn strongest(row: &PlannedRow) -> Option<u8> {
    row.classes.iter().map(|class| class as u8).max()
}

/// How many of the rows each record has. The name of one that nobody has declared is not told, because anybody can have
/// written it.
fn counted<'a>(declared: &[Record], rows: impl Iterator<Item = &'a PlannedRow>) -> String {
    let mut counts = BTreeMap::new();
    for row in rows {
        let record = record_of(declared, &row.row).map(|record| record.name);
        let record = record.unwrap_or("records that nobody has declared");
        *counts.entry(record).or_insert(0_usize) += 1;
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
            Ok((field, _)) => says.push(field_in_words(record, key, field, &it)),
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

fn field_in_words(record: &Record, key: &str, field: &Field, it: &PlannedField<'_>) -> String {
    let mut values = [it.before, it.after].into_iter().flatten();
    if !values.all(|value| is_told(record, key, field, value)) {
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

/// Whether a line shows this value, which stands in `field` of the row with this key.
fn is_told(record: &Record, key: &str, field: &Field, value: &Value) -> bool {
    match field.value {
        ValueType::Text if record.name == SETTING.name => key == TIME_ZONE,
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
