//! A place in the chain, from which a check goes on, and what it says when it is kept.

use std::error::Error;
use std::fmt;

use super::Damage;
use crate::digest::Digest;
use crate::journal::numbers::HIGHEST;

/// Where a [check](super::check_chain) goes on: the number that it looks at next, and what came before that.
///
/// It can be kept and given back on another day. Whoever keeps it stores [`next`](Self::next) and
/// [`before`](Self::before), and makes it [anew](Self::new) from them. It is good for the journal in which it was, and
/// for a copy of the store of the same moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChainPlace {
    pub(super) next: i64,
    pub(super) before: Before,
}

/// What comes before a [place](ChainPlace).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Before {
    /// An entry with this hash, which the next one has to name. 32 zero bytes at the [beginning](ChainPlace::BEGINNING).
    Entry(Digest),
    /// A break that has ended. The next entry is held against nothing, because the break is named already.
    Break,
    /// A break that has not ended yet, so no check has given it. The place is inside it.
    OpenBreak(OpenBreak),
}

/// A break of which the last number is not known yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenBreak {
    /// Its first number.
    pub first: i64,
    /// What is wrong from there up to the place: [`Damage::Missing`] or [`Damage::Unreadable`], and nothing else.
    pub how: Damage,
    /// How many of its numbers were tried one after the other, because nothing said which entry is next.
    pub tried: u32,
}

impl ChainPlace {
    /// Before the first entry.
    pub const BEGINNING: Self = Self {
        next: 1,
        before: Before::Entry(Digest::from_bytes([0; 32])),
    };

    /// The place at the number `next` with this before it, for one that was kept.
    ///
    /// # Errors
    ///
    /// [`NotAPlace`], for what no check gives: a number that no entry can have and that does not come after the last one
    /// either, something else than the [beginning](Self::BEGINNING) at the number 1, and an open break that does not begin
    /// before the place, that has tried more numbers than are between the two, or whose damage is of one entry only.
    pub fn new(next: i64, before: Before) -> Result<Self, NotAPlace> {
        let place = Self { next, before };
        let is_one = match before {
            _ if next == 1 => place == Self::BEGINNING,
            _ if !(1..=HIGHEST + 1).contains(&next) => false,
            Before::Entry(_) | Before::Break => true,
            Before::OpenBreak(OpenBreak { first, how, tried }) => {
                matches!(how, Damage::Missing | Damage::Unreadable)
                    && (1..next).contains(&first)
                    && i64::from(tried) <= next - first
            }
        };
        is_one.then_some(place).ok_or(NotAPlace { next, before })
    }

    /// The number of the entry that is looked at next. At the end of the journal it is that of the entry that will be
    /// appended next, and a higher one when numbers were tried there because nothing said where the journal ends.
    #[must_use]
    pub const fn next(self) -> i64 {
        self.next
    }

    /// What comes before it.
    #[must_use]
    pub const fn before(self) -> Before {
        self.before
    }
}

/// No check stops at `next` with this before it, so the two are no [`ChainPlace`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAPlace {
    /// The number that was given.
    pub next: i64,
    /// What was given for before it.
    pub before: Before,
}

impl fmt::Display for NotAPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { next, before } = self;
        write!(
            f,
            "no check stops at the entry {next} with {before:?} before it"
        )
    }
}

impl Error for NotAPlace {}
