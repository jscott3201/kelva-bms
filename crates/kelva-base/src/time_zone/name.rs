//! The name of a time zone, checked before anything is looked up by it.

use std::error::Error;
use std::fmt;

use crate::settings::{Characters, LONGEST_ZONE_NAME, SITE_TIME_ZONE};

/// The longest name that is taken, in bytes. The longest one of release 2026f has 32.
pub const LONGEST_NAME: usize = LONGEST_ZONE_NAME;

/// The name of a time zone as the IANA database writes it, such as `America/Chicago`. An old name such as `US/Central`
/// is one too, and is kept as written.
///
/// It is safe to print, and to look up in a folder: it leads to nothing outside of it. Whether the zone data has it
/// is another question, which [`choose`](super::choose) answers.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ZoneName(Box<str>);

impl ZoneName {
    /// Takes `raw` as a name, spelled exactly so.
    ///
    /// # Errors
    ///
    /// [`NotAZoneName`] when no zone is named so, or when what is named so is no time zone of a site.
    pub fn new(raw: &str) -> Result<Self, NotAZoneName> {
        let is_part = |part: &str| !matches!(part, "" | "." | "..");
        if raw.len() > LONGEST_NAME || !raw.chars().all(|it| Characters::OfAZoneName.has(it)) {
            return Err(NotAZoneName::Malformed);
        }
        if !raw.split('/').all(is_part) {
            return Err(NotAZoneName::Malformed);
        }
        let is_no_site = matches!(raw, "posixrules" | "localtime" | "Factory")
            || matches!(raw.split('/').next(), Some("right" | "posix"));
        if is_no_site {
            return Err(NotAZoneName::NotOfASite);
        }
        Ok(Self(raw.into()))
    }

    /// `Etc/UTC`, the zone of a site that names none.
    #[must_use]
    pub fn utc() -> Self {
        Self(SITE_TIME_ZONE.default().into())
    }

    /// The name, as it was written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ZoneName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A text that cannot name the time zone of a site, whatever the zone data has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotAZoneName {
    /// It is empty, longer than [`LONGEST_NAME`], or not in the form of such a name.
    Malformed,
    /// It names what the folder of the zone files holds beside the zones of places: `right/...`, whose zones count leap
    /// seconds, its counterpart `posix/...`, and `posixrules`, `localtime` and `Factory`, which stand for a setting.
    NotOfASite,
}

impl fmt::Display for NotAZoneName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed => write!(
                f,
                "a time zone has a name such as America/Chicago: at most {LONGEST_NAME} letters, digits and + - . _, \
                 in parts with a / between them"
            ),
            Self::NotOfASite => f.write_str(
                "right/..., posix/..., posixrules, localtime and Factory are no time zones of a site",
            ),
        }
    }
}

impl Error for NotAZoneName {}
