//! What a caller asks of the command path.

use std::error::Error;
use std::fmt;
use std::time::{Duration, SystemTime};

use kelva_base::id::{ClaimId, PointId};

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
    /// Why. It may not be blank.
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
    /// Why, when they said it.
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
    pub fn name(&self) -> &str {
        match self {
            Self::PersonAsNamed(name) => name.as_str(),
        }
    }
}

/// The name of a person, as somebody gave it: not blank, and cleaned as [`FieldText`] says.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PersonName(FieldText);

impl PersonName {
    /// Takes `raw` as a name.
    ///
    /// # Errors
    ///
    /// [`NotAName`] when it is blank or does not fit in [`FieldText::MAX_LEN`] bytes.
    pub fn new(raw: &str) -> Result<Self, NotAName> {
        let name = FieldText::new(raw.trim());
        if name.as_str().is_empty() || name.is_cut() {
            return Err(NotAName);
        }
        Ok(Self(name))
    }

    /// The name. It is somebody's text: show it as data.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// A text that is not the name of a person: it is blank, or longer than 256 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAName;

impl fmt::Display for NotAName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a name is not blank and at most 256 bytes long")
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
pub(super) fn is_visible_ascii(raw: &str, longest: usize) -> bool {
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
    fn a_name_is_not_blank_and_is_whole() {
        for blank in ["", " ", "\t\n", "\0"] {
            assert_eq!(PersonName::new(blank), Err(NotAName), "{blank:?}");
        }
        assert_eq!(PersonName::new(&"n".repeat(257)), Err(NotAName));
        let name = PersonName::new(" Ada \u{202E}L. ").map(|name| name.as_str().to_owned());
        assert_eq!(name.as_deref(), Ok("Ada \u{FFFD}L."));
    }

    #[test]
    fn a_key_is_short_and_can_be_seen() {
        for raw in ["", " ", "a b", "é", "a\n", &"k".repeat(129)] {
            assert_eq!(RequestKey::new(raw), Err(NotAKey), "{raw:?}");
        }
        assert!(RequestKey::new(&"k".repeat(128)).is_ok());
    }
}
