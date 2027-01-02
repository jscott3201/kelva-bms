//! The canonical form of a document: the one text that stands for a JSON value, and the only one that is
//! digested and stored.
//!
//! Two documents that say the same have the same bytes, whoever wrote them and in whatever order. So one digest
//! names what they say.
//!
//! # The rules
//!
//! They are those of the JSON Canonicalization Scheme, RFC 8785, so that a program in any language can work a
//! digest out again:
//!
//! - Nothing stands between the tokens, and the members of an object are in the order of their keys, compared as
//!   UTF-16. For the ids and field names of the node that is the order of their bytes.
//! - A number is a double, written with the fewest digits that give the same double back: `21.5`, `1` and never
//!   `1.0`, `0` and never `-0`, and with an exponent only below a millionth, as `1e-7`. One that is written with
//!   more digits than a double holds is the nearest double from then on.
//! - In a text only the quotation mark, the backslash and the control characters below U+0020 are escaped, in the
//!   shortest way. Everything else stands as it is, also a character that nobody can see. Cleaning a text is for
//!   whoever takes it from a person or a device: a digest that overlooked a character would name two documents.
//!
//! This module takes less than the scheme does, because each of these would be a second way to say something or
//! would lose it:
//!
//! - **No `null`.** A field that is not set is left out. `serde_json` also makes a `null` of a number that is not
//!   finite, and that does not pass for "not set" here.
//! - **No number beyond [`LARGEST_NUMBER`]**, up to which a double holds every whole number. A larger one is
//!   written as a text.
//! - **No key twice.** Most readers take one of the two and say nothing.
//! - Nothing above the bounds: [`MAX_BYTES`], [`MAX_DEPTH`] and [`MAX_VALUES`].

use std::cell::Cell;
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

use serde::de::{self, DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};

/// The most bytes that a document has, and that the parts of a section have together. A section with 10,000 points needs
/// about a third of them.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;

/// How deep lists and objects may stand in each other. The document itself is the first.
pub const MAX_DEPTH: usize = 32;

/// The most values in a document, and in the parts of a section together, counting every list and object as one too. A
/// section with 10,000 points needs about a third of them.
///
/// A value takes many times the memory of the two bytes that it can have as text, so the length alone is no
/// bound. With this one a document takes at most about 330 MB: that many objects with one member each.
pub const MAX_VALUES: usize = 500_000;

/// The largest number, and with a minus the smallest: 2^53 - 1.
pub const LARGEST_NUMBER: f64 = 9_007_199_254_740_991.0;

/// The canonical text of `document`.
///
/// # Errors
///
/// [`Refused`] when the document has no canonical form. It says nothing of the place then.
pub fn write(document: &Value) -> Result<String, Refused> {
    let mut writer = Writer::up_to(MAX_BYTES);
    match writer.value(document, 0) {
        Ok(()) => Ok(writer.text),
        Err(reason) => Err(Refused { reason, at: None }),
    }
}

/// How deep lists and objects may stand in each other in a row, which is the first of them. It stands in the rows of its
/// record, and those in the document.
pub(crate) const DEPTH_OF_A_ROW: usize = MAX_DEPTH - 2;

/// The canonical text of one row, as it stands in that of its section. One that has more than `most` bytes is
/// [`Reason::TooLong`], and is not written to its end. One that is deeper than `depth` is [`Reason::TooDeep`].
pub(crate) fn write_row(
    fields: &Map<String, Value>,
    most: usize,
    depth: usize,
) -> Result<String, Refused> {
    let mut writer = Writer::up_to(most);
    match writer.object(fields, MAX_DEPTH.saturating_sub(depth)) {
        Ok(()) => Ok(writer.text),
        Err(reason) => Err(Refused { reason, at: None }),
    }
}

/// Some rows of a document, by the name of their record and then by what each is found by. They stay where they are.
pub(crate) type SomeRows<'a> = BTreeMap<&'a str, BTreeMap<&'a str, &'a Value>>;

/// The canonical text of the document that has these rows and no other: what [`write()`] gives for it, with the same bounds
/// and without a copy of a row. With it comes how many values that document has.
pub(crate) fn write_rows(records: SomeRows<'_>) -> Result<(String, usize), Refused> {
    let mut writer = Writer::up_to(MAX_BYTES);
    // The document itself is a value, and so is each record.
    writer.values = 1;
    let record = |writer: &mut Writer, rows: BTreeMap<&str, &Value>, depth| {
        writer.values = one_more(writer.values)?;
        writer.members(rows.into_iter().collect(), depth, Writer::value)
    };
    match writer.members(records.into_iter().collect(), 0, record) {
        Ok(()) => Ok((writer.text, writer.values)),
        Err(reason) => Err(Refused { reason, at: None }),
    }
}

/// Reads a document from a text that need not be canonical, such as a file that a person has edited.
///
/// [`write()`] gives the canonical text of what comes out. That can be longer than this one, as `1e15` is, and then
/// it can be past [`MAX_BYTES`].
///
/// # Errors
///
/// [`Refused`], with the place where the text stopped being a document that can be taken. The work and the memory
/// have a bound, whatever the text is.
pub fn read(text: &str) -> Result<Value, Refused> {
    if text.len() > MAX_BYTES {
        let reason = Reason::TooLong;
        return Err(Refused { reason, at: None });
    }
    let state = State::default();
    let reader = Reader {
        state: &state,
        depth: 0,
    };
    let mut json = serde_json::Deserializer::from_str(text);
    let document = reader.deserialize(&mut json);
    let document = document.and_then(|document| json.end().map(|()| document));
    document.map_err(|error| Refused {
        reason: state.reason.get().unwrap_or(Reason::NotJson),
        at: Some((error.line(), error.column())),
    })
}

struct Writer {
    text: String,
    values: usize,
    /// The most bytes that the text may have.
    most: usize,
}

impl Writer {
    const fn up_to(most: usize) -> Self {
        Self {
            text: String::new(),
            values: 0,
            most,
        }
    }

    /// Whether there is room for so many more bytes.
    fn has_room(&self, bytes: usize) -> Result<(), Reason> {
        if self.text.len() + bytes > self.most {
            return Err(Reason::TooLong);
        }
        Ok(())
    }

    /// Writes `value`, which stands in `depth` lists and objects.
    fn value(&mut self, value: &Value, depth: usize) -> Result<(), Reason> {
        self.values = one_more(self.values)?;
        match value {
            Value::Null => return Err(Reason::Null),
            Value::Bool(yes) => self.text.push_str(if *yes { "true" } else { "false" }),
            Value::Number(number) => self.number(number)?,
            Value::String(text) => self.string(text)?,
            Value::Array(items) => {
                let depth = deeper(depth)?;
                self.text.push('[');
                for (at, item) in items.iter().enumerate() {
                    self.comma(at);
                    self.value(item, depth)?;
                }
                self.text.push(']');
            }
            Value::Object(members) => self.object(members, depth)?,
        }
        self.has_room(0)
    }

    /// Writes an object with these members, which stands in `depth` lists and objects.
    fn object(&mut self, members: &Map<String, Value>, depth: usize) -> Result<(), Reason> {
        // The map has them in the right order only while no crate of the build turns on a feature of
        // serde_json that keeps the order of insertion.
        let members = members.iter().map(|(key, value)| (key.as_str(), value));
        self.members(members.collect(), depth, Self::value)
    }

    /// Like [`object`](Self::object), with members in any order and no key twice. `write` writes what one of them has, and is
    /// told in how many lists and objects that stands.
    fn members<T>(
        &mut self,
        mut members: Vec<(&str, T)>,
        depth: usize,
        write: impl Fn(&mut Self, T, usize) -> Result<(), Reason>,
    ) -> Result<(), Reason> {
        let depth = deeper(depth)?;
        members.sort_by(|(one, _), (other, _)| one.encode_utf16().cmp(other.encode_utf16()));
        self.text.push('{');
        for (at, (key, value)) in members.into_iter().enumerate() {
            self.comma(at);
            self.string(key)?;
            self.text.push(':');
            write(self, value, depth)?;
        }
        self.text.push('}');
        self.has_room(0)
    }

    fn comma(&mut self, at: usize) {
        if at > 0 {
            self.text.push(',');
        }
    }

    fn number(&mut self, number: &Number) -> Result<(), Reason> {
        let number = fitting(number.as_f64().ok_or(Reason::NumberTooLarge)?)?;
        if number == 0.0 {
            // Also for the zero with a minus.
            self.text.push('0');
            return Ok(());
        }
        // The digits are those of serde_json: as few as give the number back, and the even one when two are as
        // near. The standard library takes the upper one then. Only the layout differs from the scheme's.
        let number = Number::from_f64(number).ok_or(Reason::NumberTooLarge)?;
        let text = number.to_string();
        if let Some(whole) = text.strip_suffix(".0") {
            self.text.push_str(whole);
        } else if let Some(digits) = text.strip_suffix("e-6") {
            // The scheme has an exponent from e-7 on.
            let (sign, digits) = digits
                .strip_prefix('-')
                .map_or(("", digits), |it| ("-", it));
            self.text.push_str(sign);
            self.text.push_str("0.00000");
            self.text.extend(digits.chars().filter(|ch| *ch != '.'));
        } else {
            self.text.push_str(&text);
        }
        Ok(())
    }

    fn string(&mut self, text: &str) -> Result<(), Reason> {
        // Each character takes at least the bytes that it has.
        self.has_room(text.len())?;
        self.text.push('"');
        for ch in text.chars() {
            match ch {
                '"' => self.text.push_str("\\\""),
                '\\' => self.text.push_str("\\\\"),
                '\u{8}' => self.text.push_str("\\b"),
                '\t' => self.text.push_str("\\t"),
                '\n' => self.text.push_str("\\n"),
                '\u{c}' => self.text.push_str("\\f"),
                '\r' => self.text.push_str("\\r"),
                '\0'..='\u{1f}' => {
                    self.text.push_str("\\u00");
                    let code = u32::from(ch);
                    let digits = [code / 16, code % 16];
                    let digits = digits.into_iter().filter_map(|it| char::from_digit(it, 16));
                    self.text.extend(digits);
                }
                _ => self.text.push(ch),
            }
        }
        self.text.push('"');
        Ok(())
    }
}

fn one_more(values: usize) -> Result<usize, Reason> {
    if values < MAX_VALUES {
        Ok(values + 1)
    } else {
        Err(Reason::TooManyValues)
    }
}

fn deeper(depth: usize) -> Result<usize, Reason> {
    if depth < MAX_DEPTH {
        Ok(depth + 1)
    } else {
        Err(Reason::TooDeep)
    }
}

/// `number`, when a document can hold it. A whole number that a double does not hold is past the bound also
/// after it was rounded.
fn fitting(number: f64) -> Result<f64, Reason> {
    if number.abs() <= LARGEST_NUMBER {
        Ok(number)
    } else {
        Err(Reason::NumberTooLarge)
    }
}

/// What is known of a text while it is read.
#[derive(Default)]
struct State {
    values: Cell<usize>,
    /// Why the reader gave up. `serde_json` carries only a text to the end.
    reason: Cell<Option<Reason>>,
}

/// Reads one value that stands in `depth` lists and objects.
#[derive(Clone, Copy)]
struct Reader<'a> {
    state: &'a State,
    depth: usize,
}

impl Reader<'_> {
    /// Gives up with the reason of `checked`, if it has one.
    fn take<T, E: de::Error>(self, checked: Result<T, Reason>) -> Result<T, E> {
        checked.map_err(|reason| {
            self.state.reason.set(Some(reason));
            E::custom(reason)
        })
    }

    /// The reader of what stands in this list or object.
    fn inside<E: de::Error>(self) -> Result<Self, E> {
        let depth = self.take(deeper(self.depth))?;
        Ok(Self { depth, ..self })
    }
}

impl<'de> DeserializeSeed<'de> for Reader<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        let values = self.take(one_more(self.state.values.get()))?;
        self.state.values.set(values);
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Reader<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Value, E> {
        self.take(Err(Reason::Null))
    }

    fn visit_bool<E: de::Error>(self, yes: bool) -> Result<Value, E> {
        Ok(Value::Bool(yes))
    }

    fn visit_u64<E: de::Error>(self, number: u64) -> Result<Value, E> {
        self.visit_f64(number as f64)?;
        Ok(number.into())
    }

    fn visit_i64<E: de::Error>(self, number: i64) -> Result<Value, E> {
        self.visit_f64(number as f64)?;
        Ok(number.into())
    }

    fn visit_f64<E: de::Error>(self, number: f64) -> Result<Value, E> {
        let number = fitting(number).map(Number::from_f64);
        let number = self.take(number.and_then(|it| it.ok_or(Reason::NumberTooLarge)))?;
        Ok(Value::Number(number))
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<Value, E> {
        Ok(text.into())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Value, A::Error> {
        let inside = self.inside()?;
        let mut items = Vec::new();
        while let Some(item) = list.next_element_seed(inside)? {
            items.push(item);
        }
        Ok(Value::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<Value, A::Error> {
        let inside = self.inside()?;
        let mut members = Map::new();
        while let Some(key) = object.next_key::<String>()? {
            if members.contains_key(&key) {
                return self.take(Err(Reason::KeyTwice));
            }
            let value = object.next_value_seed(inside)?;
            members.insert(key, value);
        }
        Ok(Value::Object(members))
    }
}

/// A document has no canonical form, or a text is not a document that is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused {
    /// Why.
    pub reason: Reason,
    /// The line and the column in the text, both counted from 1, where the reader gave up. `None` when the
    /// reason is not one of a place.
    pub at: Option<(usize, usize)>,
}

/// Why a document is refused. It never repeats what the document says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// It has more than [`MAX_BYTES`].
    TooLong,
    /// Its lists and objects stand deeper in each other than [`MAX_DEPTH`].
    TooDeep,
    /// It has more than [`MAX_VALUES`].
    TooManyValues,
    /// It has a `null`. A field that is not set is left out.
    Null,
    /// It has a number beyond [`LARGEST_NUMBER`].
    NumberTooLarge,
    /// An object has the same key twice.
    KeyTwice,
    /// The text is no JSON. A number that is not finite is none either.
    NotJson,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "the document has more than {MAX_BYTES} bytes"),
            Self::TooDeep => write!(f, "the document is nested deeper than {MAX_DEPTH}"),
            Self::TooManyValues => write!(f, "the document has more than {MAX_VALUES} values"),
            Self::Null => f.write_str("the document has a null: leave out what is not set"),
            Self::NumberTooLarge => write!(
                f,
                "the document has a number beyond {LARGEST_NUMBER}: write it as a text"
            ),
            Self::KeyTwice => f.write_str("an object of the document has the same key twice"),
            Self::NotJson => f.write_str("the document is no JSON"),
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.reason.fmt(f)?;
        match self.at {
            Some((line, column)) => write!(f, " (line {line}, column {column})"),
            None => Ok(()),
        }
    }
}

impl Error for Refused {}

#[cfg(test)]
mod tests;
