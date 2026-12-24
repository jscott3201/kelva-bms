//! Reads JSON that a person wrote, by the rules of `docs/design/data-and-service-patterns.md`, "File formats": one
//! object, no key twice, no key that nobody asked for, no `null`, and whole numbers from their digits.
//!
//! It stands in for the reader that comes to `kelva-base` with AIO-1126, and nothing else in the crate reads JSON.
//! Unlike that one it stops at the first mistake of any kind.
//!
//! Whoever reads a file asks for each value by its key and its kind. So a list or an object where none is asked for is
//! refused without looking into it, and a file has no more levels than its reader asks for.

use std::collections::HashSet;
use std::fmt;
use std::ops::RangeInclusive;

use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
use serde_json::value::RawValue;

/// What is wrong with a file, and on which line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mistake {
    /// The line, from 1: that of the key, where the mistake is about one.
    pub line: usize,
    /// The key and what is wrong with it. A key is shown escaped and cut to 60 characters, and a value never.
    pub what: String,
}

impl fmt::Display for Mistake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.what)
    }
}

/// A key with its value as it stands in the text.
pub(crate) struct Field<'t> {
    line: usize,
    key: String,
    value: &'t str,
    whole: &'t str,
}

/// The fields of an object that nobody asked for yet.
pub(crate) struct Object<'t> {
    line: usize,
    fields: Vec<Field<'t>>,
}

/// The object that a file of at most `most` bytes holds.
///
/// # Errors
///
/// More bytes, which are then not looked at, text that is not UTF-8 or not JSON, and anything but one object.
pub(crate) fn object(bytes: &[u8], most: usize) -> Result<Object<'_>, Mistake> {
    let wrong = |line, what: String| Err(Mistake { line, what });
    if bytes.len() > most {
        return wrong(1, format!("the file has more than {most} bytes"));
    }
    let whole = match std::str::from_utf8(bytes) {
        Ok(whole) => whole,
        Err(error) => {
            let before = bytes[..error.valid_up_to()].iter();
            let line = 1 + before.filter(|byte| **byte == b'\n').count();
            return wrong(line, "this is not UTF-8 text".to_owned());
        }
    };
    if whole.starts_with('\u{feff}') {
        return wrong(1, "the file begins with a byte order mark".to_owned());
    }
    if !whole.trim_start().starts_with('{') {
        return wrong(1, "the file has to be one object".to_owned());
    }
    fields_of(whole, whole)
}

/// The fields of the object `text`, which is a piece of `whole`.
fn fields_of<'t>(whole: &'t str, text: &'t str) -> Result<Object<'t>, Mistake> {
    let begins = line_of(whole, text);
    let entries: Entries<'t> = serde_json::from_str(text).map_err(|error| {
        let said = error.to_string();
        // Its own line counts from the beginning of `text`.
        let reason = said.split(" at line ").next().unwrap_or_default();
        Mistake {
            line: begins + error.line().saturating_sub(1),
            what: format!("this is not JSON: {reason}"),
        }
    })?;
    let mut fields: Vec<Field<'t>> = Vec::new();
    let mut keys = HashSet::new();
    let mut line = begins;
    let mut counted = text;
    for (key, value) in entries.0 {
        // Counted on from the key before, so that a file of many keys is not read again for each.
        line += line_of(counted, key.get()) - 1;
        counted = from(counted, key.get());
        let Ok(key) = serde_json::from_str::<String>(key.get()) else {
            let what = "a key has an escape that stands for no character".to_owned();
            return Err(Mistake { line, what });
        };
        let field = Field {
            line,
            key,
            value: value.get(),
            whole,
        };
        if !keys.insert(field.key.clone()) {
            return Err(field.wrong("is there twice"));
        }
        fields.push(field);
    }
    Ok(Object {
        line: begins,
        fields,
    })
}

/// `whole` from where `part`, a piece of it, begins.
fn from<'t>(whole: &'t str, part: &str) -> &'t str {
    &whole[part.as_ptr() as usize - whole.as_ptr() as usize..]
}

/// The line of `whole` on which `part`, a piece of it, begins.
fn line_of(whole: &str, part: &str) -> usize {
    let before = &whole[..whole.len() - from(whole, part).len()];
    1 + before.matches('\n').count()
}

impl<'t> Object<'t> {
    /// Takes the field `key`, which has to be there.
    pub(crate) fn take(&mut self, key: &str) -> Result<Field<'t>, Mistake> {
        self.take_if_there(key).ok_or_else(|| Mistake {
            line: self.line,
            what: format!("{key:?} is missing in the object that begins here"),
        })
    }

    /// Takes the field `key`, if there is one.
    pub(crate) fn take_if_there(&mut self, key: &str) -> Option<Field<'t>> {
        let place = self.fields.iter().position(|field| field.key == key)?;
        Some(self.fields.remove(place))
    }

    /// Refuses the first field that nobody took.
    pub(crate) fn end(self) -> Result<(), Mistake> {
        match self.fields.first() {
            Some(unknown) => Err(unknown.wrong("is no key of this object")),
            None => Ok(()),
        }
    }
}

impl<'t> Field<'t> {
    /// A mistake about this field.
    pub(crate) fn wrong(&self, what: &str) -> Mistake {
        let cut: String = self.key.chars().take(60).collect();
        Mistake {
            line: self.line,
            what: format!("{cut:?} {what}"),
        }
    }

    /// The value as a text of at most `most` bytes.
    pub(crate) fn text(&self, most: usize) -> Result<String, Mistake> {
        let text = serde_json::from_str::<String>(self.value);
        if text.is_err() && self.value.starts_with('"') {
            return Err(self.wrong("has an escape that stands for no character"));
        }
        let text = text.ok().filter(|text| text.len() <= most);
        text.ok_or_else(|| self.wrong(&format!("has to be a text of at most {most} bytes")))
    }

    /// The value as a whole number in `range`, read from its digits.
    pub(crate) fn whole_number(&self, range: RangeInclusive<u32>) -> Result<u32, Mistake> {
        let digits = self.value.bytes().all(|byte| byte.is_ascii_digit());
        let number = digits.then(|| self.value.parse().ok()).flatten();
        number.filter(|it| range.contains(it)).ok_or_else(|| {
            let (low, high) = (range.start(), range.end());
            self.wrong(&format!("has to be a whole number from {low} to {high}"))
        })
    }

    /// The value as a number in `range`.
    pub(crate) fn number(&self, range: RangeInclusive<f64>) -> Result<f64, Mistake> {
        // The text is a value of JSON, so nothing but a number of JSON begins like this.
        let is_number = self
            .value
            .starts_with(|it: char| it == '-' || it.is_ascii_digit());
        let number = is_number.then(|| self.value.parse().ok()).flatten();
        number.filter(|it| range.contains(it)).ok_or_else(|| {
            let (low, high) = (range.start(), range.end());
            self.wrong(&format!("has to be a number from {low} to {high}"))
        })
    }

    /// The value as a list of 1 to `most` objects.
    pub(crate) fn objects(&self, most: usize) -> Result<Vec<Object<'t>>, Mistake> {
        let list = serde_json::from_str::<Vec<&'t RawValue>>(self.value).unwrap_or_default();
        let are_objects = list.iter().all(|entry| entry.get().starts_with('{'));
        if !are_objects || !(1..=most).contains(&list.len()) {
            return Err(self.wrong(&format!("has to be a list of 1 to {most} objects")));
        }
        let objects = list.iter().map(|entry| fields_of(self.whole, entry.get()));
        objects.collect()
    }
}

/// The keys and values of an object in the order of the text, a key that is there twice both times.
struct Entries<'t>(Vec<(&'t RawValue, &'t RawValue)>);

impl<'de> Deserialize<'de> for Entries<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Keep;
        impl<'de> Visitor<'de> for Keep {
            type Value = Entries<'de>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(Entries(entries))
            }
        }
        deserializer.deserialize_map(Keep)
    }
}
