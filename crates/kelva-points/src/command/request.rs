//! What a caller asks of the command path.

use std::error::Error;
use std::fmt;
use std::time::{Duration, SystemTime};

use kelva_base::id::{ClaimId, PointId};
use kelva_base::redacted::Personal;
use kelva_base::text::can_be_seen;

use super::level::Level;
use crate::point::PointUnit;
use crate::sample::Value;
use crate::text::FieldText;

/// How long a write lasts when the request does not say: 4 hours.
pub const DEFAULT_LEASE: Duration = Duration::from_secs(4 * 60 * 60);

/// The longest that a write can last: 7 days.
pub const LONGEST_LEASE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// One write that somebody asks for.
///
/// It names the point, the level and the value. Where the point is on its device, and which slot the
/// level has there, is the node's to know.
#[derive(Clone, Debug, PartialEq)]
pub struct WriteRequest {
    /// The caller's own name for this request.
    ///
    /// The same request under the same key gives the claim that is already there, and nothing is sent.
    /// Another request under it is refused. So a caller that got no answer can ask again. A key is
    /// remembered for as long as its claim, which is never deleted.
    pub key: RequestKey,
    /// Who writes.
    pub writer: Writer,
    /// The point to write.
    pub point: PointId,
    /// The level to write at.
    pub level: Level,
    /// The value, in `unit`.
    pub value: Value,
    /// The unit of the value. It has to be the point's, and `None` for a point without one: nothing is
    /// converted, and nothing is guessed.
    pub unit: Option<PointUnit>,
    /// Why. It is refused when nothing in it can be seen, when it did not fit in [`FieldText::MAX_LEN`] bytes,
    /// and when a character such as a line break had to be replaced. So it is stored as it was given.
    pub reason: FieldText,
    /// When it ends.
    pub end: AskedEnd,
}

/// The end that a request asks for. Every write has one, after at most [`LONGEST_LEASE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskedEnd {
    /// After [`DEFAULT_LEASE`].
    Default,
    /// After this time.
    After(Duration),
    /// At this time of day and date.
    ///
    /// It becomes a length when the request is taken, by the node's civil clock then. A clock that is set
    /// after that moves no end.
    At(SystemTime),
}

/// The end of a write that somebody asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseRequest {
    /// The claim to end.
    pub claim: ClaimId,
    /// Who ends it.
    pub by: Writer,
    /// Why, when they said it. No release is refused for its reason: it is stored as far as it fits, with every
    /// character that cannot be shown replaced.
    pub reason: Option<FieldText>,
}

/// Who asks for a write or for its end.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Writer {
    /// A person, by the name that the caller gave for them. Nobody signed in, so the name proves nothing,
    /// and every record of it says so.
    PersonAsNamed(PersonName),
}

impl Writer {
    /// The name.
    #[must_use]
    pub const fn name(&self) -> &PersonName {
        match self {
            Self::PersonAsNamed(name) => name,
        }
    }
}

/// The name of a person, as somebody gave it, without the spaces around it and cleaned as [`FieldText`] says.
/// It has a character that can be seen. The ledger gives it back to the last character. Its debug form does not
/// show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonName(Personal<FieldText>);

impl PersonName {
    /// Takes `raw` as a name.
    ///
    /// # Errors
    ///
    /// [`NotAName`] when nothing in it can be seen, when it has a control character, such as NUL or a line
    /// break, or when it does not fit in [`FieldText::MAX_LEN`] bytes.
    pub fn new(raw: &str) -> Result<Self, NotAName> {
        let name = FieldText::new(raw.trim());
        if raw.contains(char::is_control) || !can_be_seen(name.as_str()) || name.is_cut() {
            return Err(NotAName);
        }
        Ok(Self(Personal::new(name)))
    }

    /// The name itself, by [the one call](Personal::reveal_personal) that the gate looks for. It is somebody's text:
    /// show it as data.
    #[must_use]
    pub fn reveal_personal(&self) -> &str {
        self.0.reveal_personal().as_str()
    }

    /// How many bytes it has.
    pub(super) fn len(&self) -> usize {
        self.reveal_personal().len()
    }
}

/// A text that is not the name of a person: nothing in it can be seen, it has a control character, or it is
/// longer than 256 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAName;

impl fmt::Display for NotAName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "a name has a character that can be seen, no control characters, and at most 256 bytes",
        )
    }
}

impl Error for NotAName {}

/// A caller's own name for one request: 1 to 128 visible ASCII characters.
///
/// Make a new one for every request that is meant, and use it again only to ask again for the same one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestKey(Box<str>);

impl RequestKey {
    /// The most characters that a key has.
    pub const MAX_LEN: usize = 128;

    /// Takes `raw` as a key.
    ///
    /// # Errors
    ///
    /// [`NotAKey`] when it is empty, too long, or holds anything but visible ASCII characters.
    pub fn new(raw: &str) -> Result<Self, NotAKey> {
        if is_visible_ascii(raw, Self::MAX_LEN) {
            Ok(Self(raw.into()))
        } else {
            Err(NotAKey)
        }
    }

    /// The key.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether `raw` has 1 to `longest` characters and every one is visible ASCII.
fn is_visible_ascii(raw: &str, longest: usize) -> bool {
    !raw.is_empty() && raw.len() <= longest && raw.bytes().all(|byte| byte.is_ascii_graphic())
}

/// A text that is no key of a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAKey;

impl fmt::Display for NotAKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a key has 1 to 128 visible ASCII characters")
    }
}

impl Error for NotAKey {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_can_be_seen_and_is_whole() {
        let invisible = [
            "",
            " ",
            "\u{A0}\u{3000}",
            "\u{200D}",
            "\u{200B} \u{200C}",
            "\u{202E}",
            "\u{AD}\u{FE0F}",
            "\u{3164}",
            "\u{2800}",
            "\u{E0041}",
        ];
        let with_controls = [
            "\0",
            "\t\n",
            "Ada\0",
            "Ada \0",
            "\nAda",
            "A\tda",
            "Ada\u{85}",
        ];
        for raw in invisible.into_iter().chain(with_controls) {
            assert_eq!(PersonName::new(raw), Err(NotAName), "{raw:?}");
        }
        assert_eq!(PersonName::new(&"n".repeat(257)), Err(NotAName));
        for (raw, name) in [
            (" Ada \u{202E}L. ", "Ada \u{FFFD}L."),
            ("\u{5F20}\u{4F1F}", "\u{5F20}\u{4F1F}"),
            ("\u{1F469}\u{200D}\u{1F527}", "\u{1F469}\u{200D}\u{1F527}"),
            ("-", "-"),
        ] {
            let found = PersonName::new(raw).map(|name| name.reveal_personal().to_owned());
            assert_eq!(found.as_deref(), Ok(name));
            // It is the same when it comes back from the ledger.
            assert_eq!(PersonName::new(name), PersonName::new(raw));
        }
    }

    #[test]
    fn a_request_can_be_printed_without_the_name_of_whoever_asks() {
        let writer = Writer::PersonAsNamed(PersonName::new("Ada").unwrap());
        assert_eq!(
            format!("{writer:?}"),
            "PersonAsNamed(PersonName([personal]))"
        );
        let write = WriteRequest {
            key: RequestKey::new("a-key").unwrap(),
            writer: writer.clone(),
            point: PointId::mint(SystemTime::UNIX_EPOCH, [1; 10]).unwrap(),
            level: Level::Operator,
            value: Value::Boolean(true),
            unit: None,
            reason: FieldText::new("it is cold"),
            end: AskedEnd::Default,
        };
        let release = ReleaseRequest {
            claim: ClaimId::mint(SystemTime::UNIX_EPOCH, [1; 10]).unwrap(),
            by: writer,
            reason: None,
        };
        let shown = format!("{write:?} {write:#?} {release:?} {release:#?}");
        assert_eq!(shown.matches("[personal]").count(), 4, "{shown}");
        assert!(!shown.contains("Ada"), "{shown}");
    }

    /// The journal keeps the name of whoever acted, and it must never refuse the entry for it.
    #[test]
    fn every_name_of_a_person_is_one_for_the_journal() {
        // Every character that is let in is in one of these.
        let all: Vec<char> = ('\0'..=char::MAX).filter(|ch| !ch.is_control()).collect();
        let names = all
            .chunks(60)
            .map(|some| format!("A{}", String::from_iter(some)));
        for raw in names.chain(["n".repeat(FieldText::MAX_LEN)]) {
            let name = PersonName::new(&raw).unwrap();
            let kept = kelva_base::journal::Name::new(name.reveal_personal()).unwrap();
            assert_eq!(kept.reveal_personal(), name.reveal_personal());
        }
    }

    #[test]
    fn a_key_is_short_and_can_be_seen() {
        for raw in ["", " ", "a b", "é", "a\n", &"k".repeat(129)] {
            assert_eq!(RequestKey::new(raw), Err(NotAKey), "{raw:?}");
        }
        assert!(RequestKey::new(&"k".repeat(128)).is_ok());
    }
}
