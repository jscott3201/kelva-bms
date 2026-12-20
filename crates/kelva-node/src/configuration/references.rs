//! The second pass: every reference leads to something, and every id is used once.
//!
//! A reference to a point whose id was refused cannot be told from one to nothing. So while an id cannot be
//! read or is there twice, nothing is said of such references, nor of what depends on the point they mean.

use std::collections::BTreeMap;
use std::sync::Arc;

use kelva_base::id::PointId;
use kelva_runtime::rule::FaultRule;

use super::finding::{Findings, Problem, shown};
use super::schema::{File, PointRow, Rule};
use super::section::Found;

/// The points of the file by their ids.
#[derive(Debug)]
pub(super) struct Points<'f> {
    rows: BTreeMap<PointId, &'f PointRow>,
    /// Whether every point of the file is in `rows`. One with an id that cannot be read, or that is there
    /// twice, is not.
    is_complete: bool,
}

impl<'f> Points<'f> {
    pub(super) fn get(&self, id: PointId) -> Option<&'f PointRow> {
        self.rows.get(&id).copied()
    }

    /// Refuses a reference to a point that the file does not have.
    fn resolve(&self, reference: &Found<PointId>, findings: &Findings) {
        if self.is_complete && !self.rows.contains_key(&reference.value) {
            findings.add(&reference.place, Problem::NoSuchPoint(reference.value));
        }
    }
}

/// Checks the references, and gives the points and the rule that they lead to.
pub(super) fn check<'f>(
    file: &'f File,
    findings: &Findings,
) -> (Points<'f>, Option<Arc<FaultRule>>) {
    let points = points(file, findings);
    let mut allowed = BTreeMap::new();
    for entry in file.allow_list.iter().flatten() {
        if let Some(first) = allowed.get(&entry.value) {
            findings.add(&entry.place, Problem::Duplicate(*first));
        } else {
            allowed.insert(entry.value, entry.place.line);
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
    let built_in = rule.and_then(|rule| built_in(rule, findings));
    if let (Some(rule), Some(built_in)) = (rule, &built_in) {
        inputs(rule, built_in, findings);
    }
    (points, built_in)
}

fn points<'f>(file: &'f File, findings: &Findings) -> Points<'f> {
    let device = file.device.as_ref().and_then(|device| device.id.as_ref());
    let mut rows = BTreeMap::new();
    let mut lines = BTreeMap::new();
    let mut is_complete = file.points.is_some();
    for row in file.points.iter().flatten() {
        if let Some(id) = &row.id {
            if let Some(first) = lines.get(&id.value) {
                findings.add(&id.place, Problem::Duplicate(*first));
                rows.remove(&id.value);
                is_complete = false;
            } else {
                lines.insert(id.value, id.place.line);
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
    Points { rows, is_complete }
}

/// The rule that the section names, out of the library that is built in.
fn built_in(rule: &Rule, findings: &Findings) -> Option<Arc<FaultRule>> {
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
    let mut bound: BTreeMap<&str, usize> = BTreeMap::new();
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
            findings.add(&input.place, Problem::Duplicate(*first));
        } else {
            bound.insert(&input.value, input.place.line);
        }
    }
    for name in built_in.inputs() {
        if is_complete && !bound.contains_key(name) {
            findings.add(&inputs.place, Problem::InputNotBound(name.to_owned()));
        }
    }
}
