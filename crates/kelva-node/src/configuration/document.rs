//! From the bytes of a file to a TOML document whose size and depth have a bound.

use std::ops::Range;

use kelva_points::text::FieldText;
use toml::de::DeTable;
use toml_parser::Source;
use toml_parser::lexer::TokenKind;

use super::finding::{Findings, LONGEST_SHOWN, Place, Problem};

/// The longest file that the node takes, in bytes. [`MAX_POINTS`](super::MAX_POINTS) with everything around
/// them need about 80,000. It also bounds the memory of the check, which is about 350 times as much for the
/// worst file there is.
pub const MAX_BYTES: usize = 128 * 1024;

/// How deep lists and tables stand in one another within a line of the file, and how many parts a dotted
/// key has. The sample in the guide needs 2 of each.
///
/// The parser has a limit of 80 for each of the two, which is none for both together: a key of 80 parts in
/// each of 80 tables makes 6,400 levels, and dropping those overflows the stack of a thread.
const DEEPEST: usize = 8;

/// Where the lines of a text begin.
#[derive(Debug)]
pub(super) struct Lines(Vec<usize>);

impl Lines {
    fn of(text: &str) -> Self {
        let after_each = text.bytes().enumerate().filter(|&(_, byte)| byte == b'\n');
        Self(
            std::iter::once(0)
                .chain(after_each.map(|(at, _)| at + 1))
                .collect(),
        )
    }

    /// The text from the beginning of a line on. A search from the first line would take too long for a file
    /// with a mistake in each.
    fn begin<'t>(&self, text: &'t str, line: usize) -> &'t str {
        let begin = self.0.get(line - 1).copied().unwrap_or(text.len());
        &text[begin..]
    }

    /// The line, counted from 1, that holds the byte at this offset.
    pub(super) fn at(&self, offset: usize) -> usize {
        self.0.partition_point(|&begin| begin <= offset).max(1)
    }
}

/// Reads the document, or finds why there is none.
pub(super) fn read<'t>(file: &'t [u8], findings: &Findings) -> Option<(DeTable<'t>, Lines)> {
    let add = |line, problem| {
        let key = String::new();
        findings.add(&Place { line, key }, problem);
    };
    let refuse = |line, problem| {
        add(line, problem);
        None
    };
    if file.len() > MAX_BYTES {
        return refuse(1, Problem::TooLarge);
    }
    let text = match std::str::from_utf8(file) {
        Ok(text) => text,
        Err(error) => {
            let before = &file[..error.valid_up_to()];
            let line = 1 + before.iter().filter(|&&byte| byte == b'\n').count();
            return refuse(line, Problem::NotUtf8);
        }
    };
    // The parser skips one without a word. Another tool may take it for a part of the first key.
    if text.starts_with('\u{FEFF}') {
        return refuse(1, Problem::ByteOrderMark);
    }
    let lines = Lines::of(text);
    if let Some(offset) = too_deep(text) {
        return refuse(lines.at(offset), Problem::TooDeep);
    }
    let (document, errors) = DeTable::parse_recoverable(text);
    if errors.is_empty() {
        return Some((document.into_inner(), lines));
    }
    // After a mistake the parser guesses how to go on, and may find the same one several times. So one is
    // told for each line, the first in it.
    let mut mistakes: Vec<(usize, &toml::de::Error)> = errors
        .iter()
        .map(|error| (error.span().map_or(0, |Range { start, .. }| start), error))
        .collect();
    mistakes.sort_by_key(|&(offset, _)| offset);
    mistakes.dedup_by_key(|&mut (offset, _)| lines.at(offset));
    let mut is_table_twice = false;
    for (offset, error) in mistakes {
        let line = lines.at(offset);
        if error.message() == "duplicate key" {
            // Every key of a table that is there twice is one as well, and tells nothing new.
            if is_table_twice {
                continue;
            }
            if let Some(name) = table_in(lines.begin(text, line)) {
                is_table_twice = true;
                add(line, Problem::TableTwice(name.to_owned()));
                continue;
            }
        }
        let message = FieldText::new(error.message()).as_str().to_owned();
        add(line, Problem::NotToml(message));
    }
    None
}

/// The name in the first line of a text such as `[points]` or `[[points]]`. It is short and plain, so that
/// it can be shown and no value in brackets is taken for one.
fn table_in(text: &str) -> Option<&str> {
    let header = text.lines().next()?.split('#').next()?.trim();
    let name = header.strip_prefix('[')?.strip_suffix(']')?;
    let name = name.trim_start_matches('[').trim_end_matches(']').trim();
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || b"_-.".contains(&byte);
    (name.len() <= LONGEST_SHOWN && name.bytes().all(is_plain)).then_some(name)
}

/// Where the text goes deeper than [`DEEPEST`], if it does. It reads tokens and builds nothing, so it needs
/// no depth of its own.
fn too_deep(text: &str) -> Option<usize> {
    let mut open = 0_usize;
    let mut parts = 1_usize;
    for token in Source::new(text).lex() {
        match token.kind() {
            TokenKind::LeftSquareBracket | TokenKind::LeftCurlyBracket => {
                open += 1;
                parts = 1;
            }
            TokenKind::RightSquareBracket | TokenKind::RightCurlyBracket => {
                open = open.saturating_sub(1);
                parts = 1;
            }
            TokenKind::Equals | TokenKind::Comma | TokenKind::Newline => parts = 1,
            // Of a dotted key, or of a number, which has one.
            TokenKind::Dot => parts += 1,
            _ => {}
        }
        if open > DEEPEST || parts > DEEPEST {
            return Some(token.span().start());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_begins_after_each_line_feed() {
        let lines = Lines::of("a\r\n\nbc\n");
        let found: Vec<usize> = (0..=8).map(|offset| lines.at(offset)).collect();
        assert_eq!(found, [1, 1, 1, 2, 3, 3, 3, 4, 4]);
        assert_eq!(Lines::of("").at(0), 1);
    }

    #[test]
    fn depth_is_counted_in_brackets_and_in_dots_and_not_in_text() {
        for shallow in [
            "a = [[[[[[[[1]]]]]]]]".to_owned(),
            "a.b.c.d.e.f.g.h = 1".to_owned(),
            format!("a = \"{}\" # {}", "[.".repeat(100), "{.".repeat(100)),
            "a = [1.5, 2.5]\n".repeat(100),
            "a = [{ b = 1 }, { b = 2 }]\n".repeat(100),
        ] {
            assert_eq!(too_deep(&shallow), None, "{shallow}");
        }
        for (deep, at) in [
            ("a = [[[[[[[[[1]]]]]]]]]", 12),
            ("a = {{{{{{{{{", 12),
            ("a.b.c.d.e.f.g.h.i = 1", 15),
            ("\n[a.b.c.d.e.f.g.h.i]", 17),
            ("a . b . c . d . e . f . g . h . i", 30),
        ] {
            assert_eq!(too_deep(deep), Some(at), "{deep}");
        }
    }
}
