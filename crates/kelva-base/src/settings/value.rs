//! What stands in a setting, and which values may.

use std::fmt;
use std::time::Duration;

use super::{Declaration, Place, Refused};

/// What a setting is read as that counts something.
pub type Count = u32;

/// What a setting is read as that is a text.
pub type Text = &'static str;

/// What stands in a setting, with its default and its bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueType {
    /// A length of time, in whole milliseconds. One with a fraction of a millisecond is of the wrong type.
    Duration(Figure<Duration>),
    /// A whole number of things.
    Count(Figure<Count>),
    /// A text.
    Text(Wording),
}

/// The default and the bounds of a setting whose values have an order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Figure<V: 'static> {
    /// The value that the node ships with. It lies inside of the bounds, and of each narrower ones too.
    pub default: V,
    /// The lowest value that may be set.
    pub lowest: V,
    /// The highest value that may be set.
    pub highest: V,
    /// The limit that nobody can pass, whatever the bounds are one day. It is at one of the bounds or outside of them.
    pub fixed_floor: Option<FixedFloor<V>>,
    /// The parts of the node that may have fewer values than the others, each once.
    pub narrower: &'static [Narrower<V>],
}

/// A limit that no setting passes, because past it a fault would reach the equipment or "local" would no longer mean local.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixedFloor<V> {
    /// Nothing is ever lower.
    Lowest(V),
    /// Nothing is ever higher.
    Highest(V),
}

/// The bounds of a setting for one part of the node, which are tighter than those of the setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Narrower<V> {
    /// The name that the journal gives the part.
    pub part: &'static str,
    /// The lowest value that may be set for it.
    pub lowest: V,
    /// The highest value that may be set for it.
    pub highest: V,
    /// Why, in a sentence for a person.
    pub reason: &'static str,
}

impl<V: Copy> Figure<V> {
    /// Refuses `value` when it is past the fixed floor or outside of the bounds of `place`. `G` is what a value is given
    /// as, which can be more than a `V` holds.
    pub(super) fn check<G>(
        &self,
        setting: &'static Declaration,
        place: Place<'_>,
        value: G,
    ) -> Result<(), Refused>
    where
        G: From<V> + PartialOrd + Into<Value<'static>>,
    {
        let given = |it: V| G::from(it);
        let passed = self.fixed_floor.and_then(|floor| match floor {
            FixedFloor::Lowest(it) if value < given(it) => {
                Some(FixedFloor::Lowest(given(it).into()))
            }
            FixedFloor::Highest(it) if value > given(it) => {
                Some(FixedFloor::Highest(given(it).into()))
            }
            _ => None,
        });
        if let Some(floor) = passed {
            return Err(Refused::FixedFloor { setting, floor });
        }
        let own = self
            .narrower
            .iter()
            .find(|it| place == Place::Part(it.part));
        let bounds = (self.lowest, self.highest);
        let (lowest, highest) = own.map_or(bounds, |it| (it.lowest, it.highest));
        let (lowest, highest) = (given(lowest), given(highest));
        if lowest <= value && value <= highest {
            return Ok(());
        }
        Err(Refused::OutOfBounds {
            setting,
            part: own.map(|it| it.part),
            lowest: lowest.into(),
            highest: highest.into(),
        })
    }
}

/// The default and the bounds of a setting that is a text. A text has no order, so no part has narrower bounds and there is
/// no fixed floor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wording {
    /// The text that the node ships with.
    pub default: Text,
    /// The most characters that it may have.
    pub longest: usize,
    /// Which characters these may be.
    pub characters: Characters,
}

impl Wording {
    /// Whether `text` has no more characters than it may, and only such as it may.
    pub(super) fn takes(&self, text: &str) -> bool {
        // The length comes first, so that the work is bounded whatever somebody sent.
        let is_too_long = text.chars().nth(self.longest).is_some();
        !is_too_long && text.chars().all(|it| self.characters.has(it))
    }
}

/// The class of the characters that a text may have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Characters {
    /// What the names of time zones are made of: letters and digits of ASCII, and `+ - . _ /`.
    OfAZoneName,
}

impl Characters {
    /// Whether `it` is one of them.
    #[must_use]
    pub const fn has(self, it: char) -> bool {
        match self {
            Self::OfAZoneName => {
                it.is_ascii_alphanumeric() || matches!(it, '+' | '-' | '.' | '_' | '/')
            }
        }
    }
}

impl fmt::Display for Characters {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::OfAZoneName => "the letters a to z, large and small, digits and + - . _ /",
        })
    }
}

/// A value that somebody wants to set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value<'a> {
    /// A length of time.
    Duration(Duration),
    /// A whole number. It can be more than a [`Count`] holds, and is out of the bounds of every setting then.
    Count(u64),
    /// A text.
    Text(&'a str),
}

impl From<Duration> for Value<'_> {
    fn from(it: Duration) -> Self {
        Self::Duration(it)
    }
}

impl From<u64> for Value<'_> {
    fn from(it: u64) -> Self {
        Self::Count(it)
    }
}

/// With the unit of a duration. A text is in quotes, and what could change the line around it is spelled out.
impl fmt::Display for Value<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duration(it) if it.subsec_nanos() == 0 => write!(f, "{} s", it.as_secs()),
            Self::Duration(it) => write!(f, "{} ms", it.as_millis()),
            Self::Count(it) => it.fmt(f),
            Self::Text(it) => write!(f, "{it:?}"),
        }
    }
}

/// Whether nothing of `duration` is less than a millisecond, which is the smallest step of a setting.
pub(super) const fn is_in_whole_ms(duration: Duration) -> bool {
    duration.subsec_nanos().is_multiple_of(1_000_000)
}
