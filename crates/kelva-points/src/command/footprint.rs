//! About how much memory the claims take that are not over.
//!
//! There are two of each: the command path holds the claim, and the ledger shows a clone. A clone shares every
//! [`FieldText`](crate::text::FieldText), so the name and the reason of a person and a text as a value are there once. It has
//! the others for itself: the key, the place on the device, the runs of the boot clock, and what refused or failed.

use std::sync::{Mutex, Weak};

use kelva_base::clock::BootId;
use kelva_base::id::ClaimId;

use super::claim::{
    Answered, Attempt, Claim, Ending, Failed, Hold, Made, Outcome, Refused, Slot, UnderWay,
};
use super::held::Held;
use super::ledger::{Shown, lock};
use super::request::Writer;
use crate::table::footprint::{SHARED, of_text, of_value};

/// Tells how much memory the claims take that the command path has not brought to their end, for as long as anybody asks.
/// It keeps nothing of the command path and does not hold the node store open.
#[derive(Clone, Debug)]
pub struct ClaimsFootprint(pub(super) Weak<Mutex<Shown>>);

impl ClaimsFootprint {
    /// About how many bytes the claims take now: the size of their records and the length of each text in them. It is an
    /// estimate, because what the allocator adds is not in it, nor are the texts of a claim that another one has taken the
    /// place of. Zero once the command path is gone.
    ///
    /// Whoever looks at the ledger, or changes it, waits for as long as counting the claims takes.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        let shown = self.0.upgrade();
        let bytes = shown.map_or(0, |shown| lock(&shown).claims.values().map(of).sum());
        u64::try_from(bytes).unwrap_or(u64::MAX)
    }
}

/// The command path holds each claim that is open, and the ledger shows a clone of it.
fn of(claim: &Claim) -> usize {
    let Texts { shared, cloned } = texts_of(claim);
    size_of::<Held>() + size_of::<(ClaimId, Claim)>() + shared + 2 * cloned
}

/// What texts take beside the record that has them.
#[derive(Default)]
struct Texts {
    /// Those that a clone of the record has in common with it.
    shared: usize,
    /// Those that a clone has for itself.
    cloned: usize,
}

/// It names every field, so whoever adds one comes by here.
fn texts_of(claim: &Claim) -> Texts {
    let Claim {
        id: _,
        key,
        writer,
        point: _,
        level: _,
        value,
        unit: _,
        reason,
        asked_end: _,
        made: Made { boot, .. },
        hold,
        replaces: _,
        outcome,
        state: _,
        write,
        ending,
        under_way,
        release,
        release_tries: _,
        over_at: _,
        is_recorded: _,
    } = claim;
    let key = key.as_ref().map_or(0, |key| key.as_str().len());
    let hold = hold.as_ref().map(|hold| {
        let Hold {
            place, sent, boot, ..
        } = hold;
        Texts {
            shared: of_value(sent),
            cloned: place.len() + of_run(boot),
        }
    });
    let hold = hold.unwrap_or_default();
    let ending = ending.as_ref().map_or(0, |Ending { by, reason, .. }| {
        by.as_ref().map_or(0, of_name) + reason.as_ref().map_or(0, of_text)
    });
    let under_way = under_way.as_ref();
    let under_way = under_way.map_or(0, |UnderWay { boot, .. }| of_run(boot));
    let outcome = match outcome {
        Outcome::Refused(Refused { text, .. }) | Outcome::Failed(Failed { text, .. }) => text.len(),
        Outcome::Unknown | Outcome::Applied | Outcome::Shadowed { .. } => 0,
    };
    let (write, release) = (of_attempt(write), of_attempt(release));
    let asked = of_name(writer) + of_value(value) + of_text(reason);
    let runs = of_run(boot) + under_way;
    Texts {
        shared: asked + hold.shared + ending + write.shared + release.shared,
        cloned: key + runs + hold.cloned + outcome + write.cloned + release.cloned,
    }
}

/// The answer of the device, and what its slot held.
fn of_attempt(attempt: &Attempt) -> Texts {
    let answer = match &attempt.answer {
        Some(Answered::Refused(text)) => text.len(),
        Some(Answered::Accepted | Answered::Nothing) | None => 0,
    };
    let slots = [&attempt.before, &attempt.after].into_iter().flatten();
    let slots = slots.map(|slot| match slot {
        Slot::Holds(value) => of_value(value),
        Slot::Empty | Slot::Unreadable => 0,
    });
    Texts {
        shared: slots.sum(),
        cloned: answer,
    }
}

fn of_run(boot: &BootId) -> usize {
    boot.as_str().len()
}

fn of_name(writer: &Writer) -> usize {
    SHARED + writer.name().len()
}
