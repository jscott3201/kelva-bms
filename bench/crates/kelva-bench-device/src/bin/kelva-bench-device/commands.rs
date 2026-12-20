//! The commands a person types while the device runs, one on each line of standard input.

use std::fmt;
use std::io::{self, BufRead, ErrorKind, Read};

use crate::echo::echo;

/// The longest line that is read as a command, in bytes, without its line ending. A longer one is
/// refused whole, and never held in memory beyond this.
pub const MAX_LINE: usize = 256;

/// What the device can be told while it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Hold the fan status off, so that the fan does not prove whatever its command.
    Fail,
    /// Let the fan status follow the fan command again.
    Recover,
    /// Print every point with its value and the priority slots in use.
    Show,
    /// Print the commands.
    Help,
    /// Stop the device and end the program.
    Stop,
}

/// The commands, for `help` and the start.
pub const COMMANDS: &str = "\
Commands (type one and press Enter):
  fail     hold the fan status off: the fan does not prove, whatever its command
  recover  let the fan status follow the fan command again
  show     print every point, its value and the priority slots in use
  help     print these commands
  stop     stop the device (Ctrl+C and SIGTERM do the same)
";

/// Why a line was not taken as a command. The device runs on and the next line is read.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// The line is longer than [`MAX_LINE`] bytes.
    TooLong,
    /// The line is not UTF-8 text.
    NotText,
    /// The line, made safe to print, is no command.
    Unknown(String),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "a command has at most {MAX_LINE} bytes"),
            Self::NotText => f.write_str("a command is text, and this line is not UTF-8"),
            Self::Unknown(line) => write!(f, "{line} is not a command; type help for the list"),
        }
    }
}

/// One line that a person typed, taken as a command: `None` for an empty line.
pub type Line = Result<Option<Command>, Refused>;

/// Reads the next line of `input` and takes it as a command. `None` at the end of the input.
///
/// Reads at most [`MAX_LINE`] and two bytes at a time, so memory stays bounded whatever comes.
///
/// # Errors
///
/// What reading `input` failed with, other than an interruption, which is tried again.
pub fn next_line(input: &mut impl BufRead) -> io::Result<Option<Line>> {
    let mut bytes = Vec::with_capacity(MAX_LINE + 2);
    // Room for the line and a carriage return and a line feed after it.
    let most = (MAX_LINE + 2) as u64;
    if input.by_ref().take(most).read_until(b'\n', &mut bytes)? == 0 {
        return Ok(None);
    }
    let ended = bytes.last() == Some(&b'\n');
    if ended {
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
    } else if bytes.len() > MAX_LINE {
        skip_line(input)?;
    }
    if bytes.len() > MAX_LINE {
        return Ok(Some(Err(Refused::TooLong)));
    }
    Ok(Some(match String::from_utf8(bytes) {
        Ok(text) => command(&text),
        Err(_) => Err(Refused::NotText),
    }))
}

/// Reads past the end of the line that `input` is in, a buffer at a time.
fn skip_line(input: &mut impl BufRead) -> io::Result<()> {
    loop {
        let buffer = match input.fill_buf() {
            Ok(buffer) => buffer,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if buffer.is_empty() {
            return Ok(());
        }
        let (used, ended) = match buffer.iter().position(|byte| *byte == b'\n') {
            Some(end) => (end + 1, true),
            None => (buffer.len(), false),
        };
        input.consume(used);
        if ended {
            return Ok(());
        }
    }
}

/// Takes one line as a command. Spaces around it and the case of its letters do not count.
pub fn command(line: &str) -> Line {
    let word = line.trim();
    let known = [
        ("fail", Command::Fail),
        ("recover", Command::Recover),
        ("show", Command::Show),
        ("help", Command::Help),
        ("stop", Command::Stop),
    ];
    if word.is_empty() {
        return Ok(None);
    }
    match known
        .iter()
        .find(|(name, _)| word.eq_ignore_ascii_case(name))
    {
        Some((_, command)) => Ok(Some(*command)),
        None => Err(Refused::Unknown(echo(word))),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::io::Cursor;

    use super::*;

    /// Every line of `input`, taken as commands.
    fn lines(input: &[u8]) -> Vec<Line> {
        let mut input = Cursor::new(input);
        std::iter::from_fn(|| next_line(&mut input).unwrap()).collect()
    }

    #[test]
    fn each_line_is_one_command_in_any_case_and_with_any_line_ending() {
        let read = lines(b"fail\nRecover\r\n  show  \nHELP\n\nstop");
        let commands = [
            Some(Command::Fail),
            Some(Command::Recover),
            Some(Command::Show),
            Some(Command::Help),
            None,
            Some(Command::Stop),
        ];
        assert_eq!(read, commands.map(Ok));
    }

    #[test]
    fn an_unknown_line_is_refused_and_the_next_one_is_read() {
        let read = lines(b"jump\nfail now\nfail\n");
        let unknown = |line: &str| Err(Refused::Unknown(format!("{line:?}")));
        assert_eq!(
            read,
            [
                unknown("jump"),
                unknown("fail now"),
                Ok(Some(Command::Fail))
            ]
        );
    }

    #[test]
    fn a_line_of_the_longest_length_is_read_and_one_byte_more_is_refused() {
        let longest = format!("{}\n{}\r\n", " ".repeat(MAX_LINE), " ".repeat(MAX_LINE));
        assert_eq!(lines(longest.as_bytes()), [Ok(None), Ok(None)]);
        let longer = format!("{}\nshow\n", " ".repeat(MAX_LINE + 1));
        assert_eq!(
            lines(longer.as_bytes()),
            [Err(Refused::TooLong), Ok(Some(Command::Show))]
        );
    }

    /// A line of many megabytes is refused, and the command after it still comes.
    #[test]
    fn a_huge_line_is_refused_whole_and_the_next_line_is_read() {
        let mut input = vec![b'x'; 8 * 1024 * 1024];
        input.extend_from_slice(b"\nstop\n");
        assert_eq!(
            lines(&input),
            [Err(Refused::TooLong), Ok(Some(Command::Stop))]
        );
        let unended = vec![b'x'; MAX_LINE + 1];
        assert_eq!(lines(&unended), [Err(Refused::TooLong)]);
    }

    #[test]
    fn a_line_that_is_not_text_is_refused_and_the_next_one_is_read() {
        assert_eq!(
            lines(b"\xff\xfe\nshow\n"),
            [Err(Refused::NotText), Ok(Some(Command::Show))]
        );
    }

    #[test]
    fn the_end_of_the_input_ends_the_lines() {
        assert_eq!(lines(b""), []);
        assert_eq!(lines(b"show"), [Ok(Some(Command::Show))]);
    }

    #[test]
    fn a_refused_line_is_printed_without_its_control_characters() {
        let Err(refused) = command("\u{1b}[31mred") else {
            panic!("an escape sequence is no command");
        };
        let text = refused.to_string();
        assert!(!text.contains('\u{1b}'), "{text}");
    }

    /// A reader that is interrupted while the program skips a long line goes on where it was.
    #[test]
    fn an_interruption_while_a_long_line_is_skipped_is_tried_again() {
        struct Interrupted {
            data: Cursor<Vec<u8>>,
            interrupt: bool,
        }
        impl Read for Interrupted {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.interrupt = !self.interrupt;
                if self.interrupt {
                    return Err(ErrorKind::Interrupted.into());
                }
                let most = buf.len().min(7);
                self.data.read(&mut buf[..most])
            }
        }
        let mut data = vec![b'x'; 3 * MAX_LINE];
        data.extend_from_slice(b"\nshow\n");
        let reader = Interrupted {
            data: Cursor::new(data),
            interrupt: false,
        };
        let mut input = io::BufReader::with_capacity(16, reader);
        let read: Vec<Line> = std::iter::from_fn(|| next_line(&mut input).unwrap()).collect();
        assert_eq!(read, [Err(Refused::TooLong), Ok(Some(Command::Show))]);
    }
}
