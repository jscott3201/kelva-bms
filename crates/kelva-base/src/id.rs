//! Entity ids: a kind's prefix, `_`, and a ULID in lower-case Crockford base 32.
//!
//! `eq_01arz3ndektsv4rrffq69g5fav` names one piece of equipment. An id is minted once, when the
//! entity is created. It is never derived from a name, an address or a path, and never reused: a
//! retired entity keeps its id. Anything may mint one offline; whoever stores an id refuses one it
//! already holds.
//!
//! # One spelling
//!
//! An entity has exactly one id text, always [`ID_LEN`] bytes of ASCII. Parsing accepts that
//! canonical form only: no upper case, none of the letters Crockford base 32 reads as digits (`i`,
//! `l`, `o`), no `u`, and no ULID above 128 bits. So two ids are the same entity exactly when
//! their bytes are equal, in a file, a URL or a database column, and ids order as their texts do.
//!
//! # Two types
//!
//! - [`Id<K>`](Id) is the id of a kind known when the code is written. Each kind has an alias,
//!   such as [`SiteId`] and [`PointId`]. Use these in fields and signatures: passing a site id
//!   where a node id is expected does not compile.
//! - [`EntityId`] is the id of any kind, for code that handles all of them, such as an audit
//!   record. It turns back into an [`Id<K>`](Id) only when the kind matches; otherwise
//!   [`WrongKind`] says which kind was found.
//!
//! ```
//! use kelva_base::id::{NodeId, SiteId};
//!
//! fn install(site: SiteId, node: NodeId) {}
//!
//! fn add_box(site: SiteId, node: NodeId) {
//!     install(site, node);
//! }
//! ```
//!
//! The same code with the two swapped is refused by the compiler:
//!
//! ```compile_fail,E0308
//! use kelva_base::id::{NodeId, SiteId};
//!
//! fn install(site: SiteId, node: NodeId) {}
//!
//! fn add_box(site: SiteId, node: NodeId) {
//!     install(node, site);
//! }
//! ```
//!
//! # What has no prefix
//!
//! - A **program revision** is named by the SHA-256 of its CXF source bytes. Every record cites a
//!   revision by that digest, not by the engine's content id, whose meaning can change with the
//!   engine version. The program it belongs to does have an id, `pg_`.
//! - A **history series** is named by its point's id and an epoch number.

mod form;
mod register;
mod ulid;

use std::error::Error;
use std::fmt;
use std::hash::Hash;
use std::marker::PhantomData;
use std::str::FromStr;
use std::time::SystemTime;

pub use form::{first_by_form, is_ulid_character};
pub use register::*;
use ulid::Ulid;

/// The length of every id's text, in bytes: a two-letter prefix, `_` and a 26-character ULID.
pub const ID_LEN: usize = PREFIX_LEN + 1 + ulid::LEN;

/// The length of every prefix, in bytes, without the `_`.
///
/// What is stored can depend on it and on the length of a ULID, through [`first_by_form`]: the names of the parts of a
/// section do.
const PREFIX_LEN: usize = 2;

/// A kind of entity as a type, so that [`Id<K>`](Id) can name it.
///
/// Only the types in [`kind`] implement it: the register is closed.
pub trait Kind: sealed::Sealed + Copy + Ord + Hash + fmt::Debug + 'static {
    /// The register row this type stands for.
    const KIND: EntityKind;
}

mod sealed {
    /// Keeps [`super::Kind`] to the kinds in the register.
    pub trait Sealed {}
}

/// The id of one entity of kind `K`.
///
/// It prints as, and parses from, its canonical text. Parsing refuses an id of another kind.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id<K: Kind> {
    ulid: Ulid,
    kind: PhantomData<K>,
}

impl<K: Kind> Id<K> {
    /// Mints the id of a new entity.
    ///
    /// `at` is the current time, used to the millisecond. `random` must be fresh bytes from the
    /// operating system's random source for every id: the same two inputs give the same id. Ids
    /// minted in different milliseconds sort by `at`; within one millisecond the order is random.
    ///
    /// # Errors
    ///
    /// [`TimeOutOfRange`] when `at` is before 1970 or after the year 10889, which a ULID cannot
    /// hold.
    pub fn mint(at: SystemTime, random: [u8; 10]) -> Result<Self, TimeOutOfRange> {
        Ulid::new(at, random).map(Self::from_ulid)
    }

    fn from_ulid(ulid: Ulid) -> Self {
        Self {
            ulid,
            kind: PhantomData,
        }
    }
}

/// The id of one entity of any kind.
///
/// It prints as, and parses from, its canonical text.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId {
    // First, so that the derived order is the order of the texts.
    kind: EntityKind,
    ulid: Ulid,
}

impl EntityId {
    /// Mints the id of a new entity of `kind`. The inputs and the error are those of
    /// [`Id::mint`].
    ///
    /// # Errors
    ///
    /// [`TimeOutOfRange`] when `at` is before 1970 or after the year 10889.
    pub fn mint(
        kind: EntityKind,
        at: SystemTime,
        random: [u8; 10],
    ) -> Result<Self, TimeOutOfRange> {
        Ulid::new(at, random).map(|ulid| Self { kind, ulid })
    }

    /// What kind of entity this id names.
    #[must_use]
    pub const fn kind(self) -> EntityKind {
        self.kind
    }
}

impl<K: Kind> From<Id<K>> for EntityId {
    fn from(id: Id<K>) -> Self {
        Self {
            kind: K::KIND,
            ulid: id.ulid,
        }
    }
}

impl<K: Kind> TryFrom<EntityId> for Id<K> {
    type Error = WrongKind;

    fn try_from(id: EntityId) -> Result<Self, WrongKind> {
        if id.kind == K::KIND {
            Ok(Self::from_ulid(id.ulid))
        } else {
            Err(WrongKind {
                expected: K::KIND,
                found: id.kind,
            })
        }
    }
}

impl FromStr for EntityId {
    type Err = ParseIdError;

    fn from_str(text: &str) -> Result<Self, ParseIdError> {
        // The length comes first, so the work is bounded whatever the caller was sent.
        let bytes: &[u8; ID_LEN] = text
            .as_bytes()
            .try_into()
            .map_err(|_| ParseIdError::WrongLength { found: text.len() })?;
        let [_, _, separator, ulid @ ..] = bytes;
        let kind = text
            .get(..PREFIX_LEN)
            .and_then(EntityKind::from_prefix)
            .ok_or(ParseIdError::UnknownPrefix)?;
        if *separator != b'_' {
            return Err(ParseIdError::UnexpectedCharacter { at: PREFIX_LEN });
        }
        let ulid = Ulid::decode(ulid).map_err(|at| ParseIdError::UnexpectedCharacter {
            at: PREFIX_LEN + 1 + at,
        })?;
        Ok(Self { kind, ulid })
    }
}

impl<K: Kind> FromStr for Id<K> {
    type Err = ParseIdError;

    fn from_str(text: &str) -> Result<Self, ParseIdError> {
        let id: EntityId = text.parse()?;
        id.try_into().map_err(ParseIdError::WrongKind)
    }
}

impl fmt::Display for EntityId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}_{}", self.kind.prefix(), self.ulid)
    }
}

impl<K: Kind> fmt::Display for Id<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        EntityId::from(*self).fmt(f)
    }
}

/// The id's text, so that a log line or a failed test names the entity.
impl fmt::Debug for EntityId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// The id's text, so that a log line or a failed test names the entity.
impl<K: Kind> fmt::Debug for Id<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Why a text is not an id. It never repeats the text, which may be hostile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseIdError {
    /// The text is not [`ID_LEN`] bytes long.
    WrongLength {
        /// The text's length in bytes.
        found: usize,
    },
    /// The first two characters are no prefix in the register.
    UnknownPrefix,
    /// The character at this byte, counted from 0, cannot stand there in the canonical form.
    UnexpectedCharacter {
        /// The byte's index in the text.
        at: usize,
    },
    /// The text is an id of another kind than the one asked for.
    WrongKind(WrongKind),
}

impl fmt::Display for ParseIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongLength { found } => write!(
                f,
                "an id is {ID_LEN} bytes long (a two-letter prefix, `_` and 26 characters), not {found}"
            ),
            Self::UnknownPrefix => f.write_str("the id starts with no known prefix"),
            Self::UnexpectedCharacter { at } => write!(
                f,
                "byte {at} of the id, counted from 0, is not allowed there (an id is lower case)"
            ),
            Self::WrongKind(wrong) => wrong.fmt(f),
        }
    }
}

impl Error for ParseIdError {}

/// An id names an entity of another kind than the one asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrongKind {
    /// The kind that was asked for.
    pub expected: EntityKind,
    /// The kind the id names.
    pub found: EntityKind,
}

impl fmt::Display for WrongKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { expected, found } = self;
        write!(
            f,
            "expected an id of the kind {} (`{}_`), found {} (`{}_`)",
            expected.name(),
            expected.prefix(),
            found.name(),
            found.prefix()
        )
    }
}

impl Error for WrongKind {}

/// The time given for a new id is before 1970 or after the year 10889, so a ULID cannot hold it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeOutOfRange;

impl fmt::Display for TimeOutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the time is outside 1970 to 10889, the range an id can hold; check the clock")
    }
}

impl Error for TimeOutOfRange {}

#[cfg(test)]
mod tests;
