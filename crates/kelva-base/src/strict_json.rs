//! The one reader for JSON that a person wrote, such as a file that somebody edits by hand.
//!
//! It gives every key and every value with its line, and every key that is there twice. It takes plain JSON (RFC 8259) in
//! UTF-8 and nothing beside it: no comment, no comma after the last entry, no byte order mark. The text is one object.
//! Whoever reads a file asks the tree for its keys and finds the words for what is wrong, so there is no sentence for a
//! person here.
//!
//! What a program of ours wrote is not for this reader: that is read with `serde_json`.
//!
//! ```
//! use kelva_base::strict_json::{self, Bounds, MistakeKind, Value};
//!
//! let bounds = Bounds { bytes: 1024, levels: 2, repeated_keys: 10 };
//! let text = b"{\n  \"site\": \"Town hall\",\n  \"floors\": 4\n}\n";
//! let object = strict_json::read(text, bounds).unwrap().refusing_repeated_keys().unwrap();
//! let floors = &object.entries[1];
//! assert_eq!((floors.line, floors.key.as_str()), (3, "floors"));
//! let Value::Number(number) = floors.value.value else { panic!("no number") };
//! assert_eq!(number.whole(), Ok(4));
//!
//! let mistake = strict_json::read(b"{\n  \"floors\": 4,\n}\n", bounds).unwrap_err();
//! assert_eq!((mistake.line, mistake.kind), (2, MistakeKind::CommaAfterTheLast));
//! ```
//!
//! # Hostile text
//!
//! The caller names [`Bounds`], and a text costs time and memory in proportion to its length. The worst text of 256 KiB that
//! was tried took 23 MiB. The reader calls itself for each level, and a stack that is used up ends the process. So no caller
//! can ask for more than 255 levels, which fit into the 2 MiB of stack that a thread has, both to read and to free. A level
//! past the bound is refused before the reader goes into it.
//!
//! No mistake and no debug form holds a value of the text. A key may be in one, as it stands in the text: whoever shows it
//! to a person cleans and cuts it.
//!
//! # Which mistake is told
//!
//! 1. The length. A text that is too long is not looked into.
//! 2. Whether the whole text is UTF-8, so this is told of a text with a mistake of syntax too. A character that is only cut
//!    off at the end of the text is not meant: what stands before it is read as any text that ends too early.
//! 3. A byte order mark at the front.
//! 4. The first mistake of syntax, or the first level past the bound, whichever comes first in the bytes. The reader stops
//!    there, because a guess at what was meant could hide the next mistake. Then no key that is there twice is told.
//!
//! A line ends at a line feed. So `\r\n` ends one, and `\r` alone ends none.
//!
//! The rules are in `docs/design/data-and-service-patterns.md`, "File formats" (AIO-1293).

use std::fmt;

mod scanner;
#[cfg(test)]
mod tests;

/// What a caller takes.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    /// The longest text, in bytes.
    pub bytes: usize,
    /// How deep objects and lists stand in one another. The outermost object is the first level, so 0 takes nothing.
    pub levels: u8,
    /// How many keys that are there twice are told. The rest is counted.
    pub repeated_keys: usize,
}

/// Why a text cannot be read, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mistake {
    /// The line, from 1. It is 1 for a text that is too long or empty.
    pub line: usize,
    /// What is wrong there.
    pub kind: MistakeKind,
}

/// What is wrong with a text. The list is closed, so that a caller who has words for each kind does not compile when one is
/// added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MistakeKind {
    /// The text is longer than the bound, and nobody looked into it.
    TooLong,
    /// A byte that is no UTF-8.
    NotUtf8,
    /// The text begins with a byte order mark.
    ByteOrderMark,
    /// There is nothing in the text but spaces, tabs and line ends.
    Empty,
    /// The text begins with something else than `{`. A `#` at the front is mostly a file in another format.
    NotAnObject,
    /// The text begins with `{` and ends before that object is closed. The line is the one in which the text ends.
    EndsEarly,
    /// Something stands behind the object.
    BehindTheObject,
    /// An object or a list begins one level past the bound.
    TooDeep,
    /// `//`, `/*` or `#` where no text is open. At the very front `#` is [`NotAnObject`](Self::NotAnObject).
    Comment,
    /// A comma with `}` or `]` after it. The line is that of the comma.
    CommaAfterTheLast,
    /// Something else than a comma or the end of the object or the list stands behind an entry.
    CommaMissing,
    /// There is no `:` after a key.
    ColonMissing,
    /// Something else than a text in double quotation marks stands where a key has to be.
    KeyIsNoText,
    /// A line end, a tab or another control character inside a text.
    ControlInText,
    /// An escape that JSON does not have, such as `\x`.
    UnknownEscape,
    /// An escape that stands for no character: half of a surrogate pair.
    HalfOfAPair,
    /// A number in another form than JSON has, such as `007`, `1.` or `2026-12-19`.
    NumberForm,
    /// Something that begins no value, or nothing, stands where a value has to be.
    NoValue,
}

/// What a text holds: its object, and the keys in it that are there twice.
///
/// The two are never apart. Whoever wants the object either refuses a text with such a key, or is given the list of them.
#[derive(Debug)]
pub struct Document<'t> {
    object: Object<'t>,
    /// The first one, which is also known where the bound takes none into the list.
    first_repeated: Option<RepeatedKey>,
    repeated: RepeatedKeys,
}

impl<'t> Document<'t> {
    /// The object, when no key of it is there twice, at any level.
    ///
    /// # Errors
    ///
    /// The first key that was there before.
    pub fn refusing_repeated_keys(self) -> Result<Object<'t>, RepeatedKey> {
        self.first_repeated.map_or(Ok(self.object), Err)
    }

    /// The object with the first value of each key, and the keys that came again.
    pub fn with_repeated_keys(self) -> (Object<'t>, RepeatedKeys) {
        (self.object, self.repeated)
    }
}

/// The keys that were there before in the same object, in the order of the text. Two keys are the same when they are so after
/// their escapes are read.
#[derive(Debug, Default)]
pub struct RepeatedKeys {
    /// Each time that such a key came again, up to the bound of the caller. One that stands inside the value of another is
    /// told too, and behind it.
    pub told: Vec<RepeatedKey>,
    /// How many came after those.
    pub not_told: usize,
}

/// A key that was there before in the same object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepeatedKey {
    /// The line of the key that came again.
    pub line: usize,
    /// The key, after its escapes are read.
    pub key: String,
}

/// An object of the text.
#[derive(Debug)]
pub struct Object<'t> {
    /// The line of its `{`.
    pub line: usize,
    /// Its entries in the order of the text, without those whose key was there before.
    pub entries: Vec<Entry<'t>>,
}

/// A key with its value.
#[derive(Debug)]
pub struct Entry<'t> {
    /// The line of the key.
    pub line: usize,
    /// The key, after its escapes are read.
    pub key: String,
    /// What stands behind the colon.
    pub value: Node<'t>,
}

/// A value with its line.
#[derive(Debug)]
pub struct Node<'t> {
    /// The line on which the value begins.
    pub line: usize,
    /// The value.
    pub value: Value<'t>,
}

/// A value of the text. Its debug form names the kind alone, never what stands in the text.
pub enum Value<'t> {
    /// `null`, which is a value and never a field left out.
    Null,
    /// `true` or `false`.
    Boolean(bool),
    /// A number, which nobody has converted yet.
    Number(Number<'t>),
    /// A text, after its escapes are read.
    Text(String),
    /// The values of a list.
    List(Vec<Node<'t>>),
    /// An object.
    Object(Object<'t>),
}

impl fmt::Debug for Value<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Null => "Null",
            Self::Boolean(_) => "Boolean",
            Self::Number(_) => "Number",
            Self::Text(_) => "Text",
            Self::List(_) => "List",
            Self::Object(_) => "Object",
        })
    }
}

/// A number with its digits as they stand in the text. Its debug form does not show them.
#[derive(Clone, Copy)]
pub struct Number<'t>(&'t str);

impl<'t> Number<'t> {
    /// The number as it stands in the text, which has the form that JSON gives a number. It can be far out of range of any
    /// type, such as `1e999`.
    pub fn as_written(self) -> &'t str {
        self.0
    }

    /// The whole number, read from its digits and never by way of a double. `-0` is 0.
    ///
    /// # Errors
    ///
    /// A fraction or an exponent, also where the value would be whole as in `2.0` and `2e0`, and a whole number that an `i64`
    /// does not hold.
    pub fn whole(self) -> Result<i64, NotWhole> {
        if self.0.contains(['.', 'e', 'E']) {
            return Err(NotWhole::FractionOrExponent);
        }
        // The form is known, so nothing but its size can be wrong.
        self.0.parse().map_err(|_| NotWhole::OutOfRange)
    }
}

impl fmt::Debug for Number<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Number")
    }
}

/// Why a number is not given as a whole one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotWhole {
    /// It has a fraction or an exponent.
    FractionOrExponent,
    /// It is a whole number, too large or too small for an `i64`.
    OutOfRange,
}

/// Reads a text that holds one object.
///
/// # Errors
///
/// The first [`Mistake`], in the order that the [module](self) names. A key that is there twice is none: the [`Document`]
/// tells of it.
pub fn read(bytes: &[u8], bounds: Bounds) -> Result<Document<'_>, Mistake> {
    if bytes.len() > bounds.bytes {
        let kind = MistakeKind::TooLong;
        return Err(Mistake { line: 1, kind });
    }
    scanner::document(bytes, bounds)
}
