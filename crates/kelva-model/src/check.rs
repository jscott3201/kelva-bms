//! What is wrong with a site configuration as a whole, and what about it nobody can tell yet.
//!
//! It is always checked as a whole, however little a draft changes: what a draft leaves alone can lead to something
//! that the draft takes away. There are two passes:
//!
//! 1. **Each row.** Its record and its fields are declared, its key and each value have the [type](crate::value) of
//!    their declaration, and every field that is [needed](crate::record::Presence::Needed) is there.
//! 2. **The whole site.** Every rule of `RULES` looks at all of it. A rule on more than one field or row is added
//!    there, and nowhere else.
//!
//! # What a draft has checked before
//!
//! When a [draft takes a change](crate::draft::add), it asks whether the row is still the one that its author has read,
//! and looks at the form of that row alone: the record and the fields are declared, its key and its reason are one line
//! each, and it has a canonical text that is not too long. What a value says is not looked at, so a draft can hold what
//! is not right yet.
//!
//! Types, needed fields, where an id leads and what is true of the whole site are checked here and nowhere else. The
//! declarations are looked at again, because not every row comes out of a draft: one of the head can be older than the
//! declaration that the node has now.
//!
//! # What it does not say
//!
//! A site configuration without a finding is not yet one that can be published:
//!
//! - **Rules that are not here yet.** What an agent may hold, that nobody gives more than they hold, that a grant of the
//!   Write right has a level ceiling, that a grant to an outside party has an end, and that somebody is left who
//!   administers access. Each comes with the issue that brings its records or the list of the rights.
//! - **How much there is.** A section has at most [`MAX_BYTES`](crate::canonical::MAX_BYTES) and
//!   [`MAX_VALUES`](crate::canonical::MAX_VALUES). Neither a draft nor this check counts a whole section. Its
//!   [document](crate::document) does, so a site can be right here and still have none.

use std::collections::BTreeMap;
use std::fmt;
use std::iter::once;

use serde_json::Value;

use crate::record::{GRANT, Presence, RECORDS, RULE_INPUT, Record};
use crate::rows::{Fields, Records, RowId, SiteRows};
use crate::section::Section;
use crate::value::{KeyType, Says, cut, name, visible};

/// The first of many, and how many more there are. Whoever is told of a thousand has enough to do with a hundred, and
/// one wrong name can be in every row of a site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed<T> {
    first: Vec<T>,
    more: usize,
}

impl<T> Listed<T> {
    /// The most that are listed.
    pub const MOST: usize = 100;

    /// The first ones.
    #[must_use]
    pub fn first(&self) -> &[T] {
        &self.first
    }

    /// How many there are beside those.
    #[must_use]
    pub const fn more(&self) -> usize {
        self.more
    }

    /// Whether there is none.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.first.is_empty()
    }
}

impl<T> Listed<T> {
    /// Adds one more. It is made only when there is room for it on the list.
    pub(crate) fn add(&mut self, item: impl FnOnce() -> T) {
        if self.first.len() < Self::MOST {
            self.first.push(item());
        } else {
            self.more += 1;
        }
    }

    /// The same number of other ones.
    pub(crate) fn map<U>(&self, item: impl FnMut(&T) -> U) -> Listed<U> {
        Listed {
            first: self.first.iter().map(item).collect(),
            more: self.more,
        }
    }

    /// Adds those of another list, and what that one has left out.
    pub(crate) fn append(&mut self, other: Self) {
        self.extend(other.first);
        self.more += other.more;
    }
}

impl<T> Default for Listed<T> {
    fn default() -> Self {
        Self {
            first: Vec::new(),
            more: 0,
        }
    }
}

impl<T> Extend<T> for Listed<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, items: I) {
        for item in items {
            self.add(|| item);
        }
    }
}

/// A field of a row, or the row itself.
///
/// The names in it are for somebody to read. One that is longer than a name can be, [`LONGEST_TEXT`] bytes, is cut there
/// and ends in the number of its bytes, as in `aaa... (3500000 bytes)`. No row is found by that.
///
/// [`LONGEST_TEXT`]: crate::value::LONGEST_TEXT
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The row.
    pub row: RowId,
    /// The name of the field. `None` for what the row is found by, and for the row as a whole.
    pub field: Option<String>,
}

/// Something in a row for which a site configuration is not published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowFinding {
    /// Where it is.
    pub place: Place,
    /// What is wrong there.
    pub problem: Problem,
    /// Whether the draft changes this row. If not, the row is on the head already: it is wrong because of what the
    /// draft does to another one, or it was wrong before.
    pub is_drafted: bool,
}

/// What can be wrong with a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Problem {
    /// Nobody has declared the record in the section where it is.
    NoSuchRecord,
    /// The record has no such field, or it is one that is changed directly and is in no revision.
    NoSuchField,
    /// A field that every row has is not there, or is `null`.
    Missing,
    /// The value does not have the type of its declaration.
    WrongType,
    /// It is an id of another kind of entity than belongs there.
    WrongKind,
    /// It can be a class of equipment, or a role of points within one. Nobody has said yet how such a scope is written,
    /// so nobody would know what it covers.
    ScopeNotKnown,
    /// It leads to a row that is not there.
    LeadsNowhere,
    /// The grant names a role and a right.
    RoleAndRight,
    /// The grant names neither a role nor a right.
    NoRoleOrRight,
    /// The input of a rule is not found by its rule, `/` and its name.
    KeyNotOfItsFields,
}

impl Problem {
    /// Its one spelling in the store, the API and the exports.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::NoSuchRecord => "no_such_record",
            Self::NoSuchField => "no_such_field",
            Self::Missing => "missing",
            Self::WrongType => "wrong_type",
            Self::WrongKind => "wrong_kind",
            Self::ScopeNotKnown => "scope_not_known_yet",
            Self::LeadsNowhere => "leads_nowhere",
            Self::RoleAndRight => "role_and_right",
            Self::NoRoleOrRight => "no_role_or_right",
            Self::KeyNotOfItsFields => "key_not_of_its_fields",
        }
    }
}

/// What a person reads, with the code behind it.
impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self {
            Self::NoSuchRecord => "there is no such record",
            Self::NoSuchField => "a revision has no such field",
            Self::Missing => "it has to be there and is not",
            Self::WrongType => "this is no value for it",
            Self::WrongKind => "this is the id of another kind of thing",
            Self::ScopeNotKnown => {
                "a class of equipment, or a role within one, is not known yet as a scope"
            }
            Self::LeadsNowhere => "what it names is not there",
            Self::RoleAndRight => "it names a role and a right, and gives only one of them",
            Self::NoRoleOrRight => "it names neither a role nor a right",
            Self::KeyNotOfItsFields => "it has to be found by its rule, a slash and its input",
        };
        write!(f, "{what} ({})", self.code())
    }
}

/// Everything that a site configuration says, with what is declared of it.
struct Site<'a> {
    declared: &'a [Record],
    sections: &'a BTreeMap<Section, Records>,
}

/// Whether the draft changes the row of this record that is found by this key. It is asked for every finding, also for
/// one that is only counted.
type IsDrafted<'a> = &'a dyn Fn(&str, &str) -> bool;

/// Which row it is, by the name of its record and what it is found by, and which field of it.
type At<'a> = (&'a str, &'a str, Option<&'a str>);

/// What was found, in the rows that the draft changes and in the others.
struct Findings<'a> {
    is_drafted: IsDrafted<'a>,
    drafted: Listed<RowFinding>,
    others: Listed<RowFinding>,
}

impl Findings<'_> {
    /// Copies a name only for a finding that is listed. One row can have as many as a section has room for, and a key
    /// that is nearly as long as the section.
    fn add(&mut self, at: At<'_>, problem: Problem) {
        let is_drafted = (self.is_drafted)(at.0, at.1);
        let list = if is_drafted {
            &mut self.drafted
        } else {
            &mut self.others
        };
        list.add(|| RowFinding {
            place: place(at),
            problem,
            is_drafted,
        });
    }
}

/// A rule on the whole site.
type Rule = fn(&Site<'_>, &mut Findings<'_>);

/// The rules on more than one field or row. This is the one place for them.
const RULES: &[Rule] = &[
    a_grant_gives_a_role_or_a_right,
    an_input_is_found_by_its_rule_and_its_name,
    everything_leads_somewhere,
];

/// What is wrong with a site configuration of these rows and no others, always in the same order. Every row counts as one
/// that a draft changes.
///
/// It is the check that a [plan](crate::plan) makes, for somebody who has rows and no store: whoever makes rows out of a
/// file, and whoever reads the rows of a revision back and builds a part of the node from them.
///
/// A record in the wrong section cannot be seen here, because the section is taken from the declaration of the record.
/// Whoever makes [`SiteRows`] out of the sections of a head refuses a record that is outside its section first, as
/// [`HeadRows`](crate::rows::HeadRows) does.
#[must_use]
pub fn of_rows(rows: &SiteRows) -> Listed<RowFinding> {
    let mut sections: BTreeMap<Section, Records> = BTreeMap::new();
    for (row, fields) in rows {
        let record = RECORDS.iter().find(|record| record.name == row.record);
        // One that nobody has declared is a finding in whatever section it is.
        let section = record.map_or(Section::Model, |record| record.section);
        let records = sections.entry(section).or_default();
        let of_record = records.entry(row.record.clone()).or_default();
        of_record.insert(row.key.clone(), fields.clone());
    }
    check(RECORDS, &sections, &|_, _| true)
}

/// What is wrong with the site configuration of these rows, always in the same order: first in the rows of which
/// `is_drafted` is true, so that no number of others hides them.
pub(crate) fn check(
    declared: &[Record],
    sections: &BTreeMap<Section, Records>,
    is_drafted: IsDrafted<'_>,
) -> Listed<RowFinding> {
    let site = Site { declared, sections };
    let mut findings = Findings {
        is_drafted,
        drafted: Listed::default(),
        others: Listed::default(),
    };
    each_row_is_as_declared(&site, &mut findings);
    for rule in RULES {
        rule(&site, &mut findings);
    }
    let Findings {
        mut drafted,
        others,
        ..
    } = findings;
    drafted.append(others);
    drafted
}

/// The places of a row that nobody can check yet: an id of something that no revision holds, and a word of a list that
/// is not known here. What is wrong is none of them.
pub(crate) fn not_checked<'a>(
    declared: &'a [Record],
    record: &'a Record,
    key: &'a str,
    fields: &'a Fields,
) -> impl Iterator<Item = Place> + 'a {
    said(record, key, fields).filter_map(move |(field, says)| {
        let is_checked = match says {
            Ok(Says::Id(kind, _)) => declared.iter().any(|it| it.key == KeyType::Own(kind)),
            Ok(Says::AWord) => false,
            Ok(Says::ItIsRight | Says::Key(..)) | Err(_) => true,
        };
        (!is_checked).then(|| place((record.name, key, field)))
    })
}

fn each_row_is_as_declared(site: &Site<'_>, findings: &mut Findings<'_>) {
    for (record, name, key, fields) in site.rows() {
        let Some(record) = record else {
            findings.add((name, key, None), Problem::NoSuchRecord);
            continue;
        };
        for (field, says) in said(record, key, fields) {
            if let Err(problem) = says {
                findings.add((name, key, field), problem);
            }
        }
    }
}

/// A grant names a role or a right, never both and never neither.
fn a_grant_gives_a_role_or_a_right(site: &Site<'_>, findings: &mut Findings<'_>) {
    for (record, name, key, fields) in site.rows() {
        if record.is_none_or(|record| record.name != GRANT.name) {
            continue;
        }
        let problem = match ["role", "right"].map(|field| is_there(fields, field)) {
            [true, true] => Problem::RoleAndRight,
            [false, false] => Problem::NoRoleOrRight,
            _ => continue,
        };
        findings.add((name, key, None), problem);
    }
}

/// The key of a rule's input is its rule, `/` and its name, so no rule has an input twice.
fn an_input_is_found_by_its_rule_and_its_name(site: &Site<'_>, findings: &mut Findings<'_>) {
    for (record, name, key, fields) in site.rows() {
        if record.is_none_or(|record| record.name != RULE_INPUT.name) {
            continue;
        }
        let text = |field: &str| fields.get(field).and_then(Value::as_str);
        // One that is not there, or is no text, is a finding already.
        if let (Some(rule), Some(input)) = (text("rule"), text("input")) {
            let rest = key.strip_prefix(rule).and_then(|it| it.strip_prefix('/'));
            if rest != Some(input) {
                findings.add((name, key, None), Problem::KeyNotOfItsFields);
            }
        }
    }
}

/// A key of a record leads to a row of it, and so does an id of a kind for which a record is declared.
fn everything_leads_somewhere(site: &Site<'_>, findings: &mut Findings<'_>) {
    for (record, name, key, fields) in site.rows() {
        for (field, says) in record.into_iter().flat_map(|it| said(it, key, fields)) {
            let is_there = match says {
                Ok(Says::Key(record, key)) => site.has(|it| it.name == record, key),
                Ok(Says::Id(kind, id)) => {
                    let is_its_record = |it: &Record| it.key == KeyType::Own(kind);
                    !site.declared.iter().any(is_its_record) || site.has(is_its_record, id)
                }
                Ok(Says::ItIsRight | Says::AWord) | Err(_) => true,
            };
            if !is_there {
                findings.add((name, key, field), Problem::LeadsNowhere);
            }
        }
    }
}

impl<'a> Site<'a> {
    /// Every row, with its record if that is declared, the record's name, and what the row is found by.
    fn rows(
        &self,
    ) -> impl Iterator<Item = (Option<&'a Record>, &'a str, &'a str, &'a Fields)> + use<'a> {
        let declared = self.declared;
        let records = self.sections.iter().flat_map(|(section, records)| {
            records
                .iter()
                .map(move |(name, rows)| (*section, name, rows))
        });
        records.flat_map(move |(section, name, rows)| {
            let is_it = |record: &&Record| record.name == name && record.section == section;
            let record = declared.iter().find(is_it);
            let rows = rows.iter();
            rows.map(move |(key, fields)| (record, name.as_str(), key.as_str(), fields))
        })
    }

    /// Whether the record that `is_it` says has a row that is found by `key`, in its own section.
    fn has(&self, is_it: impl Fn(&Record) -> bool, key: &str) -> bool {
        let record = self.declared.iter().find(|record| is_it(record));
        let rows = record.and_then(|it| self.sections.get(&it.section)?.get(it.name));
        rows.is_some_and(|rows| rows.contains_key(key))
    }
}

/// What the key and each field of a row say, or what is wrong with them. A needed field that is not there comes too.
fn said<'a>(
    record: &'a Record,
    key: &'a str,
    fields: &'a Fields,
) -> impl Iterator<Item = (Option<&'a str>, Result<Says<'a>, Problem>)> {
    let missing = record.needed().filter(|it| !is_there(fields, it.name));
    let missing = missing.map(|it| (Some(it.name), Err(Problem::Missing)));
    let fields = fields.iter().filter_map(|(name, value)| {
        let says = match record.configured(name) {
            // It is one of the missing.
            Ok((field, _)) if value.is_null() && field.presence == Presence::Needed => return None,
            Ok((field, _)) => field.value.of(value),
            Err(_) => Err(Problem::NoSuchField),
        };
        Some((Some(name.as_str()), says))
    });
    once((None, record.key.of(key)))
        .chain(missing)
        .chain(fields)
}

/// Whether the row says something of this field. A `null` says nothing.
fn is_there(fields: &Fields, name: &str) -> bool {
    fields.get(name).is_some_and(|value| !value.is_null())
}

fn place((record, key, field): At<'_>) -> Place {
    Place {
        row: RowId {
            record: cut(record),
            key: cut(key),
        },
        field: field.map(cut),
    }
}

/// The key is in quotation marks, and so is the name of a record that is no word. Whatever stands in them, nobody takes
/// it for a part of the sentence. Either is cut when no row can have one that is as long.
impl fmt::Display for RowId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [record, key] = [&self.record, &self.key].map(|it| cut(it));
        write!(f, "{} \"{}\"", name(&record), visible(&key))
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.shown(""))
    }
}

impl Place {
    /// As text, with `known_as` right behind the row.
    pub(crate) fn shown(&self, known_as: &str) -> String {
        let field = self.field.as_ref();
        let field = field.map_or_else(String::new, |field| format!(", {}", name(field)));
        format!("{}{known_as}{field}", self.row)
    }
}

impl fmt::Display for RowFinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.shown(""))
    }
}

impl RowFinding {
    /// As text, with `known_as` right behind the row.
    pub(crate) fn shown(&self, known_as: &str) -> String {
        let whose = if self.is_drafted {
            ""
        } else {
            ", in a row of the head that the draft does not change"
        };
        let place = self.place.shown(known_as);
        format!("{place}: {}{whose}", self.problem)
    }
}

/// One on each line, and then how many there are beside those.
impl<T: fmt::Display> fmt::Display for Listed<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for item in &self.first {
            writeln!(f, "  {item}")?;
        }
        if self.more > 0 {
            writeln!(f, "  and {} more", self.more)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
