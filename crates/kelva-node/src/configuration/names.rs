//! The names that the file and the rows of the site configuration have for the same things.
//!
//! Each table is read in both directions: by whoever reads the file, by whoever writes a row and by whoever reads one. So
//! no name means one thing in a file and another in a row.

use kelva_drivers::contract::PointAddress;
use kelva_points::point::{Kind, Scale, Unit};
use kelva_runtime::binding::OutOfService;

use super::finding::{Problem, name_of, shown};

/// A type of BACnet object whose present value can be a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ObjectType {
    /// The number of the type in the protocol.
    pub(super) number: u16,
    /// The kind of value that the driver makes of its present value.
    pub(super) kind: Kind,
    /// Whether an object of this type can have a priority array.
    pub(super) takes_commands: bool,
}

const fn object(number: u16, kind: Kind, takes_commands: bool) -> ObjectType {
    ObjectType {
        number,
        kind,
        takes_commands,
    }
}

/// The types under the names that the protocol gives them.
pub(super) const OBJECT_TYPES: &[(&str, ObjectType)] = &[
    ("analog-input", object(0, Kind::Number, false)),
    ("analog-output", object(1, Kind::Number, true)),
    ("analog-value", object(2, Kind::Number, true)),
    ("binary-input", object(3, Kind::Boolean, false)),
    ("binary-output", object(4, Kind::Boolean, true)),
    ("binary-value", object(5, Kind::Boolean, true)),
    ("multi-state-input", object(13, Kind::Multistate, false)),
    ("multi-state-output", object(14, Kind::Multistate, true)),
    ("multi-state-value", object(19, Kind::Multistate, true)),
    ("characterstring-value", object(40, Kind::Text, true)),
];

/// The properties of an object that can be a point. The driver reads the unit of a present value and of no other one, so
/// nobody would notice a number in the wrong unit there.
pub(super) const PROPERTIES: &[(&str, u32)] = &[("present-value", PointAddress::PRESENT_VALUE)];

pub(super) const KINDS: &[(&str, Kind)] = &[
    (name_of(Kind::Number), Kind::Number),
    (name_of(Kind::Boolean), Kind::Boolean),
    (name_of(Kind::Multistate), Kind::Multistate),
    (name_of(Kind::Text), Kind::Text),
];

pub(super) const SCALES: &[(&str, Scale)] = &[
    ("absolute", Scale::Absolute),
    ("difference", Scale::Difference),
];

/// Whether an input passes a value while the device reports a fault of its point.
pub(super) const DEVICE_FAULT: &[(&str, bool)] = &[("hold", false), ("pass", true)];

pub(super) const OUT_OF_SERVICE: &[(&str, OutOfService)] =
    &[("pass", OutOfService::Pass), ("hold", OutOfService::Hold)];

/// Every unit, and `none` for a number that has none.
pub(super) fn units() -> Vec<(&'static str, Option<Unit>)> {
    let units = Unit::ALL.iter().map(|unit| (unit.code(), Some(*unit)));
    units.chain([("none", None)]).collect()
}

/// The units that a person can state for a device that does not say one. A number that has none leaves nothing to state.
pub(super) fn units_to_state() -> Vec<(&'static str, Option<Unit>)> {
    let mut units = units();
    units.retain(|(_, unit)| unit.is_some());
    units
}

/// What `text` names in this table.
pub(super) fn named<T: Copy>(table: &[(&'static str, T)], text: &str) -> Result<T, Problem> {
    let named = table.iter().find(|(name, _)| *name == text);
    named.map(|&(_, it)| it).ok_or_else(|| Problem::NotOneOf {
        found: shown(text),
        allowed: table.iter().map(|&(name, _)| name).collect(),
    })
}

/// The name in this table of the first that `is_it` is true of.
pub(super) fn name_in<T>(
    table: &[(&'static str, T)],
    is_it: impl Fn(&T) -> bool,
) -> Option<&'static str> {
    let named = table.iter().find(|(_, it)| is_it(it));
    named.map(|&(name, _)| name)
}
