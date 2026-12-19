//! Text that came from the field.
//!
//! Anyone who can configure a device, or pretend to be one, chooses its names, its messages and its
//! text values. So such text is bounded and cleaned once, when it enters, and keeps a type of its
//! own from then on.

use std::sync::Arc;

/// Text from a device or a person, bounded and cleaned: at most [`MAX_LEN`](Self::MAX_LEN) bytes,
/// with no character that breaks a line, moves a cursor or reorders the text around it.
///
/// It is still untrusted: show it as data, marked as such, and never as part of a sentence the node
/// writes. It has no `Display` for that reason.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FieldText {
    text: Arc<str>,
    cut: bool,
}

impl FieldText {
    /// The most bytes of the original that are read and kept. History keeps as many of a text
    /// value.
    pub const MAX_LEN: usize = 256;

    /// Takes the first [`MAX_LEN`](Self::MAX_LEN) bytes of `raw`, less a character that would be
    /// split there, and removes the control characters, the line and paragraph separators and the
    /// characters that set the direction of text.
    ///
    /// It never fails, and its cost does not grow with the length of `raw`.
    #[must_use]
    pub fn new(raw: &str) -> Self {
        let kept = &raw[..raw.floor_char_boundary(Self::MAX_LEN)];
        let text: String = kept.chars().filter(|&ch| !is_unsafe(ch)).collect();
        Self {
            text: text.into(),
            cut: kept.len() < raw.len(),
        }
    }

    /// The cleaned text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Whether the original was longer than [`MAX_LEN`](Self::MAX_LEN) bytes, so that this is only
    /// its beginning.
    #[must_use]
    pub const fn is_cut(&self) -> bool {
        self.cut
    }
}

/// Whether `ch` breaks a line, moves a cursor or reorders the text around it.
fn is_unsafe(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            // The marks, embeddings, overrides and isolates of bidirectional text, and the line and
            // paragraph separators.
            '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        )
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn text_is_kept_as_it_is_when_it_is_short_and_plain() {
        for plain in [
            "",
            "Supply fan 1",
            "Zuluft 13 °C",
            "給気温度",
            "👨\u{200D}🔧",
        ] {
            let text = FieldText::new(plain);
            assert_eq!(text.as_str(), plain);
            assert!(!text.is_cut());
        }
    }

    #[test]
    fn control_and_direction_characters_are_removed() {
        for (raw, cleaned) in [
            ("fan\0\0\0", "fan"),
            ("\u{1b}[2Jfan \u{1b}[31mon", "[2Jfan [31mon"),
            ("line 1\r\nline 2\tend\u{7f}\u{85}", "line 1line 2end"),
            ("no\u{202E}ffo\u{202C}", "noffo"),
            (
                "a\u{2028}b\u{2029}c\u{2066}d\u{2069}e\u{200F}f\u{061C}g",
                "abcdefg",
            ),
            ("\0\u{1}\u{2}", ""),
        ] {
            let text = FieldText::new(raw);
            assert_eq!(text.as_str(), cleaned, "{raw:?}");
            assert!(!text.is_cut(), "{raw:?}");
        }
    }

    #[test]
    fn the_first_byte_past_the_limit_is_cut_and_the_text_says_so() {
        let longest = "x".repeat(FieldText::MAX_LEN);
        assert_eq!(FieldText::new(&longest).as_str(), longest);
        assert!(!FieldText::new(&longest).is_cut());

        let longer = longest.clone() + "y";
        assert_eq!(FieldText::new(&longer).as_str(), longest);
        assert!(FieldText::new(&longer).is_cut());
    }

    #[test]
    fn a_character_across_the_limit_is_left_out_whole() {
        let before = "x".repeat(FieldText::MAX_LEN - 1);
        let text = FieldText::new(&(before.clone() + "°"));
        assert_eq!(text.as_str(), before);
        assert!(text.is_cut());
    }

    #[test]
    fn a_long_run_of_control_characters_is_cut_and_not_searched_for_text() {
        let text = FieldText::new(&("\0".repeat(10_000_000) + "fan"));
        assert_eq!(text.as_str(), "");
        assert!(text.is_cut());
    }

    proptest! {
        #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

        #[test]
        fn any_text_comes_out_bounded_clean_and_the_same_when_taken_again(raw in "(?s).{0,600}") {
            let text = FieldText::new(&raw);
            prop_assert!(text.as_str().len() <= FieldText::MAX_LEN);
            prop_assert!(!text.as_str().chars().any(is_unsafe));
            prop_assert_eq!(text.is_cut(), raw.len() > FieldText::MAX_LEN);
            let again = FieldText::new(text.as_str());
            prop_assert_eq!(again.as_str(), text.as_str());
        }
    }
}
