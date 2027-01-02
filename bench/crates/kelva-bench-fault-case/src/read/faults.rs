//! `faults`: what goes wrong, with what, by how much and when.

use std::collections::HashSet;

use super::equipment::listed;
use super::fields::{Field, LONGEST_NAME, LONGEST_TEXT, MOST_ITEMS, Object};
use super::words;
use crate::ErrorName::OverlappingFaults;
use crate::ErrorName::{BadValue, DuplicateId, MissingField, NoPlaceToAct, NotAllowed};
use crate::units::Points;
use crate::{ActsOn, CaseError, Equipment, Fault, Form, Kind, Part, Quantity, SeenBy, Unit};

const ACTS_ON: [(&str, ActsOn); 5] = [
    ("actuator", ActsOn::Actuator),
    ("sensor", ActsOn::Sensor),
    ("component", ActsOn::Component),
    ("control", ActsOn::Control),
    ("supply", ActsOn::Supply),
];
const FORMS: [(&str, Form); 2] = [
    ("no_answer", Form::NoAnswer),
    ("fault_flag", Form::FaultFlag),
];
const SEERS: [(&str, SeenBy); 2] = [
    ("controller", SeenBy::Controller),
    ("recorder", SeenBy::Recorder),
];

/// What the faults of a case are held against.
pub struct Setting<'s> {
    pub points: &'s Points,
    pub equipment: &'s [Equipment],
    pub is_simulated: bool,
    pub duration_s: i64,
}

impl Setting<'_> {
    pub fn faults(&self, field: Field<'_>) -> Result<Vec<Fault>, CaseError> {
        let mut ids = HashSet::new();
        let mut faults: Vec<Fault> = Vec::new();
        for field in field.list(0..=MOST_ITEMS)? {
            let fault = self.fault(field, &mut ids)?;
            if faults.iter().any(|earlier| self.overlap(earlier, &fault)) {
                return field.refuse(
                    OverlappingFaults,
                    "one fault at a time on a part of an item",
                );
            }
            faults.push(fault);
        }
        Ok(faults)
    }

    /// Whether two faults act on one part at the same time. A dropout of all points acts on each sensor of its item.
    fn overlap(&self, one: &Fault, other: &Fault) -> bool {
        let is_sensor = |fault: &Fault| fault.kind.acts_on() == ActsOn::Sensor;
        let is_on_all = one.part == Part::AllPoints || other.part == Part::AllPoints;
        let end = |fault: &Fault| fault.during.to_s.unwrap_or(self.duration_s);
        one.equipment == other.equipment
            && (one.part == other.part || is_on_all && is_sensor(one) && is_sensor(other))
            && one.during.from_s < end(other)
            && other.during.from_s < end(one)
    }

    fn fault(&self, field: Field<'_>, ids: &mut HashSet<String>) -> Result<Fault, CaseError> {
        let fault = field.object()?;
        let needed = "id equipment part acts_on kind from_s to_s";
        fault.has_only(needed, "size stated_as seen_by form seed", "")?;
        let id = fault.need("id")?.new_id(ids)?;
        let item = listed(fault.need("equipment")?, self.equipment)?;
        let acts_on = fault.need("acts_on")?.choice(&ACTS_ON)?;
        let kind = fault.need("kind")?.choice(Kind::ALL)?;
        if kind.acts_on() != acts_on {
            return fault
                .need("kind")?
                .refuse(NoPlaceToAct, "a kind for what it acts on");
        }
        let part = part(fault.need("part")?, kind)?;
        let (size, stated_as) = self.size(&fault, kind, &part, item)?;
        let seen_by = self.seen_by(&fault, acts_on)?;
        for (key, its_kind) in [("form", Kind::Dropout), ("seed", Kind::Noise)] {
            if let Some(field) = fault.get(key).filter(|_| kind != its_kind) {
                return field.refuse(NotAllowed, "no such field for this kind");
            }
        }
        if kind == Kind::Dropout {
            fault.need_or("form", BadValue, "no_answer or fault_flag, for a dropout")?;
        }
        if kind == Kind::Noise {
            fault.need_or("seed", BadValue, "a seed, for noise")?;
        }
        Ok(Fault {
            line: field.at.line,
            id,
            equipment: item.id.clone(),
            part,
            kind,
            size,
            stated_as,
            seen_by,
            form: fault.maybe("form", |form| form.choice(&FORMS))?,
            seed: fault.maybe("seed", Field::seed)?,
            during: fault.interval(0, self.duration_s)?,
        })
    }

    /// The size, and the words of the dataset.
    fn size(
        &self,
        fault: &Object<'_>,
        kind: Kind,
        part: &Part,
        item: &Equipment,
    ) -> Result<(Option<Quantity>, Option<String>), CaseError> {
        let size = kind.size();
        if let (None, Some(field)) = (&size, fault.get("size")) {
            return field.refuse(NotAllowed, "no size, because this kind has none");
        }
        let stated_as = fault.maybe("stated_as", |field| match self.is_simulated {
            true => field.refuse(NotAllowed, "stated_as only in a recorded case"),
            false => field.text(LONGEST_TEXT),
        })?;
        let Some((unit, range)) = size else {
            return Ok((None, stated_as));
        };
        // Only a point has a unit, which also says whether it is a state or a number. A Brick class has none, and the unit
        // of a size on one is always the same.
        let units = match (kind.acts_on(), part) {
            (ActsOn::Sensor | ActsOn::Control, Part::Named(point)) => {
                self.points.units_of(point, &[&item.class])
            }
            _ => Vec::new(),
        };
        let is_state = units.contains(&Unit::BOOL);
        let units = unit.on(&units);
        if units.is_empty() || kind == Kind::WrongState && !is_state {
            let expected = "a state for wrong_state, and a number for every other kind";
            return fault.need("part")?.refuse(NoPlaceToAct, expected);
        }
        if stated_as.is_none() {
            let expected = "a size, or stated_as in a recorded case";
            fault.need_or("size", MissingField, expected)?;
        }
        let size = fault.maybe("size", |size| size.object()?.quantity(Some(&units), range))?;
        Ok((size, stated_as))
    }

    fn seen_by(&self, fault: &Object<'_>, acts_on: ActsOn) -> Result<Option<SeenBy>, CaseError> {
        let is_sensor = acts_on == ActsOn::Sensor;
        if is_sensor && self.is_simulated {
            let expected = "who reads the wrong value: controller, recorder or both";
            fault.need_or("seen_by", NoPlaceToAct, expected)?;
        }
        let Some(field) = fault.get("seen_by") else {
            return Ok(None);
        };
        if !is_sensor {
            return field.refuse(NotAllowed, "seen_by only for a sensor");
        }
        let mut seen_by = None;
        for field in field.list(1..=2)? {
            let who = field.choice(&SEERS)?;
            if seen_by == Some(who) {
                return field.refuse(DuplicateId, "each of the two once");
            }
            seen_by = Some(seen_by.map_or(who, |_| SeenBy::Both));
        }
        Ok(seen_by)
    }
}

fn part(field: Field<'_>, kind: Kind) -> Result<Part, CaseError> {
    if field.raw_text() == Some("all_points") {
        return match kind {
            Kind::Dropout => Ok(Part::AllPoints),
            _ => field.refuse(
                NoPlaceToAct,
                "one part, because only a dropout has all_points",
            ),
        };
    }
    let name = match kind.acts_on() {
        ActsOn::Sensor | ActsOn::Control => field.point(),
        ActsOn::Actuator | ActsOn::Component | ActsOn::Supply => {
            let what = "the name of a Brick class without its prefix";
            field.formed(LONGEST_NAME, words::is_class, what)
        }
    };
    name.map(Part::Named)
}
