//! Records for the tests, with fields of both classes. No record of the node has an operated field yet.
//!
//! `address`, `range`, `enabled` and `tags` have no type of their own yet. Only documents are made with them, and those
//! look at no value.

use kelva_base::id::EntityKind;

use crate::record::{ChangeClass, Field, FieldClass, Presence, Record};
use crate::section::Section;
use crate::value::{KeyType, ValueType};

const fn configured(name: &'static str, value: ValueType, change: ChangeClass) -> Field {
    Field {
        name,
        value,
        presence: Presence::Optional,
        class: FieldClass::Configured(change),
        counts_on_a_new_row: false,
    }
}

/// The name that every row has.
const NAME: Field = Field {
    presence: Presence::Needed,
    ..configured("name", ValueType::Text, ChangeClass::Label)
};

/// A point as a driver finds it, about as large as the real one will be.
pub(crate) const POINT: Record = Record {
    name: "point",
    section: Section::Drivers,
    key: KeyType::Own(EntityKind::Point),
    added: ChangeClass::Additive,
    removed: ChangeClass::BindingBasis,
    fields: &[
        NAME,
        configured(
            "device",
            ValueType::Id(&[EntityKind::Device]),
            ChangeClass::BindingBasis,
        ),
        configured("address", ValueType::Text, ChangeClass::BindingBasis),
        configured("poll_class", ValueType::Word, ChangeClass::ReadBehaviour),
        configured("range", ValueType::Text, ChangeClass::ReadBehaviour),
        configured(
            "stale_after_ms",
            ValueType::Whole,
            ChangeClass::ReadBehaviour,
        ),
        configured("unit", ValueType::Text, ChangeClass::ReadBehaviour),
        configured("enabled", ValueType::Text, ChangeClass::Additive),
        Field {
            name: "held_value",
            value: ValueType::Text,
            // It is in no revision, so no revision misses it.
            presence: Presence::Needed,
            class: FieldClass::Operated,
            counts_on_a_new_row: false,
        },
    ],
};

/// A device, which comes before the points of its section.
pub(crate) const DEVICE: Record = Record {
    name: "device",
    section: Section::Drivers,
    key: KeyType::Own(EntityKind::Device),
    added: ChangeClass::Additive,
    removed: ChangeClass::BindingBasis,
    fields: &[NAME],
};

/// What a point means.
pub(crate) const MEANING: Record = Record {
    name: "point_meaning",
    section: Section::Model,
    key: KeyType::Of(EntityKind::Point),
    added: ChangeClass::Additive,
    removed: ChangeClass::BindingBasis,
    fields: &[
        configured("class", ValueType::Text, ChangeClass::BindingBasis),
        configured(
            "owner",
            ValueType::Id(&[EntityKind::Equipment]),
            ChangeClass::BindingBasis,
        ),
        configured("source", ValueType::Text, ChangeClass::Label),
        configured("basis", ValueType::Text, ChangeClass::Label),
        configured("tags", ValueType::Text, ChangeClass::Label),
    ],
};

pub(crate) const RECORDS: &[Record] = &[POINT, DEVICE, MEANING];
