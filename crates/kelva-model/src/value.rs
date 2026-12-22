//! The form of a text that somebody gives.

use kelva_base::text::{can_be_seen, is_unsafe};

/// The most bytes in a text or a name, as in the summary of a revision.
pub const LONGEST_TEXT: usize = crate::revision::MAX_WORDS;

/// Whether `text` is one line of at most `longest` bytes that shows something and hides nothing.
pub(crate) fn is_line(text: &str, longest: usize) -> bool {
    text.len() <= longest && can_be_seen(text) && !text.contains(is_unsafe)
}
