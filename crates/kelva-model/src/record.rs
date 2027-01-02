//! What the records of the site configuration are made of, and how each field of them may change.
//!
//! A [`Record`] is declared once, in [`RECORDS`], with [what it is found by](crate::value::KeyType) and every field
//! that it has. Each field says what [stands in it](crate::value::ValueType), whether it [has to be there](Presence),
//! and its [class](FieldClass):
//!
//! - A **configured** field is set by whoever engineers the site. It is in the document of its section, and
//!   changes only when a [site revision](crate::revision) is published.
//! - An **operated** field is changed in daily work, at once and by a person with the right. It is in no document,
//!   so it moves no revision and no digest. The service that owns it keeps it in a table of its own.
//!
//! These are operated, in whatever record they come: alarm rules and routes, recording policy, the content of
//! schedules and calendars, snoozes and exclusions, override registers, and the values and defaults of points
//! that the node holds itself. Alarm classes and the gate of a fault rule are configured.
//!
//! # A field without a class, a type or a presence
//!
//! It does not compile. This does:
//!
//! ```
//! use kelva_model::record::{ChangeClass, Field, FieldClass, Presence};
//! use kelva_model::value::ValueType;
//!
//! const NAME: Field = Field {
//!     name: "name",
//!     value: ValueType::Text,
//!     presence: Presence::Needed,
//!     class: FieldClass::Configured(ChangeClass::Label),
//!     counts_on_a_new_row: false,
//! };
//! ```
//!
//! And without its class, its type or its presence it does not:
//!
//! ```compile_fail,E0063
//! use kelva_model::record::{ChangeClass, Field, FieldClass, Presence};
//! use kelva_model::value::ValueType;
//!
//! const NAME: Field = Field {
//!     name: "name",
//!     value: ValueType::Text,
//!     presence: Presence::Needed,
//!     counts_on_a_new_row: false,
//! };
//! ```
//!
//! ```compile_fail,E0063
//! use kelva_model::record::{ChangeClass, Field, FieldClass, Presence};
//! use kelva_model::value::ValueType;
//!
//! const NAME: Field = Field {
//!     name: "name",
//!     presence: Presence::Needed,
//!     class: FieldClass::Configured(ChangeClass::Label),
//!     counts_on_a_new_row: false,
//! };
//! ```
//!
//! ```compile_fail,E0063
//! use kelva_model::record::{ChangeClass, Field, FieldClass, Presence};
//! use kelva_model::value::ValueType;
//!
//! const NAME: Field = Field {
//!     name: "name",
//!     value: ValueType::Text,
//!     class: FieldClass::Configured(ChangeClass::Label),
//!     counts_on_a_new_row: false,
//! };
//! ```
//!
//! The compiler that builds the node does not look at the number of the error. What makes these count is the
//! example above them, from which each differs in one line and which compiles.
//!
//! One that is not declared at all is refused in a [document](crate::document) and by [`Record::operated`], so
//! there is no way to store it.

mod classes;
mod control;
mod drivers;
mod settings;

use std::error::Error;
use std::fmt;

use kelva_base::id::EntityKind;

pub(crate) use self::classes::digest as digest_of_classes;
pub use self::classes::{ClassCounts, Classes};
pub use self::control::{FAULT_RULE, RULE_INPUT};
pub use self::drivers::{DEVICE, NETWORK, POINT};
pub use self::settings::SETTING;

use crate::section::Section;
use crate::value::{KeyType, ValueType, visible};

/// A kind of record of the site configuration.
///
/// Records are declared in this crate only. Nobody else can make one, or change a copy of one, so that a
/// configured field is not declared as an operated one somewhere else:
///
/// ```
/// let grant = kelva_model::record::GRANT;
/// assert!(grant.operated("scope").is_err());
/// ```
///
/// ```compile_fail,E0616
/// let mut grant = kelva_model::record::GRANT;
/// grant.fields = &[];
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    /// Its name in the document of its section, in snake case.
    pub(crate) name: &'static str,
    /// The section that its configured fields are in.
    pub(crate) section: Section,
    /// What a row is found by. It is none of the fields.
    pub(crate) key: KeyType,
    /// The class of a change that brings a new one. Each field that [counts on a new row](Field::counts_on_a_new_row) and is
    /// there adds its own.
    pub(crate) added: ChangeClass,
    /// The class of a change that takes one away.
    pub(crate) removed: ChangeClass,
    /// Every field that it has.
    pub(crate) fields: &'static [Field],
}

/// A field of a [`Record`]. One by itself allows nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    /// Its name, in snake case.
    pub name: &'static str,
    /// What stands in it.
    pub value: ValueType,
    /// Whether it has to be there.
    pub presence: Presence,
    /// Who changes it, and how.
    pub class: FieldClass,
    /// Whether a new row that has this field is a change of the field's [class](Self::class) too, beside that of a new row.
    ///
    /// It goes by the field being there, whatever stands in it. So what a person has to decide about is not published as a
    /// mere addition. A row that was taken out and comes back is a new one.
    pub counts_on_a_new_row: bool,
}

/// Whether a field has to be there. A `null` is not there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// No row is published without it, a new one or one that was there before.
    Needed,
    /// A row can say nothing of it.
    Optional,
}

/// How a field may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldClass {
    /// Only through a published site revision. An edit of it is a change of this class.
    Configured(ChangeClass),
    /// Directly, outside of every revision.
    Operated,
}

/// What a change to the configuration does to a running site. It decides who may publish the change and when it
/// takes effect.
///
/// It is worked out from the records that a change touches, and nobody who asks for the change gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChangeClass {
    /// Only what something is called, or where it is drawn.
    Label,
    /// Something new that nothing relies on yet, such as a device or a point.
    Additive,
    /// How a point is read.
    ReadBehaviour,
    /// What a binding was decided on, such as the class of a point.
    BindingBasis,
    /// What runs, and in which mode.
    Control,
    /// Who may do what, and what may be commanded. Only a person publishes it.
    Authority,
    /// How people reach the node.
    Reachability,
}

/// What a change does to one record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change<'a> {
    /// It is new.
    Added,
    /// It is gone.
    Removed,
    /// This field of it has another value, or is there and was not, or the other way round.
    Edited(&'a str),
}

/// A field of the class [`FieldClass::Operated`]. Only [`Record::operated`] gives one.
///
/// Whoever stores what is changed directly takes one of these and not the name of a field. Then nothing
/// configured gets there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OperatedField {
    record: &'static str,
    field: &'static str,
}

impl OperatedField {
    /// The name of its record.
    #[must_use]
    pub const fn record(self) -> &'static str {
        self.record
    }

    /// Its own name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.field
    }
}

const fn configured(
    name: &'static str,
    value: ValueType,
    presence: Presence,
    change: ChangeClass,
) -> Field {
    Field {
        name,
        value,
        presence,
        class: FieldClass::Configured(change),
        counts_on_a_new_row: false,
    }
}

const fn authority(name: &'static str, value: ValueType, presence: Presence) -> Field {
    configured(name, value, presence, ChangeClass::Authority)
}

/// A point that may be commanded. The point's id finds it, and that it is there is all that it says yet: its
/// limits and what happens on a loss of its source come with the command path of a site.
pub const ALLOW_LIST_ENTRY: Record = Record {
    name: "allow_list_entry",
    section: Section::Command,
    key: KeyType::Of(EntityKind::Point),
    added: ChangeClass::Authority,
    removed: ChangeClass::Authority,
    fields: &[],
};

/// What gives a role or a right to somebody, for a part of the site: one of the two, and not both.
pub const GRANT: Record = Record {
    name: "grant",
    section: Section::Access,
    key: KeyType::Own(EntityKind::Grant),
    added: ChangeClass::Authority,
    removed: ChangeClass::Authority,
    fields: &[
        authority(
            "principal",
            ValueType::Id(&[
                EntityKind::Person,
                EntityKind::Agent,
                EntityKind::Application,
                EntityKind::Service,
            ]),
            Presence::Needed,
        ),
        authority("role", ValueType::KeyOf("role"), Presence::Optional),
        authority("right", ValueType::Word, Presence::Optional),
        authority("scope", ValueType::Scope, Presence::Needed),
        authority("level_ceiling", ValueType::Word, Presence::Optional),
        // A person, or the node itself when it is set up and nobody is there yet.
        authority(
            "given_by",
            ValueType::Id(&[EntityKind::Person, EntityKind::Service]),
            Presence::Needed,
        ),
        authority("ends_utc_us", ValueType::Whole, Presence::Optional),
    ],
};

/// A named set of rights.
pub const ROLE: Record = Record {
    name: "role",
    section: Section::Access,
    key: KeyType::Name,
    added: ChangeClass::Authority,
    removed: ChangeClass::Authority,
    fields: &[authority("rights", ValueType::Words, Presence::Needed)],
};

/// Every record that there is. Whoever stores another kind of configuration declares it here first.
pub const RECORDS: &[Record] = &[
    ALLOW_LIST_ENTRY,
    DEVICE,
    FAULT_RULE,
    GRANT,
    NETWORK,
    POINT,
    ROLE,
    RULE_INPUT,
    SETTING,
];

impl Record {
    /// Its name in the document of its section.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The section that its configured fields are in.
    #[must_use]
    pub const fn section(&self) -> Section {
        self.section
    }

    /// What a row is found by.
    #[must_use]
    pub const fn key(&self) -> KeyType {
        self.key
    }

    /// Every field that it has. What a row is found by is none of them.
    #[must_use]
    pub const fn fields(&self) -> &'static [Field] {
        self.fields
    }

    /// The class of `change` to one of these.
    ///
    /// # Errors
    ///
    /// [`FieldRefused`] when the edited field is not one that a revision can change.
    pub fn class_of(&self, change: Change<'_>) -> Result<ChangeClass, FieldRefused> {
        match change {
            Change::Added => Ok(self.added),
            Change::Removed => Ok(self.removed),
            Change::Edited(field) => self.configured(field).map(|(_, class)| class),
        }
    }

    /// The field with this name, for whoever changes it directly.
    ///
    /// # Errors
    ///
    /// [`FieldRefused::Configured`] when it changes only through a published revision, and
    /// [`FieldRefused::NotDeclared`] when there is none.
    pub fn operated(&self, field: &str) -> Result<OperatedField, FieldRefused> {
        let (record, field) = (self.name, self.field(field)?);
        match field.class {
            FieldClass::Operated => Ok(OperatedField {
                record,
                field: field.name,
            }),
            FieldClass::Configured(_) => Err(FieldRefused::Configured {
                record,
                field: field.name,
            }),
        }
    }

    /// The declaration of this field, which has to be a configured one, and the class of an edit to it.
    pub(crate) fn configured(
        &self,
        field: &str,
    ) -> Result<(&'static Field, ChangeClass), FieldRefused> {
        let field = self.field(field)?;
        match field.class {
            FieldClass::Configured(change) => Ok((field, change)),
            FieldClass::Operated => Err(FieldRefused::Operated {
                record: self.name,
                field: field.name,
            }),
        }
    }

    /// The configured fields that every row has.
    pub(crate) fn needed(&self) -> impl Iterator<Item = &'static Field> + use<> {
        let is_needed = |field: &&Field| {
            field.presence == Presence::Needed && matches!(field.class, FieldClass::Configured(_))
        };
        self.fields.iter().filter(is_needed)
    }

    fn field(&self, name: &str) -> Result<&'static Field, FieldRefused> {
        let found = self.fields.iter().find(|field| field.name == name);
        found.ok_or_else(|| FieldRefused::NotDeclared {
            record: self.name,
            field: shown(name),
        })
    }
}

/// The most characters of an undeclared name that an error repeats.
const LONGEST_SHOWN: usize = 64;

/// A name that nobody declared, for an error: cut, and as [`visible`] shows it.
pub(crate) fn shown(name: &str) -> String {
    let start: String = name.chars().take(LONGEST_SHOWN).collect();
    visible(&start)
}

/// Why a field may not be changed in this way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldRefused {
    /// It changes only through a published site revision, and this was to change it directly.
    Configured {
        /// The name of the record.
        record: &'static str,
        /// The name of the field.
        field: &'static str,
    },
    /// It is changed directly and is in no revision, and this was to put it into one.
    Operated {
        /// The name of the record.
        record: &'static str,
        /// The name of the field.
        field: &'static str,
    },
    /// The record has no such field, so nobody has said how it may change.
    NotDeclared {
        /// The name of the record.
        record: &'static str,
        /// The name that was given, cut after 64 characters, with those that cannot be seen spelled out.
        field: String,
    },
}

impl fmt::Display for FieldRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Configured { record, field } => write!(
                f,
                "{record}.{field} is configured: it changes only through a published site revision"
            ),
            Self::Operated { record, field } => write!(
                f,
                "{record}.{field} is operated: it is changed directly and is in no site revision"
            ),
            Self::NotDeclared { record, field } => {
                write!(f, "{record} has no field with the name \"{field}\"")
            }
        }
    }
}

impl Error for FieldRefused {}

#[cfg(test)]
mod tests;
