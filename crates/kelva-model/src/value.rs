//! What may stand in a field, and what a row may be found by.
//!
//! Each [record](crate::record) declares both. A [document](crate::document) and a [draft](crate::draft) take any
//! value; [`check`](crate::check) holds the values against these types.

use std::fmt::Display;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::str::FromStr;

use kelva_base::id::{EntityId, EntityKind};
use kelva_base::text::{can_be_seen, is_unsafe};
use serde_json::Value;

use crate::canonical::LARGEST_NUMBER;
use crate::check::Problem;

/// The most bytes in a text or a name, as in the summary of a revision.
pub const LONGEST_TEXT: usize = crate::revision::MAX_WORDS;

/// The most bytes in a word.
pub const LONGEST_WORD: usize = 64;

/// The kinds of entity that are a [scope](ValueType::Scope).
pub const SCOPES: &[EntityKind] = &[
    EntityKind::Site,
    EntityKind::Building,
    EntityKind::Space,
    EntityKind::Equipment,
];

/// What stands in a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueType {
    /// The id of an entity of one of these kinds.
    Id(&'static [EntityKind]),
    /// What a record with this name is found by. One has to be there.
    KeyOf(&'static str),
    /// The part of the site for which something is given: the id of one of [`SCOPES`]. A class of equipment and a role
    /// of points within one are parts too, but nobody has said yet how they are written, so they are a finding of their
    /// own.
    Scope,
    /// A word of a closed list, in lower-case letters, digits and `_`. No list is known here yet, so only the form is
    /// checked.
    Word,
    /// A list of such words, none of them twice. It can be empty.
    Words,
    /// Something to read: one line of at most [`LONGEST_TEXT`] bytes, with something in it that can be seen and no
    /// [unsafe](is_unsafe) character.
    Text,
    /// A whole number that is not negative. The name of the field ends in its unit, as in `ends_utc_us`.
    Whole,
    /// A number, with or without a fraction, from minus [`LARGEST_NUMBER`] to that.
    Number,
    /// An IPv4 address, such as `192.0.2.255`. It has one spelling: the one that the node prints.
    Ipv4,
    /// An IPv4 address and a port, such as `192.0.2.20:47808`. It has one spelling too.
    Ipv4WithPort,
    /// A name out of a register that is not known here, such as the unit `DEG_C` or the object type `analog-input`: at most
    /// [`LONGEST_WORD`] bytes, of letters, digits, `_` and `-`, and a letter first. Only the form is checked.
    RegisterName,
}

/// What a row is found by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyType {
    /// Its own id. This record is where an entity of this kind is, so every [`ValueType::Id`] of the kind has to lead
    /// to one.
    Own(EntityKind),
    /// The id of something else, that the row is about.
    Of(EntityKind),
    /// A name, in the form of a [`ValueType::Text`].
    Name,
}

/// What a value of the right form still says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Says<'a> {
    /// Nothing that would have to be looked up.
    ItIsRight,
    /// Something of a list that is not known here.
    AWord,
    /// The entity with this id.
    Id(EntityKind, &'a str),
    /// The row of the record with this name that is found by this.
    Key(&'static str, &'a str),
}

impl ValueType {
    /// What `value` says, when it has this type.
    pub(crate) fn of(self, value: &Value) -> Result<Says<'_>, Problem> {
        let is_right = |is_right: bool| is_right.then_some(Says::ItIsRight);
        let text = value.as_str();
        let says = match self {
            Self::Id(kinds) => return entity(text.ok_or(Problem::WrongType)?, kinds),
            Self::Scope => return scope(value),
            Self::KeyOf(record) => text.map(|key| Says::Key(record, key)),
            Self::Word => text.filter(|text| is_word(text)).map(|_| Says::AWord),
            Self::Words => value
                .as_array()
                .filter(|words| are_words(words))
                .map(|_| Says::AWord),
            Self::Text => text.and_then(|text| is_right(is_line(text, LONGEST_TEXT))),
            Self::Whole => value.as_f64().and_then(|number| {
                is_right(number.fract() == 0.0 && (0.0..=LARGEST_NUMBER).contains(&number))
            }),
            Self::Number => value
                .as_f64()
                .and_then(|number| is_right(number.abs() <= LARGEST_NUMBER)),
            Self::Ipv4 => text.and_then(|text| is_right(is_as_printed::<Ipv4Addr>(text))),
            Self::Ipv4WithPort => {
                text.and_then(|text| is_right(is_as_printed::<SocketAddrV4>(text)))
            }
            Self::RegisterName => text
                .filter(|text| is_register_name(text))
                .map(|_| Says::AWord),
        };
        says.ok_or(Problem::WrongType)
    }
}

impl KeyType {
    /// What `key` says, when it has this type.
    pub(crate) fn of(self, key: &str) -> Result<Says<'_>, Problem> {
        match self {
            Self::Own(kind) => entity(key, &[kind]).map(|_| Says::ItIsRight),
            Self::Of(kind) => entity(key, &[kind]),
            Self::Name if is_line(key, LONGEST_TEXT) => Ok(Says::ItIsRight),
            Self::Name => Err(Problem::WrongType),
        }
    }
}

fn entity<'a>(text: &'a str, kinds: &[EntityKind]) -> Result<Says<'a>, Problem> {
    let id = text.parse::<EntityId>();
    let kind = id.map_err(|_| Problem::WrongType)?.kind();
    if kinds.contains(&kind) {
        Ok(Says::Id(kind, text))
    } else {
        Err(Problem::WrongKind)
    }
}

/// What `value` says as a scope. The name of a class is a text that does not begin as an id does, and a role within a
/// class takes more than one text to say.
fn scope(value: &Value) -> Result<Says<'_>, Problem> {
    let begins_as_an_id = |text: &str| {
        let start = text.split_once('_').map(|(prefix, _)| prefix);
        start.is_some_and(|prefix| EntityKind::from_prefix(prefix).is_some())
    };
    match value {
        Value::String(text) if !is_line(text, LONGEST_TEXT) => Err(Problem::WrongType),
        Value::String(text) if begins_as_an_id(text) => entity(text, SCOPES),
        Value::String(_) | Value::Object(_) => Err(Problem::ScopeNotKnown),
        _ => Err(Problem::WrongType),
    }
}

/// `text` for somebody to read, to stand in quotation marks: as [`spelled_out`] shows it, and with the quotation mark and
/// the backslash spelled out as well.
pub(crate) fn visible(text: &str) -> String {
    spelled_out(text, &['"', '\\'])
}

/// `text` for somebody to read, with every character spelled out that is [unsafe](is_unsafe) or that
/// [nobody can see](can_be_seen), but for the space, and with these as well. A mark that belongs to the letter before it
/// stays.
///
/// This is the one way in which the crate shows what somebody else wrote. A canonical text needs none beside the hidden
/// ones: it has its own quotation marks, and those that stand inside of them have a backslash before them.
pub(crate) fn spelled_out(text: &str, these: &[char]) -> String {
    let is_plain = |ch: char| {
        let can_be_seen = can_be_seen(ch.encode_utf8(&mut [0; 4]));
        ch == ' ' || can_be_seen && !is_unsafe(ch) && !these.contains(&ch)
    };
    let mut shown = String::with_capacity(text.len());
    for ch in text.chars() {
        if is_plain(ch) {
            shown.push(ch);
        } else {
            shown.extend(ch.escape_default());
        }
    }
    shown
}

/// The name of a record or a field for somebody to read: a word as it is, and everything else in quotation marks.
pub(crate) fn name(text: &str) -> String {
    if is_word(text) {
        text.to_owned()
    } else {
        format!("\"{}\"", visible(text))
    }
}

/// `text`, cut when it is longer than [`LONGEST_TEXT`], with the number of its bytes behind it then. One that was cut before
/// stays as it is.
pub(crate) fn cut(text: &str) -> String {
    let longest = LONGEST_TEXT + "... (18446744073709551615 bytes)".len();
    let was_cut = text.len() <= longest && text.ends_with(" bytes)");
    if text.len() <= LONGEST_TEXT || was_cut {
        return text.to_owned();
    }
    let start = &text[..text.floor_char_boundary(LONGEST_TEXT)];
    format!("{start}... ({} bytes)", text.len())
}

/// Whether `text` is one line of at most `longest` bytes that shows something and hides nothing.
pub(crate) fn is_line(text: &str, longest: usize) -> bool {
    text.len() <= longest && can_be_seen(text) && !text.contains(is_unsafe)
}

pub(crate) fn is_word(text: &str) -> bool {
    let is_inside = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_';
    text.len() <= LONGEST_WORD
        && text.starts_with(|first: char| first.is_ascii_lowercase())
        && text.bytes().all(is_inside)
}

fn is_register_name(text: &str) -> bool {
    let is_inside = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
    text.len() <= LONGEST_WORD
        && text.starts_with(|first: char| first.is_ascii_alphabetic())
        && text.bytes().all(is_inside)
}

/// Whether `text` is a `T` in the spelling that the node prints. Another one, such as a port with a zero before it, would
/// be another text for the same thing, and so a change where nothing changed.
fn is_as_printed<T: FromStr + Display>(text: &str) -> bool {
    text.parse::<T>()
        .is_ok_and(|value| value.to_string() == text)
}

fn are_words(words: &[Value]) -> bool {
    let mut texts: Vec<_> = words.iter().filter_map(Value::as_str).collect();
    texts.retain(|text| is_word(text));
    texts.sort_unstable();
    texts.dedup();
    texts.len() == words.len()
}

#[cfg(test)]
mod tests;
