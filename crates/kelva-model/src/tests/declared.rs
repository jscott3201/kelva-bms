//! Records for the tests, with fields of both classes. No record of the node has an operated field yet.

use crate::record::{ChangeClass, Field, FieldClass, Record};
use crate::section::Section;

const fn field(name: &'static str, class: FieldClass) -> Field {
    Field { name, class }
}

/// A point as a driver finds it, about as large as the real one will be.
pub(crate) const POINT: Record = Record {
    name: "point",
    section: Section::Drivers,
    added: ChangeClass::Additive,
    removed: ChangeClass::BindingBasis,
    fields: &[
        field("name", FieldClass::Configured(ChangeClass::Label)),
        field("device", FieldClass::Configured(ChangeClass::BindingBasis)),
        field("address", FieldClass::Configured(ChangeClass::BindingBasis)),
        field(
            "poll_class",
            FieldClass::Configured(ChangeClass::ReadBehaviour),
        ),
        field("range", FieldClass::Configured(ChangeClass::ReadBehaviour)),
        field(
            "stale_after_ms",
            FieldClass::Configured(ChangeClass::ReadBehaviour),
        ),
        field("unit", FieldClass::Configured(ChangeClass::ReadBehaviour)),
        field("enabled", FieldClass::Configured(ChangeClass::Additive)),
        field("held_value", FieldClass::Operated),
    ],
};

/// A device, which comes before the points of its section.
pub(crate) const DEVICE: Record = Record {
    name: "device",
    section: Section::Drivers,
    added: ChangeClass::Additive,
    removed: ChangeClass::BindingBasis,
    fields: &[field("name", FieldClass::Configured(ChangeClass::Label))],
};

/// What a point means.
pub(crate) const MEANING: Record = Record {
    name: "point_meaning",
    section: Section::Model,
    added: ChangeClass::Additive,
    removed: ChangeClass::BindingBasis,
    fields: &[
        field("class", FieldClass::Configured(ChangeClass::BindingBasis)),
        field("owner", FieldClass::Configured(ChangeClass::BindingBasis)),
        field("source", FieldClass::Configured(ChangeClass::Label)),
        field("basis", FieldClass::Configured(ChangeClass::Label)),
        field("tags", FieldClass::Configured(ChangeClass::Label)),
    ],
};

pub(crate) const RECORDS: &[Record] = &[POINT, DEVICE, MEANING];
