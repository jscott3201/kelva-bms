//! That a plan says what would come of a draft, and that nothing else is published.

mod being_filled;
mod compared;
mod content;
mod limits;
mod moving;
mod named;
mod others;
mod random;
mod saying;
pub(crate) mod size;
mod words;

use kelva_base::id::kind;
use kelva_base::store::ChangeError;
use serde_json::json;

use super::*;
use crate::draft::tests::{Site, fields, id, refused, text_id};
use crate::draft::{Prepared, RowChange, Source, State, add_of, published};
use crate::record::{ALLOW_LIST_ENTRY, GRANT, ROLE};
use crate::revision::tests::publish_on;
use crate::tests::declared::{DEVICE, MEANING, POINT};

/// Those of the node and those for the tests.
pub(crate) const ALL: &[Record] = &[POINT, DEVICE, MEANING, ALLOW_LIST_ENTRY, GRANT, ROLE];

/// The rules of the node for all of them.
pub(crate) const RULES: Rules = Rules {
    declared: ALL,
    ..Rules::OF_THE_NODE
};

pub(crate) fn pt(number: u8) -> String {
    text_id::<kind::Point>(number)
}

pub(crate) fn gt(number: u8) -> String {
    text_id::<kind::Grant>(number)
}

/// A grant of this role, or of a right for `None`, with nothing wrong.
pub(crate) fn grant(role: Option<&str>) -> Value {
    let (field, value) = role.map_or(("right", "read"), |role| ("role", role));
    json!({
        "principal": text_id::<kind::Person>(1),
        field: value,
        "scope": text_id::<kind::Site>(1),
        "given_by": text_id::<kind::Person>(2),
    })
}

/// The rows of these records as sections.
pub(crate) fn documents(records: &Value) -> Vec<SectionDocument> {
    let of = |section: Section| {
        let is_here = |name: &str| {
            ALL.iter()
                .any(|it| it.name == name && it.section == section)
        };
        let records = fields(records.clone()).into_iter();
        let records: Fields = records.filter(|(name, _)| is_here(name)).collect();
        let document = SectionDocument::of(ALL, section, &Value::Object(records));
        document.unwrap()
    };
    Section::ALL.map(of).into()
}

impl Site {
    /// Publishes a head with these records and nothing else.
    pub(crate) fn head(&mut self, base: Option<u64>, records: &Value) {
        publish_on(&mut self.writer, base, &documents(records)).unwrap();
    }

    /// Adds changes as somebody who has read the present head: each the record, the key, and the row or `null` for one
    /// that goes.
    pub(crate) fn change(&mut self, draft: DraftRef, changes: &Value) -> DraftRef {
        let step = self.try_change(draft, changes).unwrap();
        self.store(&step).unwrap()
    }

    /// Prepares them, when a draft can take them.
    pub(crate) fn try_change(
        &mut self,
        draft: DraftRef,
        changes: &Value,
    ) -> Result<Prepared, DraftRefused> {
        let head = self.writer.read(revision::head_record).unwrap();
        let read_in = head.map(|head| head.digests.revision());
        let changes: Vec<(String, String, Option<Fields>)> =
            serde_json::from_value(changes.clone()).unwrap();
        let changes = changes.iter().map(|(record, key, after)| RowChange {
            record,
            key,
            after: after.as_ref(),
            reason: None,
        });
        let (changes, by): (Vec<_>, _) = (changes.collect(), self.by());
        let add = |moment: &Transaction<'_>| {
            add_of(
                ALL,
                moment,
                draft,
                read_in,
                &changes,
                Source::Workspace,
                &by,
            )
        };
        self.writer.read(add)
    }

    fn plan(&mut self, draft: DraftRef) -> Plan {
        self.planned(draft).unwrap()
    }

    fn planned(&mut self, draft: DraftRef) -> Result<Plan, PlanRefused> {
        let planned = self.writer.read(|moment| plan_of(&RULES, moment, draft.id));
        planned.map(|(plan, _)| plan)
    }

    fn sections_for(&mut self, plan: &PlanToken) -> Result<ToPublish, PlanRefused> {
        self.writer
            .read(|moment| to_publish_of(&RULES, moment, plan))
    }
}

/// The place and the code of each finding.
fn codes(findings: &Listed<Finding>) -> Vec<String> {
    let findings = findings.first().iter();
    let findings = findings.map(|it| match it {
        Finding::Row(row) => format!("{} {}", row.place, it.code()),
        Finding::BeingFilled { .. } => it.code().to_owned(),
    });
    findings.collect()
}

/// Whether the draft changes the row of each finding.
fn are_drafted(findings: &Listed<Finding>) -> Vec<bool> {
    let rows = findings.first().iter();
    let rows = rows.filter_map(|it| match it {
        Finding::Row(row) => Some(row.is_drafted),
        Finding::BeingFilled { .. } => None,
    });
    rows.collect()
}
