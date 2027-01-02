//! What names an instance from one start to the next.

use std::time::Duration;

use kelva_base::digest::Digest;
use kelva_base::id::EquipmentId;
use rusqlite::types::Value as Sql;

use crate::binding::{BoundInput, BoundRule, DeviceFault, InputBinding, OutOfService};
use crate::offset::Offset;
use crate::row::{blob, digest_over};
use crate::rule::ProgramKey;

/// The name of an instance: which rule runs on which equipment, with which program, and on what.
///
/// The state of one instance means nothing to another. So two that differ in anything that decides about their state have
/// two names, and the first two parts alone say where to look for a snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstanceName {
    rule: String,
    equipment: EquipmentId,
    program: ProgramKey,
    /// Of everything that is [bound](digest_of).
    bound: Digest,
    /// Whether it is known of every point [what it is bound to](BoundRule::with_basis).
    has_basis: bool,
}

impl InstanceName {
    /// The name of the instance that runs `rule` on `equipment`.
    #[must_use]
    pub fn of(rule: &BoundRule, equipment: EquipmentId) -> Self {
        let offset = Offset::of(&rule.id, equipment, rule.grid.period());
        Self::with(rule, equipment, offset)
    }

    /// The same for an instance that has this offset.
    pub(crate) fn with(rule: &BoundRule, equipment: EquipmentId, offset: Offset) -> Self {
        Self {
            rule: rule.id.clone(),
            equipment,
            program: rule.program.key,
            bound: digest_of(rule, offset),
            has_basis: rule.inputs.iter().all(|input| input.basis.is_some()),
        }
    }

    /// Whether these are its values in a row. While nobody knows what one of its points is bound to, no row is of it, not
    /// even one that it has written: nobody knew it then either, and it may have been another thing.
    pub(super) fn is_in(&self, columns: &[Sql; 4]) -> bool {
        self.has_basis && *columns == self.columns()
    }

    /// Its values in a row.
    pub(super) fn columns(&self) -> [Sql; 4] {
        [
            self.rule.clone().into(),
            self.equipment.to_string().into(),
            Sql::Blob(self.program.as_bytes().to_vec()),
            blob(&self.bound),
        ]
    }
}

/// The digest of everything that decides about the state of an instance beside its program: when its frames are due, and
/// for each input which point feeds it, what that is bound to and which readings pass.
///
/// Each of the structs is taken apart without `..`. So a new field in one of them does not compile until somebody has
/// decided whether another value of it is another instance. A rule has no parameter yet that a site can set.
fn digest_of(rule: &BoundRule, offset: Offset) -> Digest {
    let BoundRule {
        id: _,      // It stands in the name by itself, and so does the program.
        program: _, //
        grid,
        settling: _,      // It follows from the program and the period.
        restart_class: _, // It is of the program.
        inputs,
    } = rule;
    let mut values = vec![
        nanos(Duration::from_secs(grid.period().seconds())),
        nanos(offset.as_duration()),
    ];
    for input in inputs {
        let BoundInput {
            name,
            kind: _, // It follows from the program.
            binding,
            basis,
            age_limit,
            conversion: _, // It follows from the two units.
            range,
            longest_silence: _, // It follows from the age limit and the period.
        } = input;
        let InputBinding {
            input: _, // The same as `name`.
            point,
            point_unit,
            unit,
            max_age: _, // What is in force counts, and not whose it is.
            range: _,   // The same.
            device_fault,
            out_of_service,
        } = binding;
        let device_fault = match device_fault {
            DeviceFault::Hold => "hold",
            // Why, and who approved it, changes nothing about the state.
            DeviceFault::Pass {
                reason: _,
                approved_by: _,
            } => "pass",
        };
        let out_of_service = match out_of_service {
            OutOfService::Hold => "hold",
            OutOfService::Pass => "pass",
        };
        let word = |word: &str| Sql::Text(word.to_owned());
        let range = range.as_ref();
        values.extend([
            word(name),
            word(&point.to_string()),
            basis.as_ref().map(blob).into(),
            point_unit.map(|unit| word(unit.unit.code())).into(),
            point_unit.map(|unit| word(unit.scale.code())).into(),
            unit.map(|unit| word(unit.unit.code())).into(),
            unit.map(|unit| word(unit.scale.code())).into(),
            nanos(*age_limit),
            range.map(|range| *range.start()).into(),
            range.map(|range| *range.end()).into(),
            word(device_fault),
            word(out_of_service),
        ]);
    }
    digest_over("runtime_bound_rule", &values)
}

/// All of a time, however long it is.
fn nanos(time: Duration) -> Sql {
    Sql::Blob(time.as_nanos().to_le_bytes().to_vec())
}
