//! Asks a file for its fields, each by its key, its kind and its bounds.

use std::collections::HashSet;
use std::fmt::Display;
use std::ops::RangeInclusive;

use kelva_base::strict_json::{self, Entry, Value};
use kelva_base::text;

use super::words;
use crate::ErrorName::{self, BadInterval, BadValue, DuplicateId, MissingField, MissingUnit};
use crate::ErrorName::{NoPlaceToAct, NotAllowed, TooMany, UnknownField, UnknownUnit};
use crate::{Amount, CaseError, Interval, Quantity, Unit};

/// The longest key, id, name and role, in characters.
pub const LONGEST_NAME: usize = 64;
/// The longest text that is neither a name nor a sentence, in characters.
pub const LONGEST_TEXT: usize = 200;
/// How far from the start of a case a time can be: 3,650 days.
pub const FARTHEST_S: i64 = 3_650 * 86_400;
/// The numbers that no narrower bound holds.
pub const ANY: RangeInclusive<f64> = -1e9..=1e9;
/// How many items most lists have at most.
pub const MOST_ITEMS: usize = 64;

/// Where a value stands. The pointer is put together for an error alone: the look over the whole file comes before any list
/// is counted, and a pointer for each of its values would cost far more than the file is long.
#[derive(Clone, Copy)]
pub struct At<'a> {
    /// The line of the key, or of the item in a list.
    pub line: usize,
    /// What it stands in, and its key or its place there. `None` for the file.
    step: Option<(&'a At<'a>, Step<'a>)>,
}

#[derive(Clone, Copy)]
pub enum Step<'a> {
    Key(&'a str),
    Item(usize),
}

impl<'a> At<'a> {
    /// The file as a whole, for a mistake on `line`.
    pub const fn file(line: usize) -> Self {
        Self { line, step: None }
    }

    /// The field or the item in what stands here.
    pub const fn step(&'a self, step: Step<'a>, line: usize) -> Self {
        let step = Some((self, step));
        Self { line, step }
    }

    fn pointer(&self) -> String {
        let Some((within, step)) = self.step else {
            return String::new();
        };
        let step = match step {
            Step::Key(key) => key.replace('~', "~0").replace('/', "~1"),
            Step::Item(place) => place.to_string(),
        };
        format!("{}/{step}", within.pointer())
    }

    /// The error `name` here.
    pub fn error(&self, name: ErrorName, expected: impl Into<String>) -> CaseError {
        CaseError {
            name,
            pointer: self.pointer(),
            line: self.line,
            expected: expected.into(),
        }
    }
}

/// An object of the file.
#[derive(Clone, Copy)]
pub struct Object<'a> {
    at: At<'a>,
    object: &'a strict_json::Object<'a>,
}

impl<'a> Object<'a> {
    pub const fn new(at: At<'a>, object: &'a strict_json::Object<'a>) -> Self {
        Self { at, object }
    }

    /// Refuses a field that is neither `needed` nor `optional`, and then one that is needed and missing. `elsewhere` are
    /// fields that the format knows in another place. Each is a list of keys with a space between two.
    pub fn has_only(&self, needed: &str, optional: &str, elsewhere: &str) -> Result<(), CaseError> {
        // An empty list has no key, and above all not the empty one.
        let has = |list: &str, key| list.split_whitespace().any(|it| it == key);
        for (key, field) in self.fields() {
            if has(needed, key) || has(optional, key) {
                continue;
            }
            if has(elsewhere, key) {
                return field.refuse(NotAllowed, "no such field here");
            }
            return field.refuse(UnknownField, format!("one of {needed} {optional}"));
        }
        let mut needed = needed.split_whitespace();
        needed.try_for_each(|key| self.need(key).map(drop))
    }

    /// The fields in the order of the file, each with its key.
    pub fn fields(&'a self) -> impl ExactSizeIterator<Item = (&'a str, Field<'a>)> {
        let entries = self.object.entries.iter();
        entries.map(|Entry { line, key, value }| {
            let at = self.at.step(Step::Key(key), *line);
            let value = &value.value;
            (key.as_str(), Field { at, value })
        })
    }

    /// The field `key`, if it is there.
    pub fn get(&'a self, key: &str) -> Option<Field<'a>> {
        let mut fields = self.fields();
        fields.find_map(|(its, field)| (its == key).then_some(field))
    }

    /// The field `key` by `read`, if it is there.
    pub fn maybe<T>(
        &'a self,
        key: &str,
        read: impl FnOnce(Field<'a>) -> Result<T, CaseError>,
    ) -> Result<Option<T>, CaseError> {
        self.get(key).map(read).transpose()
    }

    /// The field `key`, which has to be there.
    pub fn need(&'a self, key: &str) -> Result<Field<'a>, CaseError> {
        let name = match key {
            "unit" | "by_unit" => MissingUnit,
            "part" | "acts_on" => NoPlaceToAct,
            _ => MissingField,
        };
        self.need_or(key, name, &format!("the field {key}"))
    }

    /// The field `key`, or the error `name` where it would be.
    pub fn need_or(
        &'a self,
        key: &str,
        name: ErrorName,
        expected: &str,
    ) -> Result<Field<'a>, CaseError> {
        let missing = || {
            let at = self.at.step(Step::Key(key), self.object.line);
            at.error(name, expected)
        };
        self.get(key).ok_or_else(missing)
    }

    /// A `value` with its `unit`, which is one of `units`. A number lies in `range`.
    pub fn quantity(
        &self,
        units: Option<&[Unit]>,
        range: RangeInclusive<f64>,
    ) -> Result<Quantity, CaseError> {
        self.has_only("value unit", "", "")?;
        let unit = self.need("unit")?.unit(units)?;
        let value = self.need("value")?.amount(unit == Unit::BOOL, range)?;
        Ok(Quantity { value, unit })
    }

    /// `from_s` and `to_s`. It begins from `first` on and before `last`, and ends by `last`.
    pub fn interval(&self, first: i64, last: i64) -> Result<Interval, CaseError> {
        let from = self.need("from_s")?;
        let from_s = from.seconds()?;
        if !(first..last).contains(&from_s) {
            return from.refuse(BadInterval, format!("a start from {first}, below {last}"));
        }
        let to = self.need("to_s")?;
        let to_s = to.seconds_or_null()?;
        if to_s.is_some_and(|to_s| to_s <= from_s || to_s > last) {
            let expected = format!("an end after from_s and at most {last}, or null");
            return to.refuse(BadInterval, expected);
        }
        Ok(Interval { from_s, to_s })
    }
}

/// A value of the file.
#[derive(Clone, Copy)]
pub struct Field<'a> {
    pub at: At<'a>,
    value: &'a Value<'a>,
}

impl<'a> Field<'a> {
    /// Refuses this value with the error `name`.
    pub fn refuse<T>(self, name: ErrorName, expected: impl Into<String>) -> Result<T, CaseError> {
        Err(self.at.error(name, expected))
    }

    /// `found`, or the error for a value of another type or form, or out of its range.
    fn or_wrong<T>(self, found: Option<T>, expected: impl Into<String>) -> Result<T, CaseError> {
        found.ok_or_else(|| self.at.error(BadValue, expected))
    }

    pub fn object(self) -> Result<Object<'a>, CaseError> {
        match self.value {
            Value::Object(object) => Ok(Object::new(self.at, object)),
            _ => self.refuse(BadValue, "an object"),
        }
    }

    /// The items of a list that has as many as `range` says.
    pub fn list(
        &'a self,
        range: RangeInclusive<usize>,
    ) -> Result<impl ExactSizeIterator<Item = Field<'a>>, CaseError> {
        let (least, most) = range.into_inner();
        let items = match self.value {
            Value::List(items) if items.len() >= least => items,
            _ => return self.refuse(BadValue, format!("a list with {least} items or more")),
        };
        if items.len() > most {
            return self.refuse(TooMany, format!("at most {most} items"));
        }
        Ok(items.iter().enumerate().map(|(place, item)| Field {
            at: self.at.step(Step::Item(place), item.line),
            value: &item.value,
        }))
    }

    /// The value, if it is a text.
    pub fn raw_text(self) -> Option<&'a str> {
        match self.value {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }

    /// A text of at most `most` characters that `is` takes and `what` describes.
    pub fn formed(
        self,
        most: usize,
        is: impl Fn(&str) -> bool,
        what: &str,
    ) -> Result<String, CaseError> {
        let fits = |text: &&str| text.chars().count() <= most && is(text);
        let text = self.raw_text().filter(fits).map(str::to_owned);
        self.or_wrong(text, format!("{what}, at most {most} characters"))
    }

    /// A text for people, of at most `most` characters. What counts as one is in [`ErrorName::BadValue`].
    pub fn text(self, most: usize) -> Result<String, CaseError> {
        let is = |text: &str| text::can_be_seen(text) && !text.chars().any(text::is_unsafe);
        self.formed(most, is, "one line that can be seen")
    }

    pub fn id(self) -> Result<String, CaseError> {
        let what = "lower-case letters, digits and single hyphens";
        self.formed(LONGEST_NAME, words::is_id, what)
    }

    /// An id that is none of `ids`, and then is one of them.
    pub fn new_id(self, ids: &mut HashSet<String>) -> Result<String, CaseError> {
        let id = self.id()?;
        match ids.insert(id.clone()) {
            true => Ok(id),
            false => self.refuse(DuplicateId, "an id that this list does not have yet"),
        }
    }

    /// The name of a point in a dictionary. Whether one has it is not asked.
    pub fn point(self) -> Result<String, CaseError> {
        self.formed(LONGEST_NAME, words::is_point, "the point's dictionary name")
    }

    /// What one of the words of `choices` stands for.
    pub fn choice<T: Copy>(self, choices: &[(&str, T)]) -> Result<T, CaseError> {
        let text = self.raw_text();
        let choice = choices.iter().find(|(word, _)| Some(*word) == text);
        let words: Vec<_> = choices.iter().map(|(word, _)| *word).collect();
        self.or_wrong(
            choice.map(|(_, it)| *it),
            format!("one of {}", words.join(", ")),
        )
    }

    pub fn flag(self) -> Result<bool, CaseError> {
        match self.value {
            Value::Boolean(flag) => Ok(*flag),
            _ => self.refuse(BadValue, "true or false"),
        }
    }

    /// A whole number in `range`, read from its digits. One that `N` does not hold is refused and never cut to fit.
    pub fn whole<N>(self, range: RangeInclusive<N>) -> Result<N, CaseError>
    where
        N: TryFrom<i64> + PartialOrd + Display,
    {
        let whole = match self.value {
            Value::Number(number) => number.whole().ok(),
            _ => None,
        };
        let whole = whole.and_then(|whole| N::try_from(whole).ok());
        let expected = format!("a whole number from {} to {}", range.start(), range.end());
        self.or_wrong(whole.filter(|it| range.contains(it)), expected)
    }

    /// A time of the case.
    pub fn seconds(self) -> Result<i64, CaseError> {
        self.whole(-FARTHEST_S..=FARTHEST_S)
    }

    /// A time of the case, or `null` for one that never comes.
    pub fn seconds_or_null(self) -> Result<Option<i64>, CaseError> {
        match self.value {
            Value::Null => Ok(None),
            _ => self.seconds().map(Some),
        }
    }

    pub fn seed(self) -> Result<u32, CaseError> {
        self.whole(0..=u32::MAX)
    }

    pub fn number(self, range: RangeInclusive<f64>) -> Result<f64, CaseError> {
        let number = match self.value {
            Value::Number(number) => number.as_written().parse().ok(),
            _ => None,
        };
        let expected = format!("a number from {} to {}", range.start(), range.end());
        self.or_wrong(number.filter(|it| range.contains(it)), expected)
    }

    /// True or false for the unit `bool`, and a number in `range` for every other.
    pub fn amount(self, is_bool: bool, range: RangeInclusive<f64>) -> Result<Amount, CaseError> {
        match is_bool {
            true => self.flag().map(Amount::State),
            false => self.number(range).map(Amount::Number),
        }
    }

    /// A unit of the format's list, and one of `allowed` if there are such.
    pub fn unit(self, allowed: Option<&[Unit]>) -> Result<Unit, CaseError> {
        let Some(unit) = self.raw_text().and_then(Unit::new) else {
            return self.refuse(UnknownUnit, "a unit of the format's list");
        };
        let Some(allowed) = allowed.filter(|allowed| !allowed.contains(&unit)) else {
            return Ok(unit);
        };
        let mut words: Vec<_> = allowed.iter().map(|unit| unit.as_str()).collect();
        // Of a point that can have any unit, `°C` and `K` stand beside each other and have the same difference.
        words.dedup();
        self.refuse(BadValue, format!("the unit {}", words.join(" or ")))
    }
}
