//! `readings`: the normal error of sensors.

use std::collections::HashSet;

use super::fields::{ANY, Field};
use crate::ErrorName::{BadValue, DuplicateId, MissingField};
use crate::units::Points;
use crate::{CaseError, Change, Equipment, Readings};

const MOST_CHANGES: usize = 256;

pub fn readings(
    field: Field<'_>,
    points: &Points,
    equipment: &[Equipment],
) -> Result<Readings, CaseError> {
    let readings = field.object()?;
    readings.has_only("changes", "seed", "")?;
    let seed = readings.maybe("seed", Field::seed)?;
    let classes: Vec<_> = equipment.iter().map(|item| item.class.as_str()).collect();
    let mut names = HashSet::new();
    let mut changes = Vec::new();
    for field in readings.need("changes")?.list(0..=MOST_CHANGES)? {
        let change = field.object()?;
        change.has_only("point unit", "noise_sd offset", "")?;
        let point = change.need("point")?;
        let name = point.point()?;
        if !names.insert(name.clone()) {
            return point.refuse(DuplicateId, "a point that this list does not have yet");
        }
        let units = points.units_of(&name, &classes);
        let units: Vec<_> = units
            .iter()
            .filter_map(|unit| unit.of_a_difference())
            .collect();
        if units.is_empty() {
            return point.refuse(BadValue, "a point that is a number");
        }
        let unit = change.need("unit")?.unit(Some(&units))?;
        if change.get("noise_sd").is_none() {
            change.need_or("offset", MissingField, "noise_sd, offset or both")?;
        }
        let offset = change.maybe("offset", |offset| offset.number(ANY))?;
        let noise_sd = change.maybe("noise_sd", |noise| noise.number(0.0..=*ANY.end()))?;
        if noise_sd.is_some() {
            readings.need_or("seed", BadValue, "a seed, because a change has noise")?;
        }
        changes.push(Change {
            point: name,
            unit,
            noise_sd,
            offset,
        });
    }
    Ok(Readings {
        line: field.at.line,
        seed,
        changes,
    })
}
