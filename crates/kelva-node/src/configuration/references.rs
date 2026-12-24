//! The second pass: every reference leads to something, and every id is used once.
//!
//! A reference to a point whose id was refused cannot be told from one to nothing. So while an id cannot be
//! read or is there twice, nothing is said of such references, nor of what depends on the point they mean.

use std::collections::BTreeMap;
use std::sync::Arc;

use kelva_base::id::PointId;
use kelva_faults::journal::{EventTooLong, longest_event_fits};
use kelva_runtime::rule::FaultRule;

use super::finding::{At, Findings, Problem, shown};
use super::schema::{PointRow, Rule, Things};
use super::section::Found;

/// The points by their ids.
pub(super) struct Points<'f> {
    /// What the points are in, for a person.
    called: &'static str,
    rows: BTreeMap<PointId, &'f PointRow>,
    /// Whether every point that there is, is in `rows`. One with an id that cannot be read, or that is there
    /// twice, is not.
    is_complete: bool,
}

impl<'f> Points<'f> {
    pub(super) fn get(&self, id: PointId) -> Option<&'f PointRow> {
        self.rows.get(&id).copied()
    }

    /// Refuses a reference to a point that is not there.
    fn resolve(&self, reference: &Found<PointId>, findings: &Findings) {
        if self.is_complete && !self.rows.contains_key(&reference.value) {
            findings.add(
                &reference.place,
                Problem::NoSuchPoint(self.called, reference.value),
            );
        }
    }
}

/// Checks the references, and gives the points and the rule that they lead to.
pub(super) fn check<'f>(
    file: &'f Things,
    findings: &Findings,
) -> (Points<'f>, Option<Arc<FaultRule>>) {
    let points = points(file, findings);
    let mut allowed: BTreeMap<PointId, &At> = BTreeMap::new();
    for entry in file.allow_list.iter().flatten() {
        if let Some(first) = allowed.get(&entry.value) {
            findings.add(&entry.place, Problem::Duplicate((*first).clone()));
        } else {
            allowed.insert(entry.value, &entry.place);
            points.resolve(entry, findings);
        }
    }
    let rule = file.rule.as_ref();
    for input in rule
        .and_then(|rule| rule.inputs.as_ref())
        .iter()
        .flat_map(|inputs| &inputs.value)
    {
        if let Some(point) = &input.point {
            points.resolve(point, findings);
        }
    }
    let built_in = rule.and_then(|rule| built_in(rule, longest_event_fits, findings));
    if let (Some(rule), Some(built_in)) = (rule, &built_in) {
        inputs(rule, built_in, findings);
    }
    (points, built_in)
}

fn points<'f>(file: &'f Things, findings: &Findings) -> Points<'f> {
    let device = file.device.as_ref().and_then(|device| device.id.as_ref());
    let mut rows = BTreeMap::new();
    let mut places: BTreeMap<PointId, &At> = BTreeMap::new();
    let mut is_complete = file.points.is_some();
    for row in file.points.iter().flatten() {
        if let Some(id) = &row.id {
            if let Some(first) = places.get(&id.value) {
                findings.add(&id.place, Problem::Duplicate((*first).clone()));
                rows.remove(&id.value);
                is_complete = false;
            } else {
                places.insert(id.value, &id.place);
                rows.insert(id.value, row);
            }
        } else {
            is_complete = false;
        }
        if let (Some(named), Some(device)) = (&row.device, device)
            && named.value != device.value
        {
            findings.add(&named.place, Problem::NoSuchDevice(named.value));
        }
    }
    Points {
        called: file.called,
        rows,
        is_complete,
    }
}

/// The rule that the section names, out of the library that is built in. `fits` says whether the journal takes every event of
/// it.
fn built_in(
    rule: &Rule,
    fits: impl Fn(&FaultRule) -> Result<usize, EventTooLong>,
    findings: &Findings,
) -> Option<Arc<FaultRule>> {
    let id = rule.library_id.as_ref()?;
    let refuse = |problem| {
        findings.add(&id.place, problem);
        None
    };
    let Some(bundle) = open_control_library::bundle(&id.value) else {
        return refuse(Problem::NoSuchRule(shown(&id.value)));
    };
    let loaded = match FaultRule::load(bundle) {
        Ok(loaded) => loaded,
        Err(error) => return refuse(Problem::RuleNotOffered(error)),
    };
    if let Err(error) = fits(&loaded) {
        return refuse(Problem::EventTooLong(error));
    }
    let key = loaded.identity().key;
    if let Some(named) = &rule.program_key
        && named.value != key.to_string()
    {
        findings.add(&named.place, Problem::OtherProgram(key));
    }
    Some(Arc::new(loaded))
}

/// Every input of the rule is bound, each one once, and nothing else is.
fn inputs(rule: &Rule, built_in: &FaultRule, findings: &Findings) {
    let Some(inputs) = &rule.inputs else {
        return;
    };
    let mut bound: BTreeMap<&str, &At> = BTreeMap::new();
    let mut is_complete = true;
    for row in &inputs.value {
        let Some(input) = &row.input else {
            is_complete = false;
            continue;
        };
        if !built_in.inputs().any(|name| name == input.value) {
            // It may have been meant for an input that is now without a point.
            is_complete = false;
            let names = built_in.inputs().map(str::to_owned).collect();
            findings.add(&input.place, Problem::NoSuchInput(names));
        } else if let Some(first) = bound.get(&*input.value) {
            findings.add(&input.place, Problem::Duplicate((*first).clone()));
        } else {
            bound.insert(&input.value, &input.place);
        }
    }
    for name in built_in.inputs() {
        if is_complete && !bound.contains_key(name) {
            findings.add(&inputs.place, Problem::InputNotBound(name.to_owned()));
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use super::super::finding::Place;
    use super::*;

    /// No rule of the library is too large for the journal, so another function says here that this one is.
    #[test]
    fn a_rule_whose_event_could_be_too_long_is_refused_with_its_name_its_size_and_the_cap() {
        let place = Place {
            line: 7,
            key: "rule.library_id".to_owned(),
        };
        let section = Rule {
            library_id: Some(Found {
                value: "AHU-0039".to_owned(),
                place: At::from(&place),
            }),
            program_key: None,
            equipment: None,
            inputs: None,
        };
        let sound = Findings::new();
        assert!(built_in(&section, longest_event_fits, &sound).is_some());
        assert!(sound.into_refused().is_none());

        let is_too_long = |rule: &FaultRule| {
            let (rule, longest) = (rule.id().to_owned(), 16_385);
            Err(EventTooLong { rule, longest })
        };
        let findings = Findings::new();
        assert!(built_in(&section, is_too_long, &findings).is_none());
        let refused = findings.into_refused().unwrap();
        let [finding] = &refused.findings[..] else {
            panic!("{refused}");
        };
        assert!(matches!(finding.problem, Problem::EventTooLong(_)));
        assert_eq!(finding.place, At::File(place));
        assert_eq!(
            finding.to_string(),
            "line 7, rule.library_id: this node does not run the rule: an event of the rule AHU-0039 can have 16385 bytes, \
             and an entry of the node journal takes 16384 at most"
        );
    }
}
