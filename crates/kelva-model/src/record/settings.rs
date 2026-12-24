//! The settings of the site.

use super::{ChangeClass, Presence, Record, authority};
use crate::section::Section;
use crate::value::{KeyType, ValueType};

/// A setting of the whole site, found by its key in the settings register, such as `site.time_zone`.
///
/// Every one is of the class authority until the register gives each its own (AIO-552).
pub const SETTING: Record = Record {
    name: "setting",
    section: Section::Settings,
    key: KeyType::Name,
    added: ChangeClass::Authority,
    removed: ChangeClass::Authority,
    fields: &[authority("value", ValueType::Text, Presence::Needed)],
};
