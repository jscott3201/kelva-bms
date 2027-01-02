//! Asks a file that a person wrote for its fields, each by its key and its kind, and has the words for what is wrong with
//! it. `kelva_base::strict_json` reads the text, by the rules of `docs/design/data-and-service-patterns.md`, "File
//! formats". Here a key that nobody asked for and a `null` are refused too.
//!
//! The first mistake of any kind ends it: one of syntax before all others, then a key that is there twice.

use std::fmt;
use std::ops::RangeInclusive;

use kelva_base::strict_json::{self, Bounds, Entry, MistakeKind, Value};

/// What is wrong with a file, and on which line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mistake {
    /// The line, from 1: that of the key, where the mistake is about one.
    pub line: usize,
    /// What is wrong, and with which key unless the text is not JSON there. A key is shown escaped and cut to 60
    /// characters, and a value never.
    pub what: String,
}

impl fmt::Display for Mistake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.what)
    }
}

/// A key with its value.
pub(crate) struct Field<'t>(Entry<'t>);

/// The fields of an object that nobody asked for yet.
pub(crate) struct Object<'t>(strict_json::Object<'t>);

/// The object that a file of at most `most_bytes` holds, with at most `levels` of objects and lists in one another.
///
/// # Errors
///
/// A longer file, which is then not looked at, text that is not UTF-8 or not JSON, anything but one object, more levels,
/// and a key that is there twice.
pub(crate) fn object(bytes: &[u8], most_bytes: usize, levels: u8) -> Result<Object<'_>, Mistake> {
    let bounds = Bounds {
        bytes: most_bytes,
        levels,
        // Only the first is told.
        repeated_keys: 0,
    };
    let document = strict_json::read(bytes, bounds).map_err(|mistake| Mistake {
        line: mistake.line,
        what: words(mistake.kind, bounds),
    })?;
    let object = document.refusing_repeated_keys();
    let object = object.map_err(|again| about(again.line, &again.key, "is there twice"))?;
    Ok(Object(object))
}

/// What is wrong with a text that cannot be read.
fn words(kind: MistakeKind, bounds: Bounds) -> String {
    let what = match kind {
        MistakeKind::TooLong => return format!("the file has more than {} bytes", bounds.bytes),
        MistakeKind::NotUtf8 => return "this is not UTF-8 text".to_owned(),
        MistakeKind::ByteOrderMark => return "the file begins with a byte order mark".to_owned(),
        MistakeKind::Empty | MistakeKind::NotAnObject => {
            return "the file has to be one object".to_owned();
        }
        MistakeKind::TooDeep => {
            let levels = bounds.levels;
            return format!("the file has more than {levels} levels of objects and lists");
        }
        MistakeKind::EndsEarly => "the file ends before the object is closed",
        MistakeKind::BehindTheObject => "something stands behind the object",
        MistakeKind::Comment => "a comment stands here, and JSON has none",
        MistakeKind::CommaAfterTheLast => "a comma stands behind the last entry",
        MistakeKind::CommaMissing => "a comma is missing before this",
        MistakeKind::ColonMissing => "a colon is missing behind a key",
        MistakeKind::KeyIsNoText => "a key has to be a text in double quotation marks",
        MistakeKind::ControlInText => "a text has a control character, such as a line end or a tab",
        MistakeKind::UnknownEscape => "a text has an escape that JSON does not have",
        MistakeKind::HalfOfAPair => "a text has an escape that stands for no character",
        MistakeKind::NumberForm => "a number is not written as JSON writes one",
        MistakeKind::NoValue => "a value has to stand here",
    };
    format!("this is not JSON: {what}")
}

/// A mistake about the key `key`.
fn about(line: usize, key: &str, what: &str) -> Mistake {
    let cut: String = key.chars().take(60).collect();
    let what = format!("{cut:?} {what}");
    Mistake { line, what }
}

impl<'t> Object<'t> {
    /// Takes the field `key`, which has to be there.
    pub(crate) fn take(&mut self, key: &str) -> Result<Field<'t>, Mistake> {
        self.take_if_there(key).ok_or_else(|| Mistake {
            line: self.0.line,
            what: format!("{key:?} is missing in the object that begins here"),
        })
    }

    /// Takes the field `key`, if there is one.
    pub(crate) fn take_if_there(&mut self, key: &str) -> Option<Field<'t>> {
        let place = self.0.entries.iter().position(|entry| entry.key == key)?;
        Some(Field(self.0.entries.remove(place)))
    }

    /// Refuses the first field that nobody took.
    pub(crate) fn end(self) -> Result<(), Mistake> {
        match self.0.entries.into_iter().next() {
            Some(unknown) => Err(Field(unknown).wrong("is no key of this object")),
            None => Ok(()),
        }
    }
}

impl<'t> Field<'t> {
    /// A mistake about this field.
    pub(crate) fn wrong(&self, what: &str) -> Mistake {
        about(self.0.line, &self.0.key, what)
    }

    /// The value as a text of at most `most` bytes.
    pub(crate) fn text(&self, most: usize) -> Result<&str, Mistake> {
        match &self.0.value.value {
            Value::Text(text) if text.len() <= most => Ok(text),
            _ => Err(self.wrong(&format!("has to be a text of at most {most} bytes"))),
        }
    }

    /// The value as a whole number in `range`, read from its digits.
    pub(crate) fn whole_number(&self, range: RangeInclusive<u32>) -> Result<u32, Mistake> {
        let whole = match self.0.value.value {
            Value::Number(number) => number.whole().ok(),
            _ => None,
        };
        let number = whole.and_then(|whole| u32::try_from(whole).ok());
        number.filter(|it| range.contains(it)).ok_or_else(|| {
            let (low, high) = (range.start(), range.end());
            self.wrong(&format!("has to be a whole number from {low} to {high}"))
        })
    }

    /// The value as a number in `range`.
    pub(crate) fn number(&self, range: RangeInclusive<f64>) -> Result<f64, Mistake> {
        let number = match self.0.value.value {
            Value::Number(number) => number.as_written().parse().ok(),
            _ => None,
        };
        number.filter(|it| range.contains(it)).ok_or_else(|| {
            let (low, high) = (range.start(), range.end());
            self.wrong(&format!("has to be a number from {low} to {high}"))
        })
    }

    /// The value as a list of 1 to `most` objects.
    pub(crate) fn objects(self, most: usize) -> Result<Vec<Object<'t>>, Mistake> {
        let wrong = self.wrong(&format!("has to be a list of 1 to {most} objects"));
        let Value::List(values) = self.0.value.value else {
            return Err(wrong);
        };
        if !(1..=most).contains(&values.len()) {
            return Err(wrong);
        }
        let objects = values.into_iter().map(|node| match node.value {
            Value::Object(object) => Some(Object(object)),
            _ => None,
        });
        objects.collect::<Option<_>>().ok_or(wrong)
    }
}
