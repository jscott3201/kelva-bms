//! About how much memory the claims take that are not over.

use std::sync::{Mutex, Weak};

use kelva_base::id::ClaimId;

use super::claim::Claim;
use super::held::Held;
use super::ledger::{Shown, lock};
use crate::table::footprint::{of_text, of_value};

/// Tells how much memory the claims take that the command path has not brought to their end, for as long as anybody asks.
/// It keeps nothing of the command path and does not hold the node store open.
#[derive(Clone, Debug)]
pub struct ClaimsFootprint(pub(super) Weak<Mutex<Shown>>);

impl ClaimsFootprint {
    /// About how many bytes the claims take now: the size of their records and the length of each text in them. It is an
    /// estimate, because what the allocator adds is not in it. Zero once the command path is gone.
    ///
    /// Whoever looks at the ledger, or changes it, waits for as long as counting the claims takes.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        let shown = self.0.upgrade();
        let bytes = shown.map_or(0, |shown| lock(&shown).claims.values().map(of).sum());
        u64::try_from(bytes).unwrap_or(u64::MAX)
    }
}

/// The command path holds each claim that is open, and the ledger shows a copy of it.
fn of(claim: &Claim) -> usize {
    let key = claim.key.as_ref().map_or(0, |key| key.as_str().len());
    let place = |hold: &super::Hold| hold.place.len() + of_value(&hold.sent);
    let place = claim.hold.as_ref().map_or(0, place);
    let texts = key + place + of_value(&claim.value) + of_text(&claim.reason);
    size_of::<Held>() + size_of::<(ClaimId, Claim)>() + 2 * texts
}
