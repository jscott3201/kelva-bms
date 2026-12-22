//! The name of a run of the boot clock.

use std::error::Error;
use std::fmt;

/// The name of one run of the boot clock: 1 to 64 visible ASCII characters, such as the operating
/// system's boot id.
///
/// Whoever starts the node gives it. Two runs of the node may have the same one only if their clocks count
/// from the same start. On Linux that is so until the machine starts again. On any other system every
/// start of the node needs a new one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BootId(Box<str>);

impl BootId {
    /// Takes `raw` as the name of this run.
    ///
    /// # Errors
    ///
    /// [`NotABootId`] when it is empty, too long, or holds anything but visible ASCII characters.
    pub fn new(raw: &str) -> Result<Self, NotABootId> {
        let is_visible = raw.bytes().all(|byte| byte.is_ascii_graphic());
        if (1..=64).contains(&raw.len()) && is_visible {
            Ok(Self(raw.into()))
        } else {
            Err(NotABootId)
        }
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A text that names no run of a boot clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotABootId;

impl fmt::Display for NotABootId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a boot id has 1 to 64 visible ASCII characters")
    }
}

impl Error for NotABootId {}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use super::*;

    #[test]
    fn a_boot_id_is_short_and_can_be_seen() {
        for raw in ["", "a b", "\u{e9}", "a\n", &"b".repeat(65)] {
            assert_eq!(BootId::new(raw), Err(NotABootId), "{raw:?}");
        }
        for raw in ["1", "run:~!", &"b".repeat(64)] {
            assert_eq!(BootId::new(raw).unwrap().as_str(), raw);
        }
    }
}
