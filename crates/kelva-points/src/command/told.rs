//! What the log says of each write: one line for each thing that the node does to the equipment for it, or finds there.
//!
//! [`Told`] gets every claim each time that others are shown it, and compares it with what the log says already. So a
//! line stands for a change and never for a try: a claim that is tried again, counted again or read back as it was has
//! none. A claim whose device is lost has none either, and none when the device is back and the slot is as it was. The
//! device has a line for that, once for all of its claims.
//!
//! A start knows of the log before it only what the ledger has. For a claim whose device was lost when the node ended,
//! that is not which slot decided. So the first read after such a start has a line that says it, once, also when it is
//! as it was.
//!
//! | Line | What has happened | Beside `claim`, `point` and `level` |
//! | --- | --- | --- |
//! | `a write is accepted` | its claim is stored, and the device is asked now | `reason_length`, `reason` |
//! | `a write is refused` | nothing was sent that writes | `rule` |
//! | `a write is sent` | its value was read back in its slot | `outcome`, `shadowed_by` |
//! | `a write is unconfirmed` | nobody knows yet whether the value is there | |
//! | `a write has landed` | an unconfirmed one was found in its slot | `outcome`, `shadowed_by` |
//! | `a write has failed` | it was sent or may have been, and is not in force | `cause` |
//! | `a write is shadowed` | a stronger slot decides from now on, or one does at the first read after a start | `shadowed_by` |
//! | `a write is in control` | no stronger slot does any more, or none does at the first read after a start | |
//! | `a write is to end` | its end is decided, and its slot is to be released | `cause`, `reason_length`, `reason` |
//! | `a write has not ended for a day` | a person should look at it | `cause` |
//! | `a write has ended` | nothing of it is left in its slot, or a later write is there | `cause`, `outcome` |
//! | `a write is in force again` | the one that took its place is not in force | `state`, `shadowed_by`, `cause` |
//!
//! What a person should look at is a warning. The words `a claim` are in none of them: a stop uses those for what it
//! leaves on the equipment.
//!
//! A line is about the equipment and not about the store. An end that the disk does not take has its line all the same.
//!
//! What a caller wrote is in no line, with one exception: of a reason its length in characters and its first
//! [64](MOST_OF_A_REASON), which are clean, because it is a [`FieldText`]. The length is of what the node keeps of it.
//!
//! **The command path does not wait for the log**, as long as whoever takes the lines does not wait. That is for the
//! node to see to.

use std::collections::BTreeMap;

use kelva_base::id::{ClaimId, PointId};
use tracing::{info, warn};

use super::claim::{Claim, ClaimState, EndCause, Outcome, Refusal};
use super::level::Level;
use crate::text::FieldText;

/// How many characters of a reason a line has at most.
const MOST_OF_A_REASON: usize = 64;

/// What the log says of the claims that may still change.
///
/// It has those that are open or not stored yet, and those that a later one took the place of, until there is another
/// one on the point after that. So it never has more than a few for each point, and what the ledger keeps for later.
#[derive(Debug, Default)]
pub(super) struct Told {
    claims: BTreeMap<ClaimId, Said>,
}

/// What the log says of one claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Said {
    point: PointId,
    state: ClaimState,
    /// Whether it says what came of the write.
    has_outcome: bool,
    decides: Decides,
    /// Why it is to end, once that is decided.
    ending: Option<EndCause>,
}

/// Which slot decides on the point of a claim, by what the log says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Decides {
    /// It has not said it yet.
    #[default]
    NotSaid,
    /// The slot of the claim.
    Its,
    /// This stronger one.
    Stronger(u8),
}

impl Said {
    fn of(claim: &Claim, before: Option<&Self>) -> Self {
        let decides = match claim.state {
            ClaimState::Shadowed { by } => Decides::Stronger(by),
            ClaimState::Applied => Decides::Its,
            // That nobody knows it now is no news of the other slot.
            _ => before.map(|before| before.decides).unwrap_or_default(),
        };
        Self {
            point: claim.point,
            state: claim.state,
            has_outcome: claim.outcome != Outcome::Unknown,
            decides,
            ending: claim.ending.as_ref().map(|ending| ending.cause),
        }
    }
}

/// What has happened to a claim since the log said something of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Accepted,
    Refused,
    Sent,
    Unconfirmed,
    Landed,
    Failed,
    Shadowed,
    InControl,
    ToEnd,
    NotEndedForADay,
    Ended(EndCause),
    InForceAgain,
}

impl Told {
    /// Takes the claims that a start finds in the ledger. They are no change, and the node has a line for each.
    pub(super) fn found<'a>(claims: impl IntoIterator<Item = &'a Claim>) -> Self {
        let said = |claim: &Claim| {
            let mut said = Said::of(claim, None);
            if said.state == ClaimState::Pending {
                // Its write was under way when the node ended, and nobody asks the device for it now.
                said.state = ClaimState::Unconfirmed;
            }
            (claim.id, said)
        };
        Self {
            claims: claims.into_iter().map(said).collect(),
        }
    }

    /// Says what is new of `claims`, which others are shown now. `is_recorded` is whether the disk has them so.
    pub(super) fn tell<'a>(
        &mut self,
        claims: impl IntoIterator<Item = &'a Claim>,
        is_recorded: bool,
    ) {
        let mut accepted = Vec::new();
        for claim in claims {
            let before = self.claims.get(&claim.id);
            let change = change(before, claim);
            let said = Said::of(claim, before);
            let is_last = match claim.state {
                // It is in force again if the later one never lands.
                ClaimState::Over(cause) => cause != EndCause::Replaced,
                ClaimState::Refused => true,
                _ => false,
            };
            if is_last && is_recorded {
                self.claims.remove(&claim.id);
            } else {
                self.claims.insert(claim.id, said);
            }
            if let Some(change) = change {
                tell_of(change, claim);
            }
            if change == Some(Change::Accepted) {
                accepted.push(claim);
            }
        }
        // Only now, because they can be among `claims`, and after the new one when the clock was set back.
        for new in accepted {
            self.forget_the_replaced(new);
        }
    }

    /// Forgets the claims on the point of `new` that cannot come back: a later one was seen in their slot, or `new`
    /// could not have been made.
    fn forget_the_replaced(&mut self, new: &Claim) {
        self.claims.retain(|id, said| {
            said.point != new.point
                || said.state != ClaimState::Over(EndCause::Replaced)
                || Some(*id) == new.replaces
        });
    }
}

/// What is new of `claim`, when the log says `before` of it. There is one thing at most: what else is new at the same
/// moment is in the fields of its line.
fn change(before: Option<&Said>, claim: &Claim) -> Option<Change> {
    let was = before.map(|before| before.state);
    let was_over = matches!(was, Some(ClaimState::Over(_)));
    let is_end_new = claim.ending.is_some() && before.is_none_or(|before| before.ending.is_none());
    let is_outcome_new =
        claim.outcome != Outcome::Unknown && before.is_none_or(|before| !before.has_outcome);
    let has_failed = is_outcome_new && matches!(claim.outcome, Outcome::Failed(_));
    match claim.state {
        ClaimState::Pending => was.is_none().then_some(Change::Accepted),
        ClaimState::Refused => (was != Some(ClaimState::Refused)).then_some(Change::Refused),
        // Somebody ends one that a later one took the place of, so that it does not come back.
        ClaimState::Over(_) if was == Some(claim.state) => is_end_new.then_some(Change::ToEnd),
        ClaimState::Over(_) if has_failed && claim.ending.is_none() => Some(Change::Failed),
        // Also of one that a later one took the place of: that one never landed, and by then its value was gone too.
        ClaimState::Over(cause) => Some(Change::Ended(cause)),
        _ if was_over => Some(Change::InForceAgain),
        ClaimState::Ending { is_abandoned } => {
            let is_marked = was == Some(ClaimState::Ending { is_abandoned: true });
            if is_end_new {
                Some(Change::ToEnd)
            } else if is_abandoned && !is_marked {
                Some(Change::NotEndedForADay)
            } else if has_failed {
                Some(Change::Failed)
            } else {
                is_outcome_new.then_some(Change::Landed)
            }
        }
        state @ (ClaimState::Applied | ClaimState::Shadowed { .. } | ClaimState::Unconfirmed) => {
            let is_first = matches!(was, None | Some(ClaimState::Pending));
            let decides = before.map(|before| before.decides).unwrap_or_default();
            match state {
                ClaimState::Unconfirmed => is_first.then_some(Change::Unconfirmed),
                _ if is_first => Some(Change::Sent),
                _ if is_outcome_new => Some(Change::Landed),
                ClaimState::Shadowed { by } => {
                    (decides != Decides::Stronger(by)).then_some(Change::Shadowed)
                }
                _ => (decides != Decides::Its).then_some(Change::InControl),
            }
        }
    }
}

/// The length of a reason in characters, and its beginning.
fn beginning(reason: &FieldText) -> (usize, String) {
    let text = reason.as_str();
    let beginning = text.chars().take(MOST_OF_A_REASON).collect();
    (text.chars().count(), beginning)
}

fn tell_of(change: Change, claim: &Claim) {
    let (id, point, level) = (claim.id, claim.point, claim.level.code());
    let (outcome, state) = (claim.outcome.code(), claim.state.code());
    let shadowed_by = match claim.state {
        ClaimState::Shadowed { by } => Some(by),
        _ => None,
    };
    let ending = claim.ending.as_ref();
    let cause = ending.map(|ending| ending.cause.code());
    match change {
        Change::Accepted => {
            let (reason_length, reason) = beginning(&claim.reason);
            info!(claim = %id, %point, level, reason_length, reason, "a write is accepted");
        }
        Change::Refused => {
            let rule = match &claim.outcome {
                Outcome::Refused(why) => Some(why.rule.code()),
                _ => None,
            };
            info!(claim = %id, %point, level, rule, "a write is refused");
        }
        Change::Sent => {
            info!(claim = %id, %point, level, outcome, shadowed_by, "a write is sent");
        }
        Change::Unconfirmed => warn!(claim = %id, %point, level, "a write is unconfirmed"),
        Change::Landed => {
            // Also of one that is to end, whose state does not say it.
            let shadowed_by = match claim.outcome {
                Outcome::Shadowed { by } => Some(by),
                _ => None,
            };
            info!(claim = %id, %point, level, outcome, shadowed_by, "a write has landed");
        }
        Change::Failed => {
            let cause = match &claim.outcome {
                Outcome::Failed(failed) => Some(failed.cause.code()),
                _ => None,
            };
            warn!(claim = %id, %point, level, cause, "a write has failed");
        }
        Change::Shadowed => info!(claim = %id, %point, level, shadowed_by, "a write is shadowed"),
        Change::InControl => info!(claim = %id, %point, level, "a write is in control"),
        Change::ToEnd => {
            let reason = ending.and_then(|ending| ending.reason.as_ref());
            let (reason_length, reason) = reason.map(beginning).unzip();
            info!(claim = %id, %point, level, cause, reason_length, reason, "a write is to end");
        }
        Change::NotEndedForADay => {
            warn!(claim = %id, %point, level, cause, "a write has not ended for a day");
        }
        Change::Ended(why) => {
            let cause = why.code();
            if is_for_a_person(why) {
                warn!(claim = %id, %point, level, cause, outcome, "a write has ended");
            } else {
                info!(claim = %id, %point, level, cause, outcome, "a write has ended");
            }
        }
        Change::InForceAgain => {
            info!(claim = %id, %point, level, state, shadowed_by, cause, "a write is in force again");
        }
    }
}

/// Whether an end is one that nobody asked for, so that a person should look at the point.
const fn is_for_a_person(cause: EndCause) -> bool {
    match cause {
        EndCause::Released | EndCause::Expired | EndCause::Restarted | EndCause::Replaced => false,
        EndCause::ReplacedByAnotherWriter
        | EndCause::Lost
        | EndCause::WriteFailed
        | EndCause::WriteNotConfirmed => true,
    }
}

/// Says that a write was refused of which the ledger has nothing, so that no claim tells of it.
pub(super) fn tell_of_unrecorded(point: PointId, level: Level, rule: Refusal) {
    let (level, rule) = (level.code(), rule.code());
    info!(%point, level, rule, "a write is refused");
}

#[cfg(test)]
mod tests;
