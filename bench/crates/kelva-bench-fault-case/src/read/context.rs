//! `context` and `offered_fix`, which are passed on.

use std::collections::HashSet;

use super::equipment::listed;
use super::fields::{ANY, FARTHEST_S, Field, LONGEST_NAME};
use super::words;
use crate::ErrorName::{BadInterval, NamesAPerson, UnknownUnit};
use crate::{CaseError, ContextKind, ContextLine, Equipment, OfferedFix, Period, Unit};

const MOST_LINES: usize = 1_000;
/// The longest sentence, in characters.
const LONGEST_SENTENCE: usize = 500;

/// What a line of some kind has beside `id`, `kind`, `known_from_s` and `replaces`.
const OF_SOME_KIND: &str = "says area from_s to_s by occupied";

const KINDS: [(&str, ContextKind); 6] = [
    ("note", ContextKind::Note),
    ("schedule", ContextKind::Schedule),
    ("booking", ContextKind::Booking),
    ("calendar_exception", ContextKind::CalendarException),
    ("hold", ContextKind::Hold),
    ("override", ContextKind::Override),
];

pub fn lines(field: Field<'_>) -> Result<Vec<ContextLine>, CaseError> {
    let mut ids = HashSet::new();
    let items = field.list(0..=MOST_LINES)?;
    let lines: Result<Vec<_>, _> = items.map(|item| line(item, &mut ids)).collect();
    let mut lines = lines?;
    // The format's reader looks at these when it has every line, because one names another.
    for (line, item) in lines.iter_mut().zip(field.list(0..=MOST_LINES)?) {
        line.replaces = item.object()?.maybe("replaces", Field::id)?;
    }
    Ok(lines)
}

/// A line, but for what it replaces.
fn line(field: Field<'_>, ids: &mut HashSet<String>) -> Result<ContextLine, CaseError> {
    let line = field.object()?;
    let every = format!("known_from_s replaces {OF_SOME_KIND}");
    line.has_only("id kind", &every, "")?;
    let kind = line.need("kind")?.choice(&KINDS)?;
    let (needed, optional) = match kind {
        ContextKind::Note => ("says", "by"),
        ContextKind::Schedule | ContextKind::Booking => ("area from_s to_s by", "says"),
        ContextKind::CalendarException => ("area from_s to_s by occupied", "says"),
        ContextKind::Hold | ContextKind::Override => ("area from_s to_s by", "says occupied"),
    };
    let needed = format!("id kind known_from_s {needed}");
    line.has_only(&needed, &format!("replaces {optional}"), OF_SOME_KIND)?;
    Ok(ContextLine {
        id: line.need("id")?.new_id(ids)?,
        kind,
        known_from_s: line.need("known_from_s")?.seconds_or_null()?,
        says: line.maybe("says", |says| says.text(LONGEST_SENTENCE))?,
        by: line.maybe("by", role)?,
        period: line.maybe("area", |area| {
            Ok(Period {
                area: area.text(LONGEST_NAME)?,
                during: line.interval(-FARTHEST_S, FARTHEST_S)?,
            })
        })?,
        occupied: line.maybe("occupied", Field::flag)?,
        replaces: None,
    })
}

fn role(field: Field<'_>) -> Result<String, CaseError> {
    let what = format!(
        "a role: {}, person-<n> or reviewer-<n>",
        words::ROLES.join(", ")
    );
    let role = field.formed(LONGEST_NAME, words::is_role, &what);
    role.or_else(|error| field.refuse(NamesAPerson, error.expected))
}

pub fn offered_fix(
    field: Field<'_>,
    equipment: &[Equipment],
    duration_s: i64,
) -> Result<OfferedFix, CaseError> {
    let fix = field.object()?;
    fix.has_only("equipment point to offered_from_s until_s", "ends_s", "")?;
    let item = listed(fix.need("equipment")?, equipment)?;
    let point = fix.need("point")?.point()?;
    let to = fix.need("to")?.object()?;
    to.has_only("value unit", "", "")?;
    // The library's reader says which unit it has to be. Here it only has to be a word that can be one.
    let unit = to.need("unit")?;
    let word = unit.text(LONGEST_NAME);
    let word = word.or_else(|error| unit.refuse(UnknownUnit, error.expected))?;
    let value = to.need("value")?.amount(word == Unit::BOOL.as_str(), ANY)?;
    let offered = fix.need("offered_from_s")?;
    let offered_from_s = offered.seconds()?;
    if !(0..duration_s).contains(&offered_from_s) {
        return offered.refuse(BadInterval, format!("a time from 0, below {duration_s}"));
    }
    let later = |field: Field<'_>| match field.seconds()? {
        time if time > offered_from_s => Ok(time),
        _ => field.refuse(BadInterval, "a time after offered_from_s"),
    };
    Ok(OfferedFix {
        equipment: item.id.clone(),
        point,
        value,
        unit: word,
        offered_from_s,
        until_s: later(fix.need("until_s")?)?,
        ends_s: fix.maybe("ends_s", later)?,
    })
}
