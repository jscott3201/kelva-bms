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
    /// [`NotAPlace`], for what no check gives.
    pub fn new(next: i64, before: Before) -> Result<Self, NotAPlace> {
        let place = Self { next, before };
        if !(1..=HIGHEST + 1).contains(&next) {
            return Err(NotAPlace::Number(next));
        }
        if next == 1 && place != Self::BEGINNING {
            return Err(NotAPlace::Beginning);
        }
        if let Before::OpenBreak(open) = before {
            if !matches!(open.how, Damage::Missing | Damage::Unreadable) {
                return Err(NotAPlace::Damage(open.how));
            }
            if open.first < 1 || open.first >= next || i64::from(open.tried) > next - open.first {
                return Err(NotAPlace::OpenBreak(open));
            }
        }
        Ok(place)
    }

    /// The number of the entry that is looked at next. At the end of the journal it is that of the entry that will be
    /// appended next.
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

/// Why something is no [`ChainPlace`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotAPlace {
    /// No entry can have this number, and it does not come after the last one either.
    Number(i64),
    /// Nothing comes before the first entry but the 32 zero bytes of the [beginning](ChainPlace::BEGINNING).
    Beginning,
    /// This damage is of one entry, so no break of it stays open.
    Damage(Damage),
    /// The open break does not begin at an entry before the place, or has tried more numbers than are between the two.
    OpenBreak(OpenBreak),
}

impl fmt::Display for NotAPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(number) => write!(f, "no entry can have the number {number}"),
            Self::Beginning => f.write_str("nothing comes before the first entry"),
            Self::Damage(how) => write!(f, "a break of the kind {how:?} does not stay open"),
            Self::OpenBreak(OpenBreak { first, tried, .. }) => write!(
                f,
                "the place is not inside a break from {first} on of which {tried} numbers were tried"
            ),
        }
    }
}

impl Error for NotAPlace {}
