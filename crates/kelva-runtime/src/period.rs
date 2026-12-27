//! How often an instance runs.

/// The time between two frames of an instance: one of a closed set of whole seconds.
///
/// It is part of the evidence for a program, so nobody chooses it freely. A fault rule runs at the
/// step its vectors were verified at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Period(u64);

impl Period {
    /// Every period a fault rule may run at, in seconds.
    pub const FOR_FAULT_RULES: &[u64] = &[1, 2, 5, 10, 15, 30, 60, 150, 180, 300];

    /// The period of this many seconds, or `None` when a fault rule may not run at it.
    #[must_use]
    pub fn for_fault_rule(seconds: f64) -> Option<Self> {
        Self::FOR_FAULT_RULES
            .iter()
            .copied()
            .find(|&allowed| allowed as f64 == seconds)
            .map(Self)
    }

    /// A period that no rule may run at, to see what refuses it.
    #[cfg(test)]
    pub(crate) const fn of_seconds(seconds: u64) -> Self {
        Self(seconds)
    }

    /// The period in seconds. Never zero.
    #[must_use]
    pub const fn seconds(self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_period_outside_the_closed_set_is_refused() {
        for &seconds in Period::FOR_FAULT_RULES {
            let period = Period::for_fault_rule(seconds as f64).map(Period::seconds);
            assert_eq!(period, Some(seconds));
        }
        for seconds in [
            0.0,
            -5.0,
            0.5,
            3.0,
            5.000_000_1,
            120.0,
            301.0,
            f64::NAN,
            f64::INFINITY,
        ] {
            assert_eq!(Period::for_fault_rule(seconds), None, "{seconds}");
        }
    }
}
