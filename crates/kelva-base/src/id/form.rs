//! What has the form of an id, whether it is one or not.

use super::{PREFIX_LEN, ulid};

/// Whether `byte` is one of the 32 characters that a ULID is written with: an ASCII digit, or an ASCII lower-case letter
/// other than `i`, `l`, `o` and `u`.
#[must_use]
pub fn is_ulid_character(byte: u8) -> bool {
    ulid::ALPHABET.contains(&byte)
}

/// The first piece of `text` that has the form of an id. `None` when there is none.
///
/// The text is cut at every character that is not an ASCII lower-case letter, an ASCII digit or `_`. A piece has the form
/// when it is two ASCII lower-case letters, `_` and 26 [characters of a ULID](is_ulid_character), and nothing more.
///
/// That is less than [parsing](super::EntityId) asks for, on purpose. The register of the prefixes is not asked, and
/// neither is whether the 26 characters are more than 128 bits. So the answer for a text never changes, whatever kinds of
/// entity there will be, and what is stored can depend on it.
///
/// The work grows with the length of the text and nothing else. It never fails.
#[must_use]
pub fn first_by_form(text: &str) -> Option<&str> {
    let is_cut = |ch: char| !(ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_');
    text.split(is_cut).find(|piece| has_the_form(piece))
}

fn has_the_form(piece: &str) -> bool {
    let Some((prefix, rest)) = piece.as_bytes().split_at_checked(PREFIX_LEN) else {
        return false;
    };
    let Some((b'_', ulid)) = rest.split_first() else {
        return false;
    };
    prefix.iter().all(u8::is_ascii_lowercase)
        && ulid.len() == ulid::LEN
        && ulid.iter().copied().all(is_ulid_character)
}
