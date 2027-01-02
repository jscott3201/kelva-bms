//! Why a case is refused.

use std::error::Error;
use std::fmt;

use kelva_base::text;

/// The longest place that is shown to a person, in characters.
const LONGEST_SHOWN: usize = 200;

/// Why a case is refused, and where.
///
/// No text of the file is in it but keys. Of its values only two can be there, as numbers in `expected`: the `step_s` and the
/// `duration_s` of its clock, because other times are held against them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseError {
    /// What is wrong.
    pub name: ErrorName,
    /// The JSON Pointer of the field. One that is missing has the pointer that it would have. It is empty where the file as
    /// a whole is meant, and for [`ErrorName::NotJson`]. Its keys are as the file has them: whoever shows it cleans it, as
    /// the text of this error does.
    pub pointer: String,
    /// The line, from 1: that of the field's key, or of the item in a list. For a field that is missing it is the line on
    /// which the object begins that lacks it, and 1 for a file that was not looked into.
    pub line: usize,
    /// What was expected there, in words for a person.
    pub expected: String,
}

impl fmt::Display for CaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}", self.line)?;
        if !self.pointer.is_empty() {
            write!(f, ", {}", shown(&self.pointer))?;
        }
        write!(f, ": {}: expected {}", self.name, self.expected)
    }
}

impl Error for CaseError {}

/// `text` of a file for a person: cut, and with the number of each character that breaks a line or hides.
pub(crate) fn shown(text: &str) -> String {
    let mut shown = String::new();
    for ch in text.chars().take(LONGEST_SHOWN) {
        match text::is_unsafe(ch) {
            true => shown.extend(ch.escape_unicode()),
            false => shown.push(ch),
        }
    }
    shown
}

macro_rules! names {
    ($($(#[$doc:meta])* $name:ident = $word:literal,)*) => {
        /// What is wrong with a case, by the names that the format has. Those of a label file are not here, nor is
        /// `unknown-reference`, which the format has for two things that this reader does not check.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum ErrorName {
            $($(#[$doc])* $name,)*
        }

        impl ErrorName {
            /// Every name.
            pub const ALL: &[Self] = &[$(Self::$name),*];

            /// Its spelling in the format, such as `bad-value`.
            #[must_use]
            pub const fn word(self) -> &'static str {
                match self {
                    $(Self::$name => $word,)*
                }
            }
        }
    };
}

names! {
    /// There is no regular file at the path, or it cannot be read. Also when the library's dictionaries in this build cannot be
    /// read, which is no mistake of the file.
    CannotRead = "cannot-read",
    /// The file is longer than 1 MiB. Nobody looked into it.
    FileTooLarge = "file-too-large",
    /// A list, the facts of an item or the frames of the case are more than the format takes.
    TooMany = "too-many",
    /// The file is no plain JSON, or a key is there twice. Half of a surrogate pair in a text is one of these, where the
    /// format's reader says `bad-value` with the field.
    NotJson = "not-json",
    /// Another schema, or none.
    WrongSchema = "wrong-schema",
    /// A field that the format does not know, or a key that is longer than any.
    UnknownField = "unknown-field",
    /// A field that has to be there.
    MissingField = "missing-field",
    /// A field that the format knows in another place.
    NotAllowed = "not-allowed",
    /// A simulated case with both of `plant_digest` and `plant_version`, or with neither.
    PlantIdentity = "plant-identity",
    /// A key of a label file, which holds the answers.
    LabelInCase = "label-in-case",
    /// The id of a fault rule in a text or a key.
    NamesARule = "names-a-rule",
    /// A role that is not in the list, which could be somebody's name.
    NamesAPerson = "names-a-person",
    /// A fault or a fix without a place where it can act.
    NoPlaceToAct = "no-place-to-act",
    /// Two faults on one part at the same time.
    OverlappingFaults = "overlapping-faults",
    /// A value without its unit.
    MissingUnit = "missing-unit",
    /// A unit that is not in the format's list.
    UnknownUnit = "unknown-unit",
    /// A value of another type or form, or out of its range.
    ///
    /// Also a text for people with a character that `kelva_base::text` calls unsafe, or with nothing in it that can be seen.
    /// The format's reader asks whether the text is printable, which is not quite the same. Among what passes here alone are a
    /// no-break space and the other wide and narrow spaces (U+2009, U+3000), a soft hyphen, joiners (U+200D), and characters
    /// for private use or without a meaning yet. Among what passes there alone are a variation selector from U+E0100 on and a
    /// text of nothing but fillers (U+2800, U+3164). The two lists are not complete. The address of a dataset is held to this
    /// too, and there only to its form. Nothing acts on these texts.
    BadValue = "bad-value",
    /// An interval that ends before it begins, or lies outside of the time that it may have.
    BadInterval = "bad-interval",
    /// An id, a point or a seer that the list has already.
    DuplicateId = "duplicate-id",
}

impl fmt::Display for ErrorName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.word())
    }
}
