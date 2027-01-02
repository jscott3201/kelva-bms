//! The one pass over the bytes, from the front, which builds the tree and finds the first mistake.

use std::collections::HashSet;
use std::iter;

use super::MistakeKind::{
    BehindTheObject, ByteOrderMark, ColonMissing, CommaAfterTheLast, CommaMissing, Comment,
    ControlInText, Empty, EndsEarly, HalfOfAPair, KeyIsNoText, NoValue, NotAnObject, NotUtf8,
    NumberForm, TooDeep, UnknownEscape,
};
use super::{
    Bounds, Document, Entry, Mistake, MistakeKind, Node, Number, Object, RepeatedKey, RepeatedKeys,
    Value,
};

type Scanned<T> = Result<T, Mistake>;

/// Where the lines of a text begin. A search from the first line for each key would take too long for a hostile text.
struct Lines(Vec<usize>);

impl Lines {
    fn of(bytes: &[u8]) -> Self {
        let ends = bytes.iter().enumerate().filter(|(_, byte)| **byte == b'\n');
        Self(iter::once(0).chain(ends.map(|(at, _)| at + 1)).collect())
    }

    /// The line, from 1, that holds the byte at this offset.
    fn at(&self, offset: usize) -> usize {
        self.0.partition_point(|&begin| begin <= offset)
    }
}

/// Reads the object of a text whose length is within the bound.
pub(super) fn document(bytes: &[u8], bounds: Bounds) -> Scanned<Document<'_>> {
    let lines = Lines::of(bytes);
    let (text, is_cut) = decoded(bytes, &lines)?;
    let mut scanner = Scanner {
        text,
        at: 0,
        lines,
        deepest: u16::from(bounds.levels),
        most_told: bounds.repeated_keys,
        first_repeated: None,
        repeated: RepeatedKeys::default(),
    };
    if text.starts_with('\u{feff}') {
        return Err(scanner.mistake_at(0, ByteOrderMark));
    }
    scanner.pass_space();
    let rest = scanner.rest();
    if rest.is_empty() && !is_cut {
        return Err(scanner.mistake_at(0, Empty));
    }
    if rest.starts_with(b"//") || rest.starts_with(b"/*") {
        return Err(scanner.mistake_at(scanner.at, Comment));
    }
    if !rest.starts_with(b"{") {
        return Err(scanner.mistake_at(scanner.at, NotAnObject));
    }
    let outermost = scanner.level_inside(0)?;
    let object = scanner.object(outermost)?;
    if scanner.after_space()?.is_some() || is_cut {
        return Err(scanner.mistake_at(scanner.at, BehindTheObject));
    }
    Ok(Document {
        object,
        first_repeated: scanner.first_repeated,
        repeated: scanner.repeated,
    })
}

/// The bytes as text, without the character that is cut off at their end, and whether there is one.
fn decoded<'t>(bytes: &'t [u8], lines: &Lines) -> Scanned<(&'t str, bool)> {
    let error = match std::str::from_utf8(bytes) {
        Ok(text) => return Ok((text, false)),
        Err(error) => error,
    };
    let end = error.valid_up_to();
    match (error.error_len(), std::str::from_utf8(&bytes[..end])) {
        // No length: the bytes up to the end can be the beginning of a character.
        (None, Ok(text)) => Ok((text, true)),
        _ => Err(Mistake {
            line: lines.at(end),
            kind: NotUtf8,
        }),
    }
}

/// Where the pass is. `at` never goes past the end of the text, and never into a character of several bytes.
struct Scanner<'t> {
    text: &'t str,
    at: usize,
    lines: Lines,
    /// The bound of the levels. Its type holds the level after the last one that a caller can name, too.
    deepest: u16,
    most_told: usize,
    first_repeated: Option<RepeatedKey>,
    repeated: RepeatedKeys,
}

impl<'t> Scanner<'t> {
    fn rest(&self) -> &'t [u8] {
        &self.text.as_bytes()[self.at..]
    }

    fn byte(&self) -> Option<u8> {
        self.rest().first().copied()
    }

    fn line(&self) -> usize {
        self.lines.at(self.at)
    }

    /// What is wrong with the next byte: `kind`, or that there is none.
    fn mistake(&self, kind: MistakeKind) -> Mistake {
        let is_over = self.rest().is_empty();
        self.mistake_at(self.at, if is_over { EndsEarly } else { kind })
    }

    fn mistake_at(&self, at: usize, kind: MistakeKind) -> Mistake {
        let line = self.lines.at(at);
        Mistake { line, kind }
    }

    /// Passes the next byte when it is one of `any`.
    fn pass(&mut self, any: &[u8]) -> bool {
        let is_one = self.byte().is_some_and(|byte| any.contains(&byte));
        self.at += usize::from(is_one);
        is_one
    }

    fn pass_space(&mut self) {
        while self.pass(b" \t\r\n") {}
    }

    /// Goes to the next byte that is no space and gives it. Refuses a comment.
    fn after_space(&mut self) -> Scanned<Option<u8>> {
        self.pass_space();
        let rest = self.rest();
        if [&b"//"[..], b"/*", b"#"]
            .iter()
            .any(|it| rest.starts_with(it))
        {
            return Err(self.mistake(Comment));
        }
        Ok(self.byte())
    }

    /// The level of what begins at the next byte, in something at `level`. So one past the bound is refused here, before
    /// the scanner calls itself for it.
    fn level_inside(&self, level: u16) -> Scanned<u16> {
        if level >= self.deepest {
            return Err(self.mistake(TooDeep));
        }
        Ok(level + 1)
    }

    /// Goes into the object or the list that begins here. `true` when it has an entry.
    fn goes_in(&mut self, close: u8) -> Scanned<bool> {
        self.at += 1;
        let is_empty = self.after_space()? == Some(close);
        self.at += usize::from(is_empty);
        Ok(!is_empty)
    }

    /// Goes on behind an entry. `true` when another one has to follow.
    fn goes_on(&mut self, close: u8) -> Scanned<bool> {
        let next = self.after_space()?;
        let here = self.at;
        if next == Some(close) {
            self.at += 1;
            return Ok(false);
        }
        if !self.pass(b",") {
            return Err(self.mistake(CommaMissing));
        }
        if let Some(b'}' | b']') = self.after_space()? {
            return Err(self.mistake_at(here, CommaAfterTheLast));
        }
        Ok(true)
    }

    /// The object that begins here, at `level`.
    fn object(&mut self, level: u16) -> Scanned<Object<'t>> {
        let line = self.line();
        let mut entries = Vec::new();
        let mut keys = HashSet::new();
        let mut is_open = self.goes_in(b'}')?;
        while is_open {
            let (line, key) = self.key()?;
            let is_new = keys.insert(key.clone());
            if !is_new {
                // Before the value is read, so that the keys inside it are told after this one.
                self.came_again(line, &key);
            }
            let value = self.value(level)?;
            if is_new {
                entries.push(Entry { line, key, value });
            }
            is_open = self.goes_on(b'}')?;
        }
        Ok(Object { line, entries })
    }

    /// The list that begins here, at `level`.
    fn list(&mut self, level: u16) -> Scanned<Vec<Node<'t>>> {
        let mut values = Vec::new();
        let mut is_open = self.goes_in(b']')?;
        while is_open {
            values.push(self.value(level)?);
            is_open = self.goes_on(b']')?;
        }
        Ok(values)
    }

    /// A key with its line, and the colon behind it.
    fn key(&mut self) -> Scanned<(usize, String)> {
        if self.after_space()? != Some(b'"') {
            return Err(self.mistake(KeyIsNoText));
        }
        let line = self.line();
        let key = self.text()?;
        self.after_space()?;
        if !self.pass(b":") {
            return Err(self.mistake(ColonMissing));
        }
        Ok((line, key))
    }

    fn came_again(&mut self, line: usize, key: &str) {
        let key = key.to_owned();
        let again = RepeatedKey { line, key };
        if self.first_repeated.is_none() {
            self.first_repeated = Some(again.clone());
        }
        if self.repeated.told.len() < self.most_told {
            self.repeated.told.push(again);
        } else {
            self.repeated.not_told += 1;
        }
    }

    /// The next value, in something at `level`.
    fn value(&mut self, level: u16) -> Scanned<Node<'t>> {
        let next = self.after_space()?;
        let line = self.line();
        let value = match next {
            Some(b'{') => {
                let inside = self.level_inside(level)?;
                Value::Object(self.object(inside)?)
            }
            Some(b'[') => {
                let inside = self.level_inside(level)?;
                Value::List(self.list(inside)?)
            }
            Some(b'"') => Value::Text(self.text()?),
            Some(b'-' | b'0'..=b'9') => Value::Number(self.number()?),
            _ => self.word()?,
        };
        Ok(Node { line, value })
    }

    fn word(&mut self) -> Scanned<Value<'t>> {
        let rest = self.rest();
        for (word, value) in [
            (&b"null"[..], Value::Null),
            (b"true", Value::Boolean(true)),
            (b"false", Value::Boolean(false)),
        ] {
            if rest.starts_with(word) {
                self.at += word.len();
                return Ok(value);
            }
            // The text ends inside the word, or before it.
            if word.starts_with(rest) {
                return Err(self.mistake_at(self.at, EndsEarly));
            }
        }
        Err(self.mistake(NoValue))
    }

    fn number(&mut self) -> Scanned<Number<'t>> {
        let begin = self.at;
        self.pass(b"-");
        if !self.pass(b"0") {
            self.digits()?;
        }
        if self.pass(b".") {
            self.digits()?;
        }
        if self.pass(b"eE") {
            self.pass(b"+-");
            self.digits()?;
        }
        // Such as 007, 0x1f, 1_000 and 2026-12-19, which would else be a number with no comma behind it.
        let goes_on = |byte: u8| byte.is_ascii_alphanumeric() || b"_.+-".contains(&byte);
        if self.byte().is_some_and(goes_on) {
            return Err(self.mistake(NumberForm));
        }
        Ok(Number(&self.text[begin..self.at]))
    }

    /// Passes one digit or more.
    fn digits(&mut self) -> Scanned<()> {
        if !self.pass(b"0123456789") {
            return Err(self.mistake(NumberForm));
        }
        while self.pass(b"0123456789") {}
        Ok(())
    }

    /// The text whose quotation mark is here.
    fn text(&mut self) -> Scanned<String> {
        self.at += 1;
        let mut text = String::new();
        loop {
            let rest = self.rest();
            let is_plain = |byte: &u8| !matches!(byte, b'"' | b'\\' | 0..b' ');
            let plain = rest.iter().take_while(|byte| is_plain(byte)).count();
            text.push_str(&self.text[self.at..self.at + plain]);
            self.at += plain;
            match self.byte() {
                Some(b'"') => {
                    self.at += 1;
                    return Ok(text);
                }
                Some(b'\\') => text.push(self.escape()?),
                _ => return Err(self.mistake(ControlInText)),
            }
        }
    }

    /// The character of the escape whose `\` is here.
    fn escape(&mut self) -> Scanned<char> {
        let begin = self.at;
        self.at += 1;
        let character = match self.byte() {
            Some(byte @ (b'"' | b'\\' | b'/')) => char::from(byte),
            Some(b'b') => '\u{8}',
            Some(b'f') => '\u{c}',
            Some(b'n') => '\n',
            Some(b'r') => '\r',
            Some(b't') => '\t',
            Some(b'u') => return self.escape_by_number(begin),
            _ => return Err(self.mistake(UnknownEscape)),
        };
        self.at += 1;
        Ok(character)
    }

    /// The character of the escape that begins at `begin` and whose `u` is here, or of it and the next one together: a
    /// character past U+FFFF is two escapes, each half of a pair.
    fn escape_by_number(&mut self, begin: usize) -> Scanned<char> {
        let first = self.four_digits()?;
        let mut second = None;
        if let 0xd800..0xdc00 = first {
            let rest = self.rest();
            // The text ends where the other half can still come.
            if b"\\u".starts_with(rest) {
                return Err(self.mistake_at(begin, EndsEarly));
            }
            if rest.starts_with(b"\\u") {
                self.at += 1;
                second = Some(self.four_digits()?);
            }
        }
        let mut characters = char::decode_utf16(iter::once(first).chain(second));
        match characters.next() {
            Some(Ok(character)) => Ok(character),
            _ => Err(self.mistake_at(begin, HalfOfAPair)),
        }
    }

    /// The number of the four hexadecimal digits behind the `u` that is here.
    fn four_digits(&mut self) -> Scanned<u16> {
        self.at += 1;
        let mut number = 0;
        for _ in 0..4 {
            let digit = match self.byte() {
                Some(byte @ b'0'..=b'9') => byte - b'0',
                Some(byte @ b'a'..=b'f') => byte - b'a' + 10,
                Some(byte @ b'A'..=b'F') => byte - b'A' + 10,
                _ => return Err(self.mistake(UnknownEscape)),
            };
            self.at += 1;
            number = number * 16 + u16::from(digit);
        }
        Ok(number)
    }
}
