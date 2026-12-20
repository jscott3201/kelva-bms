//! A claim that is not over, and what changes it.
//!
//! ```text
//!                  +--> refused                              nothing was sent
//!                  |
//! pending ---------+--> applied <--> shadowed                the slot holds the value
//!    |             |       |  ^
//!    |             |       v  |      the device was lost, replaced, or does not answer; a restart;
//!    +-------------+--> unconfirmed  no answer to the write, and the slot does not hold the value yet
//!                  |       |
//!                  |       |         released, expired, or no clock can tell after a restart
//!                  |       v
//!                  |     ending ---> over: released, expired, restarted
//!                  |       |
//!                  +-------+-------> over: replaced, replaced by another writer, lost,
//!                                          write failed, write not confirmed
//! ```
//!
//! Every edge follows from one thing: an answer of the device, the clock, a person, or a start. Nothing
//! here asks the device or the disk, so each is tested as a plain function.
//!
//! **A write without an answer may still land.** It may wait in a router or in the device for as long as the
//! driver says. So a slot without the value means nothing until that time is over: the claim stays
//! unconfirmed, or ending if it is to end, and the slot is read once more after it. Only then the write has
//! failed, or the claim is over.

use std::time::Duration;

use kelva_base::clock::{Moment, MonotonicTime};
use kelva_drivers::contract::{self, Levels, NotSent, Report, WriteAnswer};

use super::claim::{
    Answered, Attempt, Claim, ClaimState, EndCause, Ending, Failed, Outcome, Refused, Sent, Slot,
};
use super::ledger::{normal_text, to_the_microsecond};
use super::request::Writer;
use super::settings::Boot;
use super::verdict::{Known, Verdict, is_same, slot_of, to_device};
use crate::sample::Value;
use crate::text::FieldText;

/// A claim that is not over.
#[derive(Clone, Debug)]
pub(super) struct Held {
    pub(super) claim: Claim,
    /// The claim that this one took the place of, as it was before, until the slot was seen with this one's
    /// value. If that never comes about, the earlier one is in force again.
    pub(super) earlier: Option<Claim>,
    /// Since when its end is decided, or since the start of the node if that is later.
    ending_since: Option<MonotonicTime>,
    /// Until when the write may still land, if nobody answered it and its value was not seen in the slot. A
    /// slot that was asked for before says nothing against the claim.
    may_land_until: Option<MonotonicTime>,
}

/// What became of a claim: the one that is not over now, and the claims that the ledger has to record.
pub(super) type Step = (Option<Held>, Vec<Claim>);

impl Held {
    pub(super) const fn new(claim: Claim, earlier: Option<Claim>) -> Self {
        Self {
            claim,
            earlier,
            ending_since: None,
            may_land_until: None,
        }
    }

    /// A claim from the ledger after a start. Nothing is known of its slot until it is read.
    ///
    /// Within one run of the boot clock its deadline stands. In another run that deadline means nothing:
    /// the civil end decides if the claim has one and the clock can be trusted now. It gives the claim no
    /// more time than it had at the beginning. If neither can tell, it ends now.
    ///
    /// The node may have stopped right after it had sent the write, so that may land for as long as
    /// `in_flight` from now.
    pub(super) fn resumed(
        claim: Claim,
        earlier: Option<Claim>,
        boot: &Boot,
        in_flight: Duration,
        now: Moment,
    ) -> Self {
        let mut held = Self::new(claim, earlier);
        let is_answered = !matches!(held.claim.write.answer, None | Some(Answered::Nothing));
        if held.claim.outcome == Outcome::Unknown && !is_answered {
            held.may_land_until = Some(now.monotonic().saturating_add(in_flight));
        }
        resume(&mut held.claim, boot, now);
        if let Some(earlier) = &mut held.earlier {
            earlier.over_at = None;
            earlier.state = ClaimState::Unconfirmed;
            resume(earlier, boot, now);
        }
        held.ending_since = held.claim.ending.is_some().then(|| now.monotonic());
        held
    }

    /// The slot that the claim is written to.
    pub(super) fn slot(&self) -> u8 {
        // Every claim that is not over has one: the table refuses a row without.
        self.claim.hold.as_ref().map_or(0, |hold| hold.slot)
    }

    /// The values in the slot that are the node's own, as a driver takes them.
    pub(super) fn ours(&self) -> Vec<contract::Value> {
        let ours = self.known().map(|known| known.ours()).unwrap_or_default();
        ours.iter().filter_map(to_device).collect()
    }

    fn known(&self) -> Option<Known<'_>> {
        let claim = &self.claim;
        Some(Known {
            sent: &claim.hold.as_ref()?.sent,
            found: found(claim),
            earlier: self.earlier.as_ref().and_then(found),
            answer: claim.write.answer.as_ref(),
        })
    }

    /// Whether the slot was read with the claim's value since it was last in doubt.
    pub(super) const fn is_in_force(&self) -> bool {
        matches!(
            self.claim.state,
            ClaimState::Applied | ClaimState::Shadowed { .. }
        )
    }

    pub(super) const fn is_ending(&self) -> bool {
        self.claim.ending.is_some()
    }

    /// When the slot is read next, if what was read in it says nothing yet.
    pub(super) const fn may_land_until(&self) -> Option<MonotonicTime> {
        self.may_land_until
    }

    /// Whether `slot` says nothing against the claim, because the write may have landed after it was asked
    /// for.
    fn is_too_early(&self, slot: &Slot, levels: &Levels) -> bool {
        let holds_the_sent = match (slot, &self.claim.hold) {
            (Slot::Holds(value), Some(hold)) => is_same(value, &hold.sent),
            _ => false,
        };
        let until = self.may_land_until.filter(|_| !holds_the_sent);
        until.is_some_and(|until| levels.read.monotonic() < until)
    }

    /// Decides the end, unless it is decided already. It is recorded before anything goes to the device.
    /// Gives whether anything changed.
    pub(super) fn end(
        &mut self,
        cause: EndCause,
        by: Option<Writer>,
        reason: Option<FieldText>,
        now: Moment,
    ) -> bool {
        if self.is_ending() {
            return false;
        }
        end(&mut self.claim, cause, by, reason, now);
        self.ending_since = Some(now.monotonic());
        true
    }

    /// Ends the claim when its time is over. Gives whether anything changed.
    pub(super) fn expire(&mut self, now: Moment) -> bool {
        let is_due = |claim: &Claim| {
            let ends = claim.hold.as_ref().map(|hold| hold.ends);
            ends.is_none_or(|ends| ends <= now.monotonic())
        };
        is_due(&self.claim) && self.end(EndCause::Expired, None, None, now)
    }

    /// Marks an end that was not brought about for `longest`. Gives whether anything changed.
    pub(super) fn abandon(&mut self, longest: Duration, now: MonotonicTime) -> bool {
        let since = self
            .ending_since
            .and_then(|since| now.checked_duration_since(since));
        let is_due = since.is_some_and(|since| since >= longest);
        let state = &mut self.claim.state;
        let is_new = is_due
            && *state
                == ClaimState::Ending {
                    is_abandoned: false,
                };
        if is_new {
            *state = ClaimState::Ending { is_abandoned: true };
        }
        is_new
    }

    /// Takes `lost` off what is left of the claim, down to nothing, and off what is left of the earlier one.
    /// Gives what the ledger has to record.
    pub(super) fn shorten(&mut self, lost: Duration, now: MonotonicTime) -> Vec<Claim> {
        let claims = std::iter::once(&mut self.claim).chain(&mut self.earlier);
        for hold in claims.filter_map(|claim| claim.hold.as_mut()) {
            let left = hold.ends.checked_duration_since(now).unwrap_or_default();
            hold.ends = now.saturating_add(left.saturating_sub(lost));
        }
        let earlier = self.earlier.as_ref();
        let earlier = earlier.map(|earlier| replaced(earlier, &self.claim));
        std::iter::once(self.claim.clone()).chain(earlier).collect()
    }

    /// Notes that it is not known any more what the slot holds. Gives whether anything changed.
    pub(super) fn doubt(&mut self) -> bool {
        let is_new = self.is_in_force() || self.claim.state == ClaimState::Pending;
        if is_new {
            self.claim.state = ClaimState::Unconfirmed;
        }
        is_new
    }

    /// Takes what was read in the slot at any time but right after the write.
    pub(super) fn looked(self, levels: &Levels, now: Moment) -> Step {
        let slot = slot_of(levels, self.slot());
        let Some(verdict) = self.known().map(|known| known.later(&slot)) else {
            return (Some(self), Vec::new());
        };
        self.settle(verdict, &slot, levels, now)
    }

    /// Takes what came of the write. Nothing is known of the slot if it could not be read after. A write
    /// without an answer may land for as long as `in_flight` from now.
    pub(super) fn written(mut self, report: &Report, in_flight: Duration, now: Moment) -> Step {
        self.claim.write = attempt(report, self.slot());
        let is_unanswered = report.answer == WriteAnswer::Nothing;
        let until = now.monotonic().saturating_add(in_flight);
        self.may_land_until = is_unanswered.then_some(until);
        let Ok(levels) = &report.after else {
            self.doubt();
            let changed = vec![self.claim.clone()];
            return (Some(self), changed);
        };
        let slot = slot_of(levels, self.slot());
        let verdict = self.known().map(|known| known.right_after_the_write(&slot));
        let verdict = verdict.unwrap_or(Verdict::Gone(EndCause::WriteFailed));
        self.settle(verdict, &slot, levels, now)
    }

    /// Takes that nothing was sent for the claim, which is then refused. The earlier claim goes on.
    pub(super) fn not_written(mut self, why: &NotSent, refused: Refused, now: Moment) -> Step {
        let claim = &mut self.claim;
        claim.write.sent = Sent::No;
        let slot = claim.hold.as_ref().map_or(0, |hold| hold.slot);
        claim.write.before = why.levels().map(|levels| slot_of(levels, slot));
        refuse(claim, refused);
        let claim = self.claim;
        let Some(earlier) = self.earlier else {
            return (None, vec![claim]);
        };
        let earlier = Self::revived(earlier, now);
        let (held, mut changed) = match why.levels() {
            Some(levels) => {
                let before = earlier.claim.clone();
                let (held, changed) = earlier.looked(levels, now);
                // The ledger has it as over.
                (
                    held,
                    if changed.is_empty() {
                        vec![before]
                    } else {
                        changed
                    },
                )
            }
            None => {
                let before = earlier.claim.clone();
                (Some(earlier), vec![before])
            }
        };
        changed.push(claim);
        (held, changed)
    }

    /// Takes what came of a try to release the slot. The claim is over once the slot was read without a
    /// value of the node.
    pub(super) fn released(
        mut self,
        result: Result<Report, NotSent>,
        was: Sent,
        now: Moment,
    ) -> Step {
        let slot = self.slot();
        let levels = match result {
            Ok(report) => {
                let seen = slot_of(&report.before, slot);
                self.note_outcome(&report.before, &seen);
                self.claim.release = attempt(&report, slot);
                report.after.ok()
            }
            Err(why) => {
                self.claim.release.sent = was;
                let levels = why.levels().cloned();
                if let Some(levels) = &levels {
                    self.note_outcome(levels, &slot_of(levels, slot));
                }
                levels
            }
        };
        let Some(levels) = levels else {
            let changed = vec![self.claim.clone()];
            return (Some(self), changed);
        };
        let seen = slot_of(&levels, slot);
        let release = &mut self.claim.release;
        if release.sent == Sent::No {
            release.before = Some(seen.clone());
        } else {
            release.after = Some(seen.clone());
            release.in_control = levels.in_control();
        }
        // What was read before may have been too early to say anything, and this is not.
        self.note_outcome(&levels, &seen);
        let is_ours = self.known().is_some_and(|known| known.is_ours(&seen));
        if is_ours || self.is_too_early(&seen, &levels) {
            let changed = vec![self.claim.clone()];
            return (Some(self), changed);
        }
        let cause = match (&seen, &self.claim.ending) {
            (Slot::Empty, Some(ending)) => ending.cause,
            (Slot::Empty, None) => EndCause::Lost,
            _ => EndCause::ReplacedByAnotherWriter,
        };
        over(&mut self.claim, cause, now);
        (None, vec![self.claim])
    }

    /// An earlier claim that is in force again, because nothing took its place.
    fn revived(claim: Claim, now: Moment) -> Self {
        let ending_since = claim.ending.is_some().then(|| now.monotonic());
        Self {
            claim,
            earlier: None,
            ending_since,
            may_land_until: None,
        }
    }

    fn settle(mut self, verdict: Verdict, slot: &Slot, levels: &Levels, now: Moment) -> Step {
        if self.is_too_early(slot, levels) {
            let changed = self.doubt().then(|| self.claim.clone());
            return (Some(self), changed.into_iter().collect());
        }
        self.may_land_until = None;
        let was = (self.claim.state, self.claim.outcome.clone());
        self.note_outcome_of(&verdict, slot, levels);
        match verdict {
            Verdict::InForce(_) => {
                self.earlier = None;
                if !self.is_ending() {
                    self.claim.state = standing(self.slot(), levels);
                }
                let is_new = was != (self.claim.state, self.claim.outcome.clone());
                let changed = is_new.then(|| self.claim.clone());
                (Some(self), changed.into_iter().collect())
            }
            // It is to end, so the value of the earlier one goes as well.
            Verdict::EarlierInForce(_) if self.is_ending() => {
                let changed = vec![self.claim.clone()];
                (Some(self), changed)
            }
            Verdict::EarlierInForce(cause) => {
                over(&mut self.claim, cause, now);
                self.claim.replaces = None;
                let Some(earlier) = self.earlier else {
                    return (None, vec![self.claim]);
                };
                let slot = self.claim.hold.as_ref().map_or(0, |hold| hold.slot);
                let mut earlier = Self::revived(earlier, now);
                if !earlier.is_ending() {
                    earlier.claim.state = standing(slot, levels);
                }
                let changed = vec![self.claim, earlier.claim.clone()];
                (Some(earlier), changed)
            }
            Verdict::Gone(cause) => {
                let cause = match (&self.claim.ending, slot) {
                    (Some(ending), Slot::Empty) => ending.cause,
                    _ => cause,
                };
                over(&mut self.claim, cause, now);
                (None, vec![self.claim])
            }
        }
    }

    /// Says what came of the write, if that is not known yet, by what was read in the slot.
    fn note_outcome(&mut self, levels: &Levels, slot: &Slot) {
        if self.is_too_early(slot, levels) {
            return;
        }
        self.may_land_until = None;
        let verdict = self.known().map(|known| known.later(slot));
        if let Some(verdict) = verdict {
            self.note_outcome_of(&verdict, slot, levels);
        }
    }

    fn note_outcome_of(&mut self, verdict: &Verdict, slot: &Slot, levels: &Levels) {
        let number = self.slot();
        let claim = &mut self.claim;
        if claim.outcome != Outcome::Unknown {
            return;
        }
        claim.write.after = Some(slot.clone());
        claim.write.in_control = levels.in_control();
        claim.outcome = match verdict {
            Verdict::InForce(_) => match standing(number, levels) {
                ClaimState::Shadowed { by } => Outcome::Shadowed { by },
                _ => Outcome::Applied,
            },
            Verdict::Gone(cause) | Verdict::EarlierInForce(cause) => {
                let said = match &claim.write.answer {
                    Some(Answered::Accepted) => "the device took the write".to_owned(),
                    Some(Answered::Refused(error)) => format!("the device refused: {error}"),
                    Some(Answered::Nothing) => "the device did not answer".to_owned(),
                    None => "it is not known whether the write was sent".to_owned(),
                };
                Outcome::Failed(Failed {
                    cause: *cause,
                    text: format!("{said}, and slot {number} {slot}"),
                })
            }
        };
    }
}

/// The value that the claim was found with in its slot, if it ever was.
fn found(claim: &Claim) -> Option<&Value> {
    match (&claim.outcome, &claim.write.after) {
        (Outcome::Applied | Outcome::Shadowed { .. }, Some(Slot::Holds(value))) => Some(value),
        _ => None,
    }
}

/// How a claim stands whose value is in `slot`.
fn standing(slot: u8, levels: &Levels) -> ClaimState {
    match levels.in_control() {
        Some(by) if by < slot => ClaimState::Shadowed { by },
        _ => ClaimState::Applied,
    }
}

fn over(claim: &mut Claim, cause: EndCause, now: Moment) {
    claim.state = ClaimState::Over(cause);
    claim.over_at = Some(to_the_microsecond(now.civil()));
}

/// How the ledger has `claim` from when `later` was made in its place.
pub(super) fn replaced(claim: &Claim, later: &Claim) -> Claim {
    Claim {
        state: ClaimState::Over(EndCause::Replaced),
        over_at: Some(later.made.at),
        ..claim.clone()
    }
}

pub(super) fn refuse(claim: &mut Claim, refused: Refused) {
    claim.outcome = Outcome::Refused(refused);
    claim.state = ClaimState::Refused;
    claim.replaces = None;
}

fn end(
    claim: &mut Claim,
    cause: EndCause,
    by: Option<Writer>,
    reason: Option<FieldText>,
    now: Moment,
) {
    claim.ending = Some(Ending {
        cause,
        at: to_the_microsecond(now.civil()),
        by,
        reason: reason.as_ref().map(normal_text),
    });
    claim.state = ClaimState::Ending {
        is_abandoned: false,
    };
}

fn resume(claim: &mut Claim, boot: &Boot, now: Moment) {
    if claim.ending.is_some() {
        return;
    }
    claim.state = ClaimState::Unconfirmed;
    let Some(hold) = &mut claim.hold else {
        return;
    };
    // A clock that is behind the time when the claim was made is not the same one.
    let is_before_it_was_made =
        claim.made.boot == boot.id && now.monotonic() < claim.made.on_boot_clock;
    if hold.boot == boot.id && !is_before_it_was_made {
        return;
    }
    if let (Some(ends_at), true) = (hold.ends_at, boot.clock_is_trusted) {
        let left = ends_at.duration_since(now.civil()).unwrap_or_default();
        hold.ends = now.monotonic().saturating_add(left.min(hold.length));
        hold.boot = boot.id.clone();
    } else {
        end(claim, EndCause::Restarted, None, None, now);
    }
}

fn attempt(report: &Report, slot: u8) -> Attempt {
    Attempt {
        sent: if report.taken {
            Sent::Yes
        } else {
            Sent::Unknown
        },
        answer: Some(match report.answer {
            WriteAnswer::Accepted => Answered::Accepted,
            WriteAnswer::Refused(error) => Answered::Refused(error.to_string()),
            WriteAnswer::Nothing => Answered::Nothing,
        }),
        before: Some(slot_of(&report.before, slot)),
        after: None,
        in_control: None,
    }
}

#[cfg(test)]
mod tests;
