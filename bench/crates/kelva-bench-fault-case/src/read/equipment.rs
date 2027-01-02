//! `equipment`, with the design values of each item.

use std::collections::HashSet;

use super::fields::{ANY, Field, LONGEST_NAME, MOST_ITEMS, Object};
use super::words;
use crate::ErrorName::{BadValue, NoPlaceToAct, TooMany};
use crate::{CaseError, Equipment, Fact, Unit};

pub fn equipment(field: Field<'_>) -> Result<Vec<Equipment>, CaseError> {
    let mut ids = HashSet::new();
    let items = field.list(1..=MOST_ITEMS)?;
    items.map(|item| one(item, &mut ids)).collect()
}

fn one(field: Field<'_>, ids: &mut HashSet<String>) -> Result<Equipment, CaseError> {
    let item = field.object()?;
    item.has_only("id class", "serves facts", "")?;
    let id = item.need("id")?.new_id(ids)?;
    let what = "brick: or oco: and the name of a class";
    let class = item.need("class")?;
    let class = class.formed(LONGEST_NAME, words::is_equipment_class, what)?;
    let serves = item.maybe("serves", |field| {
        let areas = field.list(0..=MOST_ITEMS)?;
        areas.map(|area| area.text(LONGEST_NAME)).collect()
    })?;
    Ok(Equipment {
        line: field.at.line,
        id,
        class,
        serves: serves.unwrap_or_default(),
        facts: item.maybe("facts", facts)?.unwrap_or_default(),
    })
}

/// The item of the case that `field` names as the place of a fault or a fix.
pub fn listed<'e>(field: Field<'_>, items: &'e [Equipment]) -> Result<&'e Equipment, CaseError> {
    let id = field.raw_text();
    match items.iter().find(|item| Some(item.id.as_str()) == id) {
        Some(item) => Ok(item),
        None => field.refuse(NoPlaceToAct, "the id of an item that the case lists"),
    }
}

fn facts(field: Field<'_>) -> Result<Vec<(String, Fact)>, CaseError> {
    let facts = field.object()?;
    if facts.fields().len() > MOST_ITEMS {
        return field.refuse(TooMany, format!("at most {MOST_ITEMS} facts"));
    }
    let one = |(name, field): (&str, Field<'_>)| match words::is_fact_name(name) {
        true => Ok((name.to_owned(), fact(&field.object()?)?)),
        false => field.refuse(BadValue, "lower-case words with single underscores"),
    };
    facts.fields().map(one).collect()
}

/// The format has no word for the form of a fact: its fields say it.
fn fact(fact: &Object<'_>) -> Result<Fact, CaseError> {
    if fact.get("point").is_some() {
        fact.has_only("point", "", "by by_unit table value unit")?;
        return fact.need("point")?.point().map(Fact::Point);
    }
    let of_a_table = ["by", "by_unit", "table"];
    if of_a_table.iter().all(|key| fact.get(key).is_none()) {
        return fact.quantity(None, ANY).map(Fact::Value);
    }
    fact.has_only("by by_unit table unit", "", "value")?;
    let by = fact.need("by")?.point()?;
    let by_unit = unit_of_a_number(fact.need("by_unit")?)?;
    let unit = unit_of_a_number(fact.need("unit")?)?;
    let mut rows: Vec<[f64; 2]> = Vec::new();
    for row in fact.need("table")?.list(2..=MOST_ITEMS)? {
        // A reading is above the one before. A value is only a number.
        let before = rows
            .last()
            .map_or(f64::NEG_INFINITY, |[reading, _]| *reading);
        let mut pair = [before, f64::NEG_INFINITY];
        for (number, field) in pair.iter_mut().zip(row.list(2..=2)?) {
            let below = *number;
            *number = field.number(ANY)?;
            if *number <= below {
                return field.refuse(BadValue, "a reading above the one before");
            }
        }
        rows.push(pair);
    }
    Ok(Fact::Table {
        by,
        by_unit,
        rows,
        unit,
    })
}

fn unit_of_a_number(field: Field<'_>) -> Result<Unit, CaseError> {
    match field.unit(None)? {
        Unit::BOOL => field.refuse(BadValue, "the unit of a number"),
        unit => Ok(unit),
    }
}
