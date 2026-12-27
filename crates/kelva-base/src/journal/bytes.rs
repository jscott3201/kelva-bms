//! The bytes that the hash of an entry covers.
//!
//! A checker outside the node has to work out the same, so nothing here may depend on how the node holds an
//! entry. They are, in this order:
//!
//! 1. The columns of the entry in `base_journal`, without `hash`, in the order of the table. Each value begins
//!    with one byte: 0 when it is missing, and nothing follows. 1 when it is there, and then come its length in
//!    bytes, as an unsigned 64-bit number with the highest byte first, and its bytes.
//! 2. The number of its rows in `base_journal_subject`, in the form of a length and with nothing before it.
//! 3. The id and the kind of each of those rows, as values, ordered by the bytes of the id.
//!
//! An integer or a boolean is 8 bytes, signed, with the highest byte first. A text is its UTF-8 bytes, and a blob
//! is as it is.

use std::borrow::Cow;

use rusqlite::ToSql;
use rusqlite::types::{Assign, Null};

use super::entry::Subject;

/// How many columns the hash covers.
pub(super) const COVERED: usize = 23;

/// One value of a row. What is hashed is what is stored, because both are made from this. It has no debug form,
/// because it can be the name of a person.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Value<'a> {
    /// Not the same as an empty text.
    Missing,
    Integer(i64),
    Text(Cow<'a, str>),
    Blob(&'a [u8]),
}

impl Value<'_> {
    /// The number. `None` for anything else.
    pub(super) const fn integer(&self) -> Option<i64> {
        match self {
            Self::Integer(number) => Some(*number),
            Self::Missing | Self::Text(_) | Self::Blob(_) => None,
        }
    }

    /// The text. `None` for anything else.
    pub(super) fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Missing | Self::Integer(_) | Self::Blob(_) => None,
        }
    }

    /// The text, and `None` for a value that is missing or is none.
    pub(super) fn into_text(self) -> Option<String> {
        match self {
            Self::Text(text) => Some(text.into_owned()),
            Self::Missing | Self::Integer(_) | Self::Blob(_) => None,
        }
    }
}

impl From<i64> for Value<'_> {
    fn from(number: i64) -> Self {
        Self::Integer(number)
    }
}

impl From<bool> for Value<'_> {
    fn from(is_so: bool) -> Self {
        Self::Integer(is_so.into())
    }
}

impl<'a> From<&'a str> for Value<'a> {
    fn from(text: &'a str) -> Self {
        Self::Text(text.into())
    }
}

impl From<String> for Value<'_> {
    fn from(text: String) -> Self {
        Self::Text(text.into())
    }
}

impl<'a> From<&'a [u8; 32]> for Value<'a> {
    fn from(digest: &'a [u8; 32]) -> Self {
        Self::Blob(digest)
    }
}

impl<'a, T: Into<Self>> From<Option<T>> for Value<'a> {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Missing, Into::into)
    }
}

impl ToSql for Value<'_> {
    fn to_sql(&self, place: Assign<'_>) -> rusqlite::Result<()> {
        match self {
            Self::Missing => Null.to_sql(place),
            Self::Integer(number) => number.to_sql(place),
            Self::Text(text) => text.to_sql(place),
            Self::Blob(bytes) => bytes.to_sql(place),
        }
    }
}

/// The bytes of an entry with these columns and these rows in the side table. The rows are in the order of the bytes
/// of their ids.
pub(super) fn of(columns: &[Value<'_>; COVERED], others: &[Subject]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for value in columns {
        push(&mut bytes, value);
    }
    push_length(&mut bytes, others.len());
    for other in others {
        push(&mut bytes, &other.id().into());
        push(&mut bytes, &other.kind().into());
    }
    bytes
}

fn push(bytes: &mut Vec<u8>, value: &Value<'_>) {
    let number;
    let value = match value {
        Value::Missing => return bytes.push(0),
        Value::Integer(integer) => {
            number = integer.to_be_bytes();
            number.as_slice()
        }
        Value::Text(text) => text.as_bytes(),
        Value::Blob(blob) => blob,
    };
    bytes.push(1);
    push_length(bytes, value.len());
    bytes.extend_from_slice(value);
}

fn push_length(bytes: &mut Vec<u8>, length: usize) {
    // No platform of the node has a wider length.
    let length = u64::try_from(length).unwrap_or(u64::MAX);
    bytes.extend_from_slice(&length.to_be_bytes());
}
