//! The classes of the characters in a text that somebody else wrote: a device, a person or another program.
//!
//! This is the one list of each. `FieldText` in `kelva-points` replaces what is [unsafe](is_unsafe), and its tests hold
//! the whole list a second time.

/// Whether `ch` breaks a line, moves a cursor, reorders the text around it or hides in it.
#[must_use]
pub fn is_unsafe(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            // Marks, embeddings, overrides and isolates of bidirectional text, with the line and
            // paragraph separators among them.
            '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
            // The zero-width space, the word joiner and the invisible operators, and the byte order
            // mark.
            | '\u{200B}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}'
            // Tags, and the variation selectors that can carry hidden bytes.
            | '\u{E0000}'..='\u{E007F}' | '\u{E0100}'..='\u{E01EF}'
        )
}

/// Whether `text` has a character that shows something by itself. What stands for a [replaced](is_unsafe) one does not.
#[must_use]
pub fn can_be_seen(text: &str) -> bool {
    let is_blank = |ch: char| {
        ch.is_whitespace()
            || matches!(
                ch,
                // What stands for a character that was replaced.
                char::REPLACEMENT_CHARACTER
                // Soft hyphen, joiners, fillers and blanks of several scripts, and variation selectors.
                | '\u{AD}' | '\u{34F}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}'
                | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}' | '\u{2060}'..='\u{206F}'
                | '\u{2800}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FFA0}' | '\u{FFF0}'..='\u{FFFB}'
                // Controls of shorthand and music, and the block that Unicode keeps for such characters.
                | '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}' | '\u{E0000}'..='\u{E0FFF}'
            )
    };
    !text.chars().all(is_blank)
}
