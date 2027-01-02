//! The networks, the devices on them and the points of these.

use kelva_base::id::EntityKind;

use super::{ChangeClass, Field, Presence, Record, configured};
use crate::section::Section;
use crate::value::{KeyType, ValueType};

/// A network that the node talks on. The address and the port of the node itself are none of its fields: they belong to
/// one box, whose settings file has them.
pub const NETWORK: Record = Record {
    name: "network",
    section: Section::Drivers,
    key: KeyType::Own(EntityKind::Network),
    added: ChangeClass::Additive,
    removed: ChangeClass::BindingBasis,
    fields: &[reading("broadcast", ValueType::Ipv4, Presence::Needed)],
};

/// A device on a network. A new address makes no other device of it: the driver holds it to its instance.
pub const DEVICE: Record = Record {
    name: "device",
    section: Section::Drivers,
    key: KeyType::Own(EntityKind::Device),
    added: ChangeClass::Additive,
    removed: ChangeClass::BindingBasis,
    fields: &[
        basis("network", ValueType::Id(&[EntityKind::Network])),
        basis("instance", ValueType::Whole),
        reading("address", ValueType::Ipv4WithPort, Presence::Needed),
    ],
};

/// A point as a driver finds it, and what its values can be. A field that does not go with its `kind` is not there.
pub const POINT: Record = Record {
    name: "point",
    section: Section::Drivers,
    key: KeyType::Own(EntityKind::Point),
    added: ChangeClass::Additive,
    removed: ChangeClass::BindingBasis,
    fields: &[
        configured(
            "name",
            ValueType::Text,
            Presence::Needed,
            ChangeClass::Label,
        ),
        basis("device", ValueType::Id(&[EntityKind::Device])),
        // The names that the protocol has for them.
        basis("object_type", ValueType::RegisterName),
        basis("object_instance", ValueType::Whole),
        basis("property", ValueType::RegisterName),
        basis("kind", ValueType::Word),
        // `none` for a number that has no unit.
        reading("unit", ValueType::RegisterName, Presence::Optional),
        // In place of `unit`, when a person states it for a device that does not say one. Nobody adds that unseen.
        Field {
            counts_on_a_new_row: true,
            ..reading("stated_unit", ValueType::RegisterName, Presence::Optional)
        },
        reading("scale", ValueType::Word, Presence::Optional),
        reading("lowest", ValueType::Number, Presence::Optional),
        reading("highest", ValueType::Number, Presence::Optional),
        reading("stale_after_seconds", ValueType::Whole, Presence::Needed),
    ],
};

/// What a binding was decided on.
const fn basis(name: &'static str, value: ValueType) -> Field {
    configured(name, value, Presence::Needed, ChangeClass::BindingBasis)
}

/// How something is read.
const fn reading(name: &'static str, value: ValueType, presence: Presence) -> Field {
    configured(name, value, presence, ChangeClass::ReadBehaviour)
}
