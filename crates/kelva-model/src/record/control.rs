//! The rules that the node runs, and what feeds them.

use kelva_base::id::EntityKind;

use super::{ChangeClass, Field, Presence, Record, configured};
use crate::section::Section;
use crate::value::{KeyType, ValueType};

/// A fault rule of the library, found by its library id.
pub const FAULT_RULE: Record = Record {
    name: "fault_rule",
    section: Section::Control,
    key: KeyType::Name,
    added: ChangeClass::Control,
    removed: ChangeClass::Control,
    fields: &[
        // The digits of a digest. Whoever loads the rule holds it against that of the program.
        control("program_key", ValueType::Text, Presence::Needed),
        control(
            "equipment",
            ValueType::Id(&[EntityKind::Equipment]),
            Presence::Needed,
        ),
    ],
};

/// The point that feeds one input of a rule, found by the library id of the rule, `/` and the name of the input.
///
/// The fields say both again, so that the rule is a reference that is checked. Who approved that an input passes the fault
/// of a device is no field: it is whoever published the row.
pub const RULE_INPUT: Record = Record {
    name: "rule_input",
    section: Section::Control,
    key: KeyType::Name,
    added: ChangeClass::Control,
    removed: ChangeClass::Control,
    fields: &[
        control("rule", ValueType::KeyOf(FAULT_RULE.name), Presence::Needed),
        control("input", ValueType::Text, Presence::Needed),
        control(
            "point",
            ValueType::Id(&[EntityKind::Point]),
            Presence::Needed,
        ),
        control("device_fault", ValueType::Word, Presence::Needed),
        control("device_fault_reason", ValueType::Text, Presence::Optional),
        control("out_of_service", ValueType::Word, Presence::Needed),
    ],
};

const fn control(name: &'static str, value: ValueType, presence: Presence) -> Field {
    configured(name, value, presence, ChangeClass::Control)
}
