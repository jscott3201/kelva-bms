//! The named levels, and the table that gives each its slot on a device.

use std::error::Error;
use std::fmt;
use std::time::SystemTime;

use super::request::PersonName;

/// A named level. A claim on a stronger one stands above every claim on a weaker one.
///
/// People and rules name a level and never a number: the number is the site's, in its [`LevelTable`].
/// The order is the order of strength, so the strongest level is the least.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// A person on site, in an emergency. Never an agent.
    Emergency,
    /// A person's override.
    Operator,
    /// Demand response.
    Demand,
    /// An agent.
    Agent,
    /// An occupant's request.
    Request,
    /// A deployed sequence.
    Sequence,
    /// A schedule that writes a point directly.
    Schedule,
}

impl Level {
    /// Every level, the strongest first.
    pub const ALL: [Self; 7] = [
        Self::Emergency,
        Self::Operator,
        Self::Demand,
        Self::Agent,
        Self::Request,
        Self::Sequence,
        Self::Schedule,
    ];

    /// Its one spelling in a record or an answer of the API.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Emergency => "emergency",
            Self::Operator => "operator",
            Self::Demand => "demand",
            Self::Agent => "agent",
            Self::Request => "request",
            Self::Sequence => "sequence",
            Self::Schedule => "schedule",
        }
    }

    /// The level that is spelled `code`, or `None` when no level is.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.code() == code)
    }

    /// Whether the node can write at this level. Only the operator's can be written yet.
    #[must_use]
    pub const fn is_offered(self) -> bool {
        matches!(self, Self::Operator)
    }
}

/// Which slot of a device each level has at this site, and who confirmed it.
///
/// A table that breaks one of these rules cannot be made:
///
/// - the levels keep their order: a stronger level has the stronger slot, which is the lower number;
/// - every level has a slot of its own;
/// - no level has slot 1 or 2, which are for life safety, 5, which is for the protection of equipment, or
///   6, which the device uses itself. The node writes to none of them. Slot 16 cannot be given either: a
///   write without a priority lands there, so it is the one most likely to hold somebody else's value.
///
/// The slots are the priorities of a BACnet object. A table that nobody [confirmed](Self::confirmation) for
/// the site lets nothing be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelTable {
    /// In the order of [`Level::ALL`].
    slots: [u8; 7],
    confirmation: Option<Confirmation>,
}

/// Who confirmed a [`LevelTable`] for the site, and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirmation {
    /// The person, as they were named.
    pub by: PersonName,
    /// When, in UTC.
    pub at: SystemTime,
}

impl LevelTable {
    /// The table that a new site starts from: Emergency 7, Operator 8, Demand 10, Agent 12, Request 13,
    /// Sequence 14 and Schedule 15. Nobody has confirmed it.
    #[must_use]
    pub const fn shipped() -> Self {
        Self {
            slots: [7, 8, 10, 12, 13, 14, 15],
            confirmation: None,
        }
    }

    /// A table with these slots, in the order of [`Level::ALL`]. Nobody has confirmed it.
    ///
    /// # Errors
    ///
    /// [`TableRefused`] for the first rule that it breaks.
    pub fn new(slots: [u8; 7]) -> Result<Self, TableRefused> {
        for (level, slot) in Level::ALL.into_iter().zip(slots) {
            if !(1..=16).contains(&slot) || [1, 2, 5, 6, 16].contains(&slot) {
                return Err(TableRefused::SlotNotAssignable { level, slot });
            }
        }
        for (levels, slots) in Level::ALL.windows(2).zip(slots.windows(2)) {
            if let ([stronger, weaker], [strong, weak]) = (levels, slots) {
                let (stronger, weaker) = (*stronger, *weaker);
                if strong == weak {
                    return Err(TableRefused::SharedSlot { stronger, weaker });
                }
                if strong > weak {
                    return Err(TableRefused::OutOfOrder { stronger, weaker });
                }
            }
        }
        Ok(Self {
            slots,
            confirmation: None,
        })
    }

    /// The same table, confirmed for the site.
    #[must_use]
    pub fn confirmed(self, by: PersonName, at: SystemTime) -> Self {
        Self {
            confirmation: Some(Confirmation { by, at }),
            ..self
        }
    }

    /// Who confirmed it and when, or `None` when nobody has. Nothing is written then.
    #[must_use]
    pub const fn confirmation(&self) -> Option<&Confirmation> {
        self.confirmation.as_ref()
    }

    /// The slot of `level`.
    #[must_use]
    pub const fn slot(&self, level: Level) -> u8 {
        self.slots[level as usize]
    }

    /// The level that has `slot`, or `None` when it is not one of the node's.
    #[must_use]
    pub fn level_at(&self, slot: u8) -> Option<Level> {
        Level::ALL
            .into_iter()
            .find(|level| self.slot(*level) == slot)
    }
}

/// Which rule a level table breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableRefused {
    /// The node never writes to this slot, or a device does not have it.
    SlotNotAssignable {
        /// The level that was to have it.
        level: Level,
        /// The slot.
        slot: u8,
    },
    /// Two levels have the same slot.
    SharedSlot {
        /// The stronger one.
        stronger: Level,
        /// The weaker one.
        weaker: Level,
    },
    /// A weaker level has the stronger slot.
    OutOfOrder {
        /// The level that has to be the stronger one.
        stronger: Level,
        /// The level that has to be the weaker one.
        weaker: Level,
    },
}

impl fmt::Display for TableRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SlotNotAssignable { level, slot } => {
                write!(f, "the level {} cannot have the slot {slot}", level.code())
            }
            Self::SharedSlot { stronger, weaker } => write!(
                f,
                "the levels {} and {} have the same slot",
                stronger.code(),
                weaker.code()
            ),
            Self::OutOfOrder { stronger, weaker } => write!(
                f,
                "the level {} has to be stronger than the level {}",
                stronger.code(),
                weaker.code()
            ),
        }
    }
}

impl Error for TableRefused {}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use proptest::prelude::*;

    use super::*;

    const SHIPPED: [u8; 7] = [7, 8, 10, 12, 13, 14, 15];

    #[test]
    fn the_shipped_table_keeps_the_rules_and_nobody_has_confirmed_it() {
        let shipped = LevelTable::shipped();
        assert_eq!(LevelTable::new(SHIPPED), Ok(shipped.clone()));
        assert_eq!(Level::ALL.map(|level| shipped.slot(level)), SHIPPED);
        assert_eq!(shipped.confirmation(), None);
        let by = PersonName::new("Ada").unwrap();
        let confirmed = shipped.confirmed(by.clone(), SystemTime::UNIX_EPOCH);
        assert_eq!(confirmed.confirmation().unwrap().by, by);
        assert_eq!(confirmed.level_at(8), Some(Level::Operator));
        assert_eq!(confirmed.level_at(9), None);
    }

    #[test]
    fn a_table_that_breaks_a_rule_cannot_be_made() {
        use Level::{Agent, Demand, Emergency, Operator, Schedule, Sequence};
        let not_assignable = |level, slot| TableRefused::SlotNotAssignable { level, slot };
        for (slots, refused) in [
            ([1, 8, 10, 12, 13, 14, 15], not_assignable(Emergency, 1)),
            ([2, 8, 10, 12, 13, 14, 15], not_assignable(Emergency, 2)),
            ([5, 8, 10, 12, 13, 14, 15], not_assignable(Emergency, 5)),
            ([4, 6, 10, 12, 13, 14, 15], not_assignable(Operator, 6)),
            ([0, 8, 10, 12, 13, 14, 15], not_assignable(Emergency, 0)),
            ([7, 8, 10, 12, 13, 14, 16], not_assignable(Schedule, 16)),
            ([7, 8, 10, 12, 13, 14, 17], not_assignable(Schedule, 17)),
            (
                [7, 8, 10, 12, 13, 14, 14],
                TableRefused::SharedSlot {
                    stronger: Sequence,
                    weaker: Schedule,
                },
            ),
            (
                [8, 7, 10, 12, 13, 14, 15],
                TableRefused::OutOfOrder {
                    stronger: Emergency,
                    weaker: Operator,
                },
            ),
            (
                [7, 8, 12, 10, 13, 14, 15],
                TableRefused::OutOfOrder {
                    stronger: Demand,
                    weaker: Agent,
                },
            ),
        ] {
            assert_eq!(LevelTable::new(slots), Err(refused), "{slots:?}");
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

        #[test]
        fn every_table_that_can_be_made_keeps_order_and_leaves_the_reserved_slots_alone(
            slots in proptest::array::uniform7(0_u8..20),
        ) {
            let is_ordered = slots.is_sorted_by(|strong, weak| strong < weak);
            let is_open = slots.iter().all(|slot| matches!(slot, 3 | 4 | 7..=15));
            prop_assert_eq!(LevelTable::new(slots).is_ok(), is_ordered && is_open);
        }
    }

    #[test]
    fn a_level_is_found_by_its_own_code_and_only_the_operator_can_be_written() {
        for level in Level::ALL {
            assert_eq!(Level::from_code(level.code()), Some(level));
            assert_eq!(level.is_offered(), level == Level::Operator);
        }
        assert_eq!(Level::from_code("Operator"), None);
    }
}
