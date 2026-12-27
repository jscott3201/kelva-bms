//! Reads one table of the file, field by field.
//!
//! A [`Section`] remembers which keys were asked for, and whoever reads a table does it inside
//! [`Field::table`], which then refuses every other key. So no key can be passed over in silence.
//!
//! Nothing here stops at the first mistake. A reader asks for all of its fields, gets `None` for each one
//! that is wrong, and the mistakes are among the [`Findings`].

use std::cell::RefCell;
use std::net::Ipv4Addr;
use std::ops::RangeInclusive;
use std::str::FromStr;

use kelva_base::id::{Id, Kind};
use kelva_base::text::can_be_seen;
use kelva_base::time_zone::{SystemZones, TimeZone, ZoneName, choose};
use kelva_model::canonical::LARGEST_NUMBER;
use kelva_points::text::FieldText;
use toml::de::{DeTable, DeValue};

use super::document::Lines;
use super::finding::{At, Findings, LONGEST_SHOWN, Place, Problem, shown};
use super::names::named;
use super::{AppliedDefault, MAX_POINTS};

/// What every part of the first pass needs.
#[derive(Debug)]
pub(super) struct Context<'c> {
    pub(super) lines: &'c Lines,
    pub(super) findings: &'c Findings,
    pub(super) defaults: RefCell<Vec<AppliedDefault>>,
}

/// A value that is sound by itself, and where it stands, in the file or in a row. It has no debug form, because it can be
/// the name of a person.
#[derive(Clone)]
pub(super) struct Found<T> {
    pub(super) value: T,
    pub(super) place: At,
}

/// One table of the file. It has no debug form, because the text of the file is in it, with the name of a person.
pub(super) struct Section<'a> {
    table: &'a DeTable<'a>,
    pub(super) place: Place,
    asked: RefCell<Vec<&'static str>>,
    pub(super) context: &'a Context<'a>,
}

/// One value of the file. It has no debug form either.
pub(super) struct Field<'a> {
    value: &'a DeValue<'a>,
    pub(super) place: Place,
    context: &'a Context<'a>,
}

/// Reads the whole document as a table, and refuses the keys in it that `read` did not ask for.
pub(super) fn read_document<'a, T>(
    table: &'a DeTable<'a>,
    context: &'a Context<'a>,
    read: impl FnOnce(&Section<'a>) -> T,
) -> T {
    let place = Place {
        line: 1,
        key: String::new(),
    };
    Section::read(table, place, context, read)
}

impl<'a> Section<'a> {
    fn read<T>(
        table: &'a DeTable<'a>,
        place: Place,
        context: &'a Context<'a>,
        read: impl FnOnce(&Self) -> T,
    ) -> T {
        let section = Self {
            table,
            place,
            asked: RefCell::default(),
            context,
        };
        let result = read(&section);
        let asked = section.asked.borrow();
        for (key, _) in section.table {
            let name: &str = key.get_ref();
            if !asked.contains(&name) {
                let unknown = Place {
                    line: context.lines.at(key.span().start),
                    key: join(&section.place.key, &shown_key(name)),
                };
                context.findings.add(&unknown, Problem::UnknownKey);
            }
        }
        result
    }

    /// The field with this key, or `None` when the table has none.
    pub(super) fn optional(&self, key: &'static str) -> Option<Field<'a>> {
        self.asked.borrow_mut().push(key);
        let value = self.table.get(key)?;
        Some(Field {
            value: value.get_ref(),
            place: Place {
                line: self.context.lines.at(value.span().start),
                key: join(&self.place.key, key),
            },
            context: self.context,
        })
    }

    /// The field with this key. It is a finding when the table has none.
    pub(super) fn required(&self, key: &'static str) -> Option<Field<'a>> {
        self.required_by(key, || Problem::Missing)
    }

    /// The field with this key, which something else in the table calls for.
    pub(super) fn needed(&self, key: &'static str, by: &'static str) -> Option<Field<'a>> {
        self.required_by(key, || Problem::NeededBy(by))
    }

    fn required_by(
        &self,
        key: &'static str,
        problem: impl FnOnce() -> Problem,
    ) -> Option<Field<'a>> {
        let field = self.optional(key);
        if field.is_none() {
            self.context.findings.add(&self.missing(key), problem());
        }
        field
    }

    /// Refuses the field with this key if the table has it, because it says nothing beside `what`.
    pub(super) fn forbid(&self, key: &'static str, what: &'static str) {
        if let Some(field) = self.optional(key) {
            field.refuse(Problem::NotWith(what));
        }
    }

    /// Records that the file does not set this field, and that it is taken to say `value`, which is TOML.
    pub(super) fn apply_default(&self, key: &'static str, value: String) {
        self.context.defaults.borrow_mut().push(AppliedDefault {
            place: self.missing(key),
            value,
        });
    }

    /// The place of a field that the table does not have.
    fn missing(&self, key: &str) -> Place {
        Place {
            line: self.place.line,
            key: join(&self.place.key, key),
        }
    }
}

impl<'a> Field<'a> {
    /// Adds a finding here.
    pub(super) fn refuse(&self, problem: Problem) {
        self.context.findings.add(&self.place, problem);
    }

    /// `value` as one that was found here, or a finding when there is none.
    fn or_refuse<T>(
        &self,
        value: Option<T>,
        problem: impl FnOnce() -> Problem,
    ) -> Option<Found<T>> {
        self.checked(value.ok_or_else(problem))
    }

    fn checked<T>(&self, value: Result<T, Problem>) -> Option<Found<T>> {
        match value {
            Ok(value) => Some(Found {
                value,
                place: At::from(&self.place),
            }),
            Err(problem) => {
                self.refuse(problem);
                None
            }
        }
    }

    fn of_type<T>(&self, value: Option<T>, expected: &'static str) -> Option<Found<T>> {
        self.or_refuse(value, || Problem::WrongType {
            expected,
            found: type_of(self.value),
        })
    }

    /// Reads the table here, and refuses the keys in it that `read` did not ask for.
    pub(super) fn table<T>(&self, read: impl FnOnce(&Section<'a>) -> T) -> Option<T> {
        let table = self.of_type(self.value.as_table(), "a table")?.value;
        Some(Section::read(table, self.place.clone(), self.context, read))
    }

    /// The entries of the list here, at most [`MAX_POINTS`].
    pub(super) fn list(&self) -> Option<Vec<Self>> {
        let list = self.of_type(self.value.as_array(), "a list")?.value;
        if list.len() > MAX_POINTS {
            self.refuse(Problem::TooMany(MAX_POINTS));
            return None;
        }
        let entries = list.iter().enumerate().map(|(at, entry)| Field {
            value: entry.get_ref(),
            place: Place {
                line: self.context.lines.at(entry.span().start),
                key: format!("{}[{at}]", self.place.key),
            },
            context: self.context,
        });
        Some(entries.collect())
    }

    pub(super) fn boolean(&self) -> Option<Found<bool>> {
        self.of_type(self.value.as_bool(), "true or false")
    }

    /// A date and time, with whatever the file gives of the two.
    pub(super) fn datetime(&self) -> Option<Found<&'a toml::value::Datetime>> {
        self.of_type(
            self.value.as_datetime(),
            "a date and time without quotation marks",
        )
    }

    /// A whole number in `range`.
    pub(super) fn integer(&self, range: RangeInclusive<i64>) -> Option<Found<i64>> {
        let integer = self
            .of_type(self.value.as_integer(), "a whole number")?
            .value;
        // One that does not fit in the type is outside every range.
        let value = i64::from_str_radix(integer.as_str(), integer.radix()).ok();
        self.checked(within(value, &range))
    }

    /// A number, with or without a fraction, that a row of the site configuration can hold.
    pub(super) fn number(&self) -> Option<Found<f64>> {
        let digits = match self.value {
            DeValue::Float(float) => Some(float.as_str()),
            DeValue::Integer(integer) if integer.radix() == 10 => Some(integer.as_str()),
            _ => None,
        };
        let digits = self.of_type(digits, "a decimal number")?.value;
        let is_kept = |value: &f64| value.abs() <= LARGEST_NUMBER;
        self.or_refuse(digits.parse().ok().filter(is_kept), || {
            // Some controllers report the ends of a type as their limits when they have none.
            Problem::OutOfRange(format!(
                "a number from -{LARGEST_NUMBER} to {LARGEST_NUMBER}; write the lowest and the highest value that the \
                 point can really have"
            ))
        })
    }

    /// The text here, as the file gives it. Do not show it: that is for [`shown`].
    pub(super) fn text(&self) -> Option<Found<&'a str>> {
        self.of_type(self.value.as_str(), "a text in quotation marks")
    }

    /// A text that people read: a name or a reason.
    pub(super) fn words(&self) -> Option<Found<FieldText>> {
        self.checked(words(self.text()?.value))
    }

    /// One of the names in `choices`.
    pub(super) fn one_of<T: Copy>(&self, choices: &[(&'static str, T)]) -> Option<Found<T>> {
        self.checked(named(choices, self.text()?.value))
    }

    /// The id of something of one kind.
    pub(super) fn id<K: Kind>(&self) -> Option<Found<Id<K>>> {
        self.checked(self.text()?.value.parse().map_err(Problem::NotAnId))
    }

    /// The time zone with this name, from the zone data that is right for it. `zones` is that of the operating system.
    pub(super) fn time_zone(&self, zones: &SystemZones) -> Option<Found<TimeZone>> {
        let name = ZoneName::new(self.text()?.value).map_err(Problem::NotAZoneName);
        let chosen = |name| choose(&name, zones).map_err(|none| Problem::NoSuchZone(none.into()));
        self.checked(name.and_then(chosen))
    }

    /// A text of another form, which `expected` describes. `is_usable` can refuse a value of that form.
    pub(super) fn parsed<T: FromStr>(
        &self,
        expected: &'static str,
        is_usable: impl FnOnce(&T) -> bool,
    ) -> Option<Found<T>> {
        let value = self.text()?.value.parse().ok().filter(is_usable);
        self.or_refuse(value, || Problem::WrongForm(expected))
    }
}

/// `value` when it is in `range`.
pub(super) fn within(value: Option<i64>, range: &RangeInclusive<i64>) -> Result<i64, Problem> {
    let value = value.filter(|value| range.contains(value));
    value.ok_or_else(|| {
        let (first, last) = (range.start(), range.end());
        Problem::OutOfRange(format!("a whole number from {first} to {last}"))
    })
}

/// `raw` as a text that people read. The node keeps what the person wrote, or does not take it.
///
/// Some letters are fillers that nobody can see, and a row of the site configuration holds no text of nothing else.
pub(super) fn words(raw: &str) -> Result<FieldText, Problem> {
    let cleaned = FieldText::new(raw);
    let is_name = raw.contains(char::is_alphanumeric) && can_be_seen(raw);
    let is_kept = is_name && cleaned.as_str() == raw;
    is_kept.then_some(cleaned).ok_or(Problem::UnusableText)
}

/// Whether one station can have this address, such as one of a site or of the loopback interface. Below
/// are the addresses that stand for any interface, and above those of many stations and the netmasks.
pub(super) fn is_one_station(address: Ipv4Addr) -> bool {
    (1..=223).contains(&address.octets()[0])
}

fn join(parent: &str, key: &str) -> String {
    if parent.is_empty() {
        key.to_owned()
    } else {
        format!("{parent}.{key}")
    }
}

/// A key that nobody asked for: as it is when it is short and plain, and else cleaned and cut.
fn shown_key(key: &str) -> String {
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
    if (1..=LONGEST_SHOWN).contains(&key.len()) && key.bytes().all(is_plain) {
        key.to_owned()
    } else {
        shown(key)
    }
}

/// What a person calls a type of TOML.
const fn type_of(value: &DeValue<'_>) -> &'static str {
    match value {
        DeValue::String(_) => "a text",
        DeValue::Integer(_) => "a whole number",
        DeValue::Float(_) => "a number with a fraction",
        DeValue::Boolean(_) => "true or false",
        DeValue::Datetime(_) => "a date or time",
        DeValue::Array(_) => "a list",
        DeValue::Table(_) => "a table",
    }
}
