//! What names the program of a rule.

use std::fmt;

use oce_api::{ContentId, ENGINE_VERSION};
use sha2::{Digest, Sha256};

/// The name of one revision of a program: the SHA-256 of its CXF source, byte for byte.
///
/// It depends on nothing but the source, so it stays the same when the engine changes. It prints as 64
/// lower-case hexadecimal digits.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProgramKey([u8; 32]);

impl ProgramKey {
    /// The key of the program with this source.
    #[must_use]
    pub fn of(cxf: &[u8]) -> Self {
        Self(Sha256::digest(cxf).into())
    }

    /// The key with these bytes, for one that was stored. Any 32 bytes are a key.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The bytes of the digest, to store.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for ProgramKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// The key's text, so that a log line or a failed test names the program.
impl fmt::Debug for ProgramKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// What names a program, and what the engine that runs it calls it.
///
/// Only the key is a name to look something up by. The content id can change its meaning with the
/// engine, so it stands beside the version of the engine that worked it out, and the two are attributes
/// of what ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramIdentity {
    /// The key of the program's source.
    pub key: ProgramKey,
    /// The engine's own id for what it loaded from the source.
    pub content_id: String,
    /// The version of that engine, such as `0.13.0`.
    pub engine_version: String,
}

impl ProgramIdentity {
    /// The identity of the program that the engine in this build loaded from `cxf`.
    pub(super) fn new(cxf: &[u8], content_id: &ContentId) -> Self {
        Self {
            key: ProgramKey::of(cxf),
            content_id: content_id.to_string(),
            engine_version: engine_version(),
        }
    }
}

/// The version of the engine in this build, such as `0.13.0`.
#[must_use]
pub fn engine_version() -> String {
    let version = ENGINE_VERSION;
    format!("{}.{}.{}", version.major, version.minor, version.patch)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use super::*;
    use crate::rule::FaultRule;

    #[test]
    fn the_key_is_the_sha_256_of_the_source() {
        let digest = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let key = ProgramKey::of(b"abc");
        assert_eq!(
            (key.to_string(), format!("{key:?}")),
            (digest.into(), digest.into())
        );
        assert_eq!(ProgramKey::from_bytes(*key.as_bytes()), key);
        assert_ne!(ProgramKey::of(b"abd"), key);
    }

    #[test]
    fn a_rule_is_named_by_its_source_and_by_what_the_card_was_verified_for() {
        let bundle = open_control_library::bundle("AHU-0039").unwrap();
        let rule = FaultRule::load(bundle).unwrap();
        let identity = rule.identity();
        assert_eq!(identity.key, ProgramKey::of(bundle.graph()));
        for stamp in [
            format!("content_id: \"{}\"", identity.content_id),
            format!("engine_version: \"{}\"", identity.engine_version),
        ] {
            assert!(bundle.card().contains(&stamp), "{stamp}");
        }
    }
}
