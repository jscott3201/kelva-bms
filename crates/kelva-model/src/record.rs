//! What the records of the site configuration are made of, and how each field of them may change.
//!
//! A [`Record`] is declared once, in [`RECORDS`], with every field that it has. Each field says its
//! [class](FieldClass):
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
//! # A field without a class
//!
//! It does not compile:
//!
//! ```
//! use kelva_model::record::{ChangeClass, Field, FieldClass};
//!
//! const NAME: Field = Field {
//!     name: "name",
//!     class: FieldClass::Configured(ChangeClass::Label),
//! };
//! ```
//!
//! ```compile_fail,E0063
//! use kelva_model::record::{ChangeClass, Field, FieldClass};
//!
//! const NAME: Field = Field {
//!     name: "name",
//! };
//! ```
//!
//! The compiler that builds the node does not look at the number of the error. What makes this count is the
//! example above it, which differs only in the class and compiles.
//!
//! One that is not declared at all is refused in a [document](crate::document) and by [`Record::operated`], so
//! there is no way to store it.

use std::error::Error;
use std::fmt;

use crate::section::Section;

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
    /// The class of a change that brings a new one.
    pub(crate) added: ChangeClass,
    /// The class of a change that takes one away.
    pub(crate) removed: ChangeClass,
    /// Every field that it has. What a row is found by, such as its id, is none of them.
    pub(crate) fields: &'static [Field],
}

/// A field of a [`Record`]. One by itself allows nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    /// Its name, in snake case.
    pub name: &'static str,
    /// Who changes it, and how.
    pub class: FieldClass,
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

const fn authority(name: &'static str) -> Field {
    Field {
        name,
        class: FieldClass::Configured(ChangeClass::Authority),
    }
}

/// A point that may be commanded. The point's id finds it, and that it is there is all that it says yet: its
/// limits and what happens on a loss of its source come with the command path of a site.
pub const ALLOW_LIST_ENTRY: Record = Record {
    name: "allow_list_entry",
    section: Section::Command,
    added: ChangeClass::Authority,
    removed: ChangeClass::Authority,
    fields: &[],
};

/// What gives a role or a right to somebody, for a part of the site.
pub const GRANT: Record = Record {
    name: "grant",
    section: Section::Access,
    added: ChangeClass::Authority,
    removed: ChangeClass::Authority,
    fields: &[
        authority("principal"),
        authority("role"),
        authority("right"),
        authority("scope"),
        authority("level_ceiling"),
        authority("given_by"),
        authority("ends_utc_us"),
    ],
};

/// A named set of rights.
pub const ROLE: Record = Record {
    name: "role",
    section: Section::Access,
    added: ChangeClass::Authority,
    removed: ChangeClass::Authority,
    fields: &[authority("rights")],
};

/// Every record that there is. Whoever stores another kind of configuration declares it here first.
pub const RECORDS: &[Record] = &[ALLOW_LIST_ENTRY, GRANT, ROLE];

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

    /// Every field that it has, but for what a row is found by.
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
            Change::Edited(field) => self.configured(field),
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

    /// The class of an edit to this field, which has to be a configured one.
    pub(crate) fn configured(&self, field: &str) -> Result<ChangeClass, FieldRefused> {
        let field = self.field(field)?;
        match field.class {
            FieldClass::Configured(change) => Ok(change),
            FieldClass::Operated => Err(FieldRefused::Operated {
                record: self.name,
                field: field.name,
            }),
        }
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

/// A name that nobody declared, for an error: cut, and with every character that cannot be seen spelled out.
pub(crate) fn shown(name: &str) -> String {
    let start = name.chars().take(LONGEST_SHOWN);
    start.flat_map(char::escape_debug).collect()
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
