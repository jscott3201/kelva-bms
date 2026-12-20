//! Text that came from the field.
//!
//! Anyone who can configure a device, or pretend to be one, chooses its names, its messages and its
//! text values. So such text is bounded and cleaned once, when it enters, and keeps a type of its
//! own from then on.

use std::sync::Arc;

/// Text from a device or a person, bounded and cleaned: at most [`MAX_LEN`](Self::MAX_LEN) bytes,
/// with no character that breaks a line, moves a cursor, reorders the text around it or cannot be
/// seen.
///
/// Such a character is replaced and never left out: without it the text would be another one, as
/// `"1\n0"` would be `"10"`.
///
/// It is still untrusted: show it as data, marked as such, and never as part of a sentence the node
/// writes. It has no `Display` for that reason.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FieldText {
    text: Arc<str>,
    cut: bool,
}

impl FieldText {
    /// The most bytes a text has after it is cleaned. History keeps as many of a text value.
    pub const MAX_LEN: usize = 256;

    /// Cleans `raw`, and cuts it before the first character that does not fit.
    ///
    /// U+FFFD, the replacement character, stands in place of each control character, line or
    /// paragraph separator, character that sets the direction of text, zero-width space, word
    /// joiner or other invisible operator, byte order mark, tag character and supplementary
    /// variation selector. The zero-width joiner and non-joiner stay, because scripts and emoji need
    /// them. NULs at the end of `raw` are padding and are dropped first.
    ///
    /// It never fails. It reads the padding and the part that it keeps, and nothing between them.
    #[must_use]
    pub fn new(raw: &str) -> Self {
        let mut text = String::new();
        let mut cut = false;
        for ch in raw.trim_end_matches('\0').chars() {
            let ch = if is_unsafe(ch) {
                char::REPLACEMENT_CHARACTER
            } else {
                ch
            };
            if text.len() + ch.len_utf8() > Self::MAX_LEN {
                cut = true;
                break;
            }
            text.push(ch);
        }
        Self {
            text: text.into(),
            cut,
        }
    }

    /// The cleaned text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Whether the text did not fit in [`MAX_LEN`](Self::MAX_LEN) bytes, so that this is only its
    /// beginning.
    #[must_use]
    pub const fn is_cut(&self) -> bool {
        self.cut
    }
}

/// Whether `ch` breaks a line, moves a cursor, reorders the text around it or hides in it.
fn is_unsafe(ch: char) -> bool {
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

#[cfg(test)]
mod tests {
    use std::ops::RangeInclusive;

    use proptest::collection::vec;
    use proptest::prelude::*;

    use super::*;

    /// Every character that is replaced. The list stands here by itself, so that a change of the
    /// code's own list shows.
    const REPLACED: &[RangeInclusive<char>] = &[
        '\0'..='\u{1F}',
        '\u{7F}'..='\u{9F}',
        '\u{061C}'..='\u{061C}',
        '\u{200B}'..='\u{200B}',
        '\u{200E}'..='\u{200F}',
        '\u{2028}'..='\u{202E}',
        '\u{2060}'..='\u{2064}',
        '\u{2066}'..='\u{2069}',
        '\u{FEFF}'..='\u{FEFF}',
        '\u{E0000}'..='\u{E007F}',
        '\u{E0100}'..='\u{E01EF}',
    ];

    fn is_listed(ch: char) -> bool {
        REPLACED.iter().any(|range| range.contains(&ch))
    }

    #[test]
    fn text_is_kept_as_it_is_when_it_is_short_and_plain() {
        for plain in [
            "",
            "Supply fan 1",
            "Zuluft 13 °C",
            "給気温度",
            "👨\u{200D}🔧",
            "می\u{200C}خواهم",
        ] {
            let text = FieldText::new(plain);
            assert_eq!(text.as_str(), plain);
            assert!(!text.is_cut());
        }
    }

    #[test]
    fn exactly_the_listed_characters_are_replaced_out_of_all_there_are() {
        for ch in '\0'..=char::MAX {
            // A character after it, so that a NUL is not padding.
            let text = FieldText::new(&format!("{ch}x"));
            let expected = if is_listed(ch) { '\u{FFFD}' } else { ch };
            let mut found = text.as_str().chars();
            assert_eq!(found.next(), Some(expected), "{ch:?}");
            assert_eq!(found.as_str(), "x", "{ch:?}");
        }
    }

    #[test]
    fn a_replaced_character_keeps_its_place_so_that_no_other_text_comes_out() {
        for (raw, cleaned) in [
            ("1\n0", "1\u{FFFD}0"),
            ("line 1\r\nline 2", "line 1\u{FFFD}\u{FFFD}line 2"),
            ("\u{1b}[2Jfan on", "\u{FFFD}[2Jfan on"),
            ("no\u{202E}ffo", "no\u{FFFD}ffo"),
            ("Fan\u{200B}1", "Fan\u{FFFD}1"),
            ("\u{1}\u{2}", "\u{FFFD}\u{FFFD}"),
        ] {
            let text = FieldText::new(raw);
            assert_eq!(text.as_str(), cleaned, "{raw:?}");
            assert!(!text.is_cut(), "{raw:?}");
        }
    }

    #[test]
    fn nuls_at_the_end_are_padding_and_nuls_elsewhere_are_not() {
        let long = "fan".to_owned() + &"\0".repeat(10_000_000);
        for (raw, cleaned) in [
            ("fan\0\0\0", "fan"),
            (&long, "fan"),
            ("\0\0\0", ""),
            ("fan\0on\0", "fan\u{FFFD}on"),
            ("fan\n\0", "fan\u{FFFD}"),
        ] {
            let text = FieldText::new(raw);
            assert_eq!(text.as_str(), cleaned);
            assert!(!text.is_cut());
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
    fn a_character_across_the_limit_is_left_out_whole_with_all_that_follows() {
        let before = "x".repeat(FieldText::MAX_LEN - 1);
        let text = FieldText::new(&(before.clone() + "°y"));
        assert_eq!(text.as_str(), before);
        assert!(text.is_cut());
    }

    #[test]
    fn a_text_that_only_fits_before_its_characters_are_replaced_is_cut() {
        // Each NUL is one byte, and what stands in its place is three.
        let fits = "\0".repeat(FieldText::MAX_LEN / 3) + "x";
        assert_eq!(FieldText::new(&fits).as_str().len(), FieldText::MAX_LEN);
        assert!(!FieldText::new(&fits).is_cut());

        let grows = "\0".repeat(FieldText::MAX_LEN / 3 + 1) + "x";
        assert!(grows.len() < FieldText::MAX_LEN);
        assert!(FieldText::new(&grows).is_cut());
        assert!(FieldText::new(&grows).as_str().len() <= FieldText::MAX_LEN);
    }

    /// Characters of every length, with many that are replaced and many at the edge of those.
    fn hostile_char() -> impl Strategy<Value = char> {
        let listed = prop::sample::select(REPLACED)
            .prop_flat_map(|range| prop::char::range(*range.start(), *range.end()));
        let beside = prop::sample::select(vec!['\u{200C}', '\u{200D}', '\u{2065}', '\u{FE0F}']);
        prop_oneof![
            2 => listed,
            1 => beside,
            1 => Just('\0'),
            4 => prop::char::range(' ', '~'),
            2 => any::<char>(),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

        #[test]
        fn any_text_comes_out_bounded_clean_and_in_its_order(raw in vec(hostile_char(), 0..300)) {
            let text = FieldText::new(&raw.iter().collect::<String>());
            prop_assert!(text.as_str().len() <= FieldText::MAX_LEN);
            prop_assert!(!text.as_str().chars().any(is_listed));

            // What came out is the beginning of the original, character for character.
            let content = raw.iter().rposition(|&ch| ch != '\0').map_or(0, |last| last + 1);
            let mut original = raw[..content]
                .iter()
                .map(|&ch| if is_listed(ch) { '\u{FFFD}' } else { ch });
            for ch in text.as_str().chars() {
                prop_assert_eq!(Some(ch), original.next());
            }
            // It is all of it, or it says that it is cut and the next character does not fit.
            let next = original.next();
            prop_assert_eq!(text.is_cut(), next.is_some());
            if let Some(next) = next {
                prop_assert!(text.as_str().len() + next.len_utf8() > FieldText::MAX_LEN);
            }
        }
    }
}
