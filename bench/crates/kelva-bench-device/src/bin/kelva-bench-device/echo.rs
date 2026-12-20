//! How the program repeats what a person typed: quoted, short, and without anything a terminal acts on.

/// The most characters of a person's input that a message repeats.
const MOST_CHARACTERS: usize = 40;

/// `text` in quotation marks, cut after [`MOST_CHARACTERS`] characters and with every control
/// character, quotation mark and backslash escaped, so that a terminal shows it and does not obey it.
pub fn echo(text: &str) -> String {
    let mut shown: String = text.chars().take(MOST_CHARACTERS).collect();
    if shown.len() < text.len() {
        shown.push_str("...");
    }
    format!("{:?}", shown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_text_is_repeated_whole_in_quotation_marks() {
        assert_eq!(echo("jump"), "\"jump\"");
        assert_eq!(echo(""), "\"\"");
    }

    #[test]
    fn a_long_text_is_cut_and_says_so() {
        let long = "x".repeat(10_000);
        let shown = echo(&long);
        assert_eq!(shown, format!("\"{}...\"", "x".repeat(MOST_CHARACTERS)));
    }

    #[test]
    fn control_characters_are_escaped_and_never_printed() {
        let shown = echo("\u{1b}]0;title\u{7}\r\n\t\u{0}\"\\");
        assert!(shown.chars().all(|it| !it.is_control()), "{shown}");
        assert!(shown.contains("\\u{1b}"), "{shown}");
    }

    #[test]
    fn a_cut_never_splits_a_character() {
        let shown = echo(&"é".repeat(100));
        assert!(shown.starts_with("\"éé"), "{shown}");
        assert!(shown.ends_with("...\""), "{shown}");
    }
}
