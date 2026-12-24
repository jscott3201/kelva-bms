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
//! **A request without an answer may still land.** It may wait in a router or in the device for as long as the
//! driver says. A device may also say yes, and show it only later. So until that time is over:
//!
//! - A slot that does not show the write means nothing: the claim stays unconfirmed, or ending if it is to
//!   end, and the slot is read once more after it. Only then the write has failed. A slot that holds the very
//!   value that was sent says that the write has landed, unless it held the same right before. With that, or
//!   with a number that the device may have made of it, the claim is in force if the device said yes, and the
//!   value may be written once more all the same.
//! - An empty slot means nothing after a release that nobody answered, or that the slot did not show: it may
//!   land on what is written next. The claim stays ending, and the slot is read once more.
//!
//! The claim of which something may still land is open, and nothing new is written to its slot.
//!
//! **After a restart of the machine a claim can be undecided.** Its deadline belongs to the boot clock of an earlier
//! run and says nothing in this one, and only a trusted civil clock can tell how much of its time is left. While the
//! node [waits](BootWait) for that clock, nothing here ends the claim for the sake of time. It is undecided for as long
//! as its [run](super::Hold::boot) is another one and it has no end: nothing else says so, here or in the ledger. All
//! that needs no time of day goes on: what is read in its slot, a release, a later claim in its place.

use std::time::Duration;

use kelva_base::clock::trust::{BootWait, Reading};
use kelva_base::clock::{BootId, Moment, MonotonicTime};
use kelva_base::id::ClaimId;
use kelva_drivers::contract::{self, Levels, NotSent, Report, WriteAnswer};

use super::claim::{
    Answered, Attempt, Claim, ClaimState, EndCause, Ending, Failed, Outcome, Refused, Sent, Slot,
    UnderWay,
};
use super::ledger::{normal_text, to_the_microsecond};
use super::request::Writer;
use super::verdict::{Known, Verdict, slot_of, to_device};
use crate::sample::Value;
use crate::text::FieldText;

/// A claim that is not over.
#[derive(Clone, Debug)]
pub(super) struct Held {
    pub(super) claim: Claim,
    /// The claim that this one took the place of, as it was before, until the slot was seen with this one's
    /// value. If that never comes about, the earlier one is in force again.
    pub(super) earlier: Option<Claim>,
    /// Whether the ledger has the end of the earlier claim. A start may decide one that is not stored.
    is_earlier_end_stored: bool,
    /// The run of the boot clock that the node is in. Every [time under way](Claim::under_way) here is counted
    /// in it.
    boot: BootId,
    /// Until when the write may still land, if the slot did not prove that it has. A slot that was asked for
    /// before says nothing against the claim.
    may_land_until: Option<MonotonicTime>,
    /// Until when the first read that succeeds is the read-back of the write: the device took it, and the read
    /// right after it did not succeed.
    read_back_until: Option<MonotonicTime>,
    /// Until when a release may still empty the slot, if nobody saw that it has. An empty slot that was asked
    /// for before does not end the claim.
    may_empty_until: Option<MonotonicTime>,
}

/// What became of a claim: the one that is not over now, and the claims that the ledger has to record.
pub(super) type Step = (Option<Held>, Vec<Claim>);

impl Held {
    /// A claim that the node holds in the run `boot` of the boot clock, in which every time here is read.
    pub(super) fn new(claim: Claim, earlier: Option<Claim>, boot: BootId) -> Self {
        Self {
            boot,
            claim,
            earlier,
            is_earlier_end_stored: false,
            may_land_until: None,
            read_back_until: None,
            may_empty_until: None,
        }
    }

    /// A claim from the ledger after a start. Nothing is known of its slot until it is read.
    ///
    /// Within one run of the boot clock its deadline stands. In another run that deadline means nothing, and the claim
    /// is [judged](Self::judge): at once with `now`, or later if the node still waits for its clock, as `wait` says.
    /// In no case does the claim get more time than it had at the beginning.
    ///
    /// The node may have stopped right after it had sent the write or a release, so that may land for as long
    /// as `in_flight` from now.
    ///
    /// The time that an end has been [under way](UnderWay) goes on from what the ledger has: in the same run
    /// of the boot clock with the time that the node was stopped, in another one without it.
    pub(super) fn resumed(
        claim: Claim,
        earlier: Option<Claim>,
        boot: &BootId,
        in_flight: Duration,
        now: Reading,
        wait: BootWait,
    ) -> Self {
        let mut held = Self::new(claim, earlier, boot.clone());
        let until = now.moment.monotonic().saturating_add(in_flight);
        let has_landed = held.known().is_none_or(|known| {
            let found = known.found.map(|found| Slot::Holds(found.clone()));
            let was_seen = found.is_some_and(|found| known.proves_landing(&found));
            was_seen || matches!(known.answer, Some(Answered::Refused(_)))
        });
        let is_settled = matches!(held.claim.outcome, Outcome::Failed(_));
        held.may_land_until = (!has_landed && !is_settled).then_some(until);
        held.may_empty_until = (held.claim.release.sent != Sent::No).then_some(until);
        resume(&mut held.claim, boot, now);
        if let Some(earlier) = &mut held.earlier {
            held.is_earlier_end_stored = earlier.ending.is_some();
            earlier.over_at = None;
            earlier.state = ClaimState::Unconfirmed;
            resume(earlier, boot, now);
        }
        if wait != BootWait::Waiting {
            // A start stores the claim alone, so what is decided here of the earlier one is not stored.
            let is_stored = held.is_earlier_end_stored;
            held.judge(now);
            held.is_earlier_end_stored = is_stored;
        }
        held
    }

    /// Whether the claim itself is [undecided](Self::is_undecided), whatever is with the earlier one.
    pub(super) fn is_itself_undecided(&self) -> bool {
        is_undecided(&self.claim, &self.boot)
    }

    /// Whether nobody has decided yet how long the claim still lasts, or the earlier one, because the machine has
    /// started anew since that was decided last. Its [end](super::Hold::ends) is no time of this run then.
    pub(super) fn is_undecided(&self) -> bool {
        let mut earlier = self.earlier.iter();
        self.is_itself_undecided() || earlier.any(|claim| is_undecided(claim, &self.boot))
    }

    /// Decides how long the claim still lasts, and the earlier one, where that is [undecided](Self::is_undecided). Every
    /// claim of a start is judged by the same `now`, which is read once the node does not wait for its clock any more.
    /// Gives what the ledger has to record.
    ///
    /// The civil end decides if the claim has one and the clock can be trusted at `now`. A clock that is behind the time
    /// when the claim was made cannot. If neither can tell, the claim ends now.
    pub(super) fn judge(&mut self, now: Reading) -> Vec<Claim> {
        let mut changed = Vec::new();
        if is_undecided(&self.claim, &self.boot) {
            judge(&mut self.claim, &self.boot, now);
            changed.push(self.claim.clone());
        }
        let earlier = self.earlier.as_mut();
        if let Some(earlier) = earlier.filter(|earlier| is_undecided(earlier, &self.boot)) {
            judge(earlier, &self.boot, now);
            self.is_earlier_end_stored = earlier.ending.is_some();
            changed.push(replaced(earlier, &self.claim));
        }
        changed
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
        let earlier = self.earlier.as_ref();
        Some(Known {
            sent: &claim.hold.as_ref()?.sent,
            found: found(claim),
            earlier: [
                earlier.and_then(found),
                earlier.and_then(|earlier| Some(&earlier.hold.as_ref()?.sent)),
            ],
            before: claim.write.before.as_ref(),
            answer: claim.write.answer.as_ref(),
        })
    }

    /// Whether the slot holds a value of the node, as it was read last.
    fn holds_ours(&self, levels: &Levels) -> bool {
        let slot = slot_of(levels, self.slot());
        self.known().is_some_and(|known| known.is_ours(&slot))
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

    /// Until when something that was sent for the claim may still land. Nothing new is written to its slot
    /// before, and the slot is read again then.
    pub(super) fn may_change_until(&self) -> Option<MonotonicTime> {
        self.may_land_until.max(self.may_empty_until)
    }

    /// When the slot is read next, if nothing is to be done before: what was read now, in `levels`, says
    /// nothing yet.
    pub(super) fn waits_until(&self, levels: &Levels) -> Option<MonotonicTime> {
        let is_to_release = self.is_ending() && self.holds_ours(levels);
        self.may_change_until().filter(|_| !is_to_release)
    }

    /// What `slot` says of the claim. `None` when it says nothing yet, because the write may have landed after
    /// it was asked for.
    fn meaning(&mut self, slot: &Slot, levels: &Levels) -> Option<Verdict> {
        let read = levels.read.monotonic();
        let is_read_back = self.read_back_until.take();
        let is_read_back = is_read_back.is_some_and(|until| read < until);
        let known = self.known()?;
        let verdict = if is_read_back {
            known.right_after_the_write(slot)
        } else {
            known.later(slot)
        };
        if self.may_land_until.is_none_or(|until| until <= read) {
            self.may_land_until = None;
            return Some(verdict);
        }
        if known.proves_landing(slot) {
            self.may_land_until = None;
            return Some(verdict);
        }
        let is_there = matches!(verdict, Verdict::InForce(_));
        let is_taken = known.answer == Some(&Answered::Accepted);
        (is_there && is_taken).then_some(verdict)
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
        end(&mut self.claim, cause, by, reason, &self.boot, now);
        true
    }

    /// Decides the end of the claim that this one took the place of, if it is `id` and may still come back.
    /// Gives it as it stands now, and how the ledger has it until then if it has to store that.
    pub(super) fn end_earlier(
        &mut self,
        id: ClaimId,
        by: Writer,
        reason: Option<FieldText>,
        now: Moment,
    ) -> Option<(Claim, Option<Claim>)> {
        let earlier = self.earlier.as_mut().filter(|earlier| earlier.id == id)?;
        if earlier.ending.is_none() {
            end(
                earlier,
                EndCause::Released,
                Some(by),
                reason,
                &self.boot,
                now,
            );
        }
        let is_stored = std::mem::replace(&mut self.is_earlier_end_stored, true);
        let row = (!is_stored).then(|| replaced(earlier, &self.claim));
        Some((earlier.clone(), row))
    }

    /// Ends the claim when its time is over. Gives whether anything changed. The end of one that is
    /// [undecided](Self::is_undecided) is a time of another run, and says nothing beside `now`.
    pub(super) fn expire(&mut self, now: Moment) -> bool {
        let is_due = |claim: &Claim| {
            let ends = claim.hold.as_ref().map(|hold| hold.ends);
            ends.is_none_or(|ends| ends <= now.monotonic())
        };
        !is_undecided(&self.claim, &self.boot)
            && is_due(&self.claim)
            && self.end(EndCause::Expired, None, None, now)
    }

    /// Marks an end that has been [under way](UnderWay) for `longest`, counted across starts of the node. Gives
    /// whether anything changed. The mark stays, and the end goes on.
    pub(super) fn abandon(&mut self, longest: Duration, now: MonotonicTime) -> bool {
        let under_way = self.claim.under_way.as_ref();
        let spent = under_way.map(|under_way| under_way.at(&self.boot, now));
        let is_due = spent.is_some_and(|spent| spent >= longest);
        let state = &mut self.claim.state;
        let is_new = is_due
            && *state
                == ClaimState::Ending {
                    is_abandoned: false,
                };
        if is_new {
            *state = ClaimState::Ending { is_abandoned: true };
            self.count(now);
        }
        is_new
    }

    /// Counts how long the end has been under way, up to `now`, so that the ledger stores it with the claim.
    /// Gives whether there is an end.
    pub(super) fn count(&mut self, now: MonotonicTime) -> bool {
        count(&mut self.claim, &self.boot, now)
    }

    /// Counts it too, but only if it was last counted `every` or longer ago, or in another run of the boot clock,
    /// whose reading says nothing about this one. An end that is [marked](ClaimState::Ending) is not counted for
    /// itself: the mark stays, so the count no longer decides anything. Gives whether it counted, so that the
    /// ledger stores it.
    pub(super) fn count_after(&mut self, every: Duration, now: MonotonicTime) -> bool {
        let is_marked = self.claim.state == ClaimState::Ending { is_abandoned: true };
        let Some(under_way) = self.claim.under_way.as_ref().filter(|_| !is_marked) else {
            return false;
        };
        let since = now.checked_duration_since(under_way.seen);
        let is_due = under_way.boot != self.boot || since.is_some_and(|since| since >= every);
        is_due && self.count(now)
    }

    /// Takes `lost` off what is left of the claim, down to nothing, and off what is left of the earlier one.
    /// Gives what the ledger has to record.
    ///
    /// Nothing is taken off one that is [undecided](Self::is_undecided). Nobody knows yet what is left of it, and the civil
    /// clock that will tell has gone on while the time was lost.
    pub(super) fn shorten(&mut self, lost: Duration, now: MonotonicTime) -> Vec<Claim> {
        let boot = &self.boot;
        let shorten = |claim: &mut Claim| {
            let is_decided = !is_undecided(claim, boot);
            if let Some(hold) = claim.hold.as_mut().filter(|_| is_decided) {
                let left = hold.ends.checked_duration_since(now).unwrap_or_default();
                hold.ends = now.saturating_add(left.saturating_sub(lost));
            }
            is_decided
        };
        let mut changed = Vec::new();
        if shorten(&mut self.claim) {
            changed.push(self.claim.clone());
        }
        if let Some(earlier) = &mut self.earlier
            && shorten(earlier)
        {
            changed.push(replaced(earlier, &self.claim));
        }
        changed
    }

    /// Notes that the device was lost. What its slot holds from now on need not come from the write.
    /// Gives whether anything changed.
    pub(super) fn lost(&mut self) -> bool {
        self.read_back_until = None;
        self.doubt()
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
    pub(super) fn looked(mut self, levels: &Levels, now: Moment) -> Step {
        let slot = slot_of(levels, self.slot());
        let verdict = self.meaning(&slot, levels);
        self.settle(verdict, &slot, levels, now)
    }

    /// Takes what came of the write. Nothing is known of the slot if it could not be read after. The write may
    /// land for as long as `in_flight` from now, unless the device refused it or the slot shows it.
    pub(super) fn written(mut self, report: &Report, in_flight: Duration, now: Moment) -> Step {
        self.claim.write = attempt(report, self.slot());
        let until = now.monotonic().saturating_add(in_flight);
        let is_refused = matches!(report.answer, WriteAnswer::Refused(_));
        self.may_land_until = (!is_refused).then_some(until);
        self.read_back_until = (report.answer == WriteAnswer::Accepted).then_some(until);
        let Ok(levels) = &report.after else {
            self.doubt();
            let changed = vec![self.claim.clone()];
            return (Some(self), changed);
        };
        let slot = slot_of(levels, self.slot());
        let verdict = self.meaning(&slot, levels);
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
        let earlier = Self::revived(earlier, &self.boot, now);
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
    /// value of the node, and nothing that was sent for it can land any more.
    pub(super) fn released(
        mut self,
        result: Result<Report, NotSent>,
        was: Sent,
        in_flight: Duration,
        now: Moment,
    ) -> Step {
        let slot = self.slot();
        let until = now.monotonic().saturating_add(in_flight);
        let levels = match result {
            Ok(report) => {
                let seen = slot_of(&report.before, slot);
                self.note_outcome(&report.before, &seen);
                self.claim.release = attempt(&report, slot);
                let after = report.after.ok();
                let is_done = match report.answer {
                    WriteAnswer::Accepted => {
                        after.as_ref().is_some_and(|after| !self.holds_ours(after))
                    }
                    WriteAnswer::Refused(_) => true,
                    WriteAnswer::Nothing => false,
                };
                if !is_done {
                    self.may_empty_until = Some(until);
                }
                after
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
        let read = levels.read.monotonic();
        self.may_empty_until = self.may_empty_until.filter(|until| read < *until);
        if self.holds_ours(&levels) || self.may_change_until().is_some() {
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

    /// An earlier claim that is in force again, because nothing took its place. If it is to end, its end is
    /// under way from now on.
    fn revived(mut claim: Claim, boot: &BootId, now: Moment) -> Self {
        if claim.ending.is_some() {
            claim.under_way = Some(UnderWay::begins(boot.clone(), now.monotonic()));
        }
        Self::new(claim, None, boot.clone())
    }

    fn settle(
        mut self,
        verdict: Option<Verdict>,
        slot: &Slot,
        levels: &Levels,
        now: Moment,
    ) -> Step {
        let Some(verdict) = verdict else {
            let changed = self.doubt().then(|| self.claim.clone());
            return (Some(self), changed.into_iter().collect());
        };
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
                let mut earlier = Self::revived(earlier, &self.boot, now);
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
        if let Some(verdict) = self.meaning(slot, levels) {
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

/// Decides the end of `claim`, which is under way from `now` of the run `boot`.
fn end(
    claim: &mut Claim,
    cause: EndCause,
    by: Option<Writer>,
    reason: Option<FieldText>,
    boot: &BootId,
    now: Moment,
) {
    claim.ending = Some(Ending {
        cause,
        at: to_the_microsecond(now.civil()),
        by,
        reason: reason.as_ref().map(normal_text),
    });
    claim.under_way = Some(UnderWay::begins(boot.clone(), now.monotonic()));
    claim.state = ClaimState::Ending {
        is_abandoned: false,
    };
}

/// Counts how long the end of `claim` has been under way, up to `now` of the run `boot`. Gives whether it has
/// an end.
fn count(claim: &mut Claim, boot: &BootId, now: MonotonicTime) -> bool {
    let Some(under_way) = &mut claim.under_way else {
        return false;
    };
    *under_way = under_way.seen_at(boot, now);
    true
}

/// Whether nobody has decided in the run `boot` how long `claim` still lasts. It has no end, and the time that it has for
/// one belongs to another run.
fn is_undecided(claim: &Claim, boot: &BootId) -> bool {
    let is_of_another_run = claim.hold.as_ref().is_some_and(|hold| hold.boot != *boot);
    claim.ending.is_none() && is_of_another_run
}

/// Takes `claim` up after a start in the run `boot`. One from another run stays [undecided](is_undecided).
fn resume(claim: &mut Claim, boot: &BootId, now: Reading) {
    let at = now.moment.monotonic();
    if claim.ending.is_some() {
        count(claim, boot, at);
        if !matches!(claim.state, ClaimState::Ending { .. }) {
            claim.state = ClaimState::Ending {
                is_abandoned: false,
            };
        }
        return;
    }
    claim.state = ClaimState::Unconfirmed;
    let Some(hold) = claim.hold.as_mut().filter(|hold| hold.boot == *boot) else {
        return;
    };
    // A clock that is behind the time when the claim was made is not the same one.
    if claim.made.boot == *boot && at < claim.made.on_boot_clock {
        judge(claim, boot, now);
        return;
    }
    // No claim has more time left than it was given.
    hold.ends = hold.ends.min(at.saturating_add(hold.length));
}

/// Decides how long `claim` still lasts in the run `boot`, by its civil end.
fn judge(claim: &mut Claim, boot: &BootId, now: Reading) {
    let Reading {
        moment: now,
        is_trusted,
        ..
    } = now;
    let Some(hold) = &mut claim.hold else {
        return;
    };
    let can_tell = is_trusted && claim.made.at <= now.civil();
    if let (Some(ends_at), true) = (hold.ends_at, can_tell) {
        let left = ends_at.duration_since(now.civil()).unwrap_or_default();
        hold.ends = now.monotonic().saturating_add(left.min(hold.length));
        hold.boot = boot.clone();
    } else {
        end(claim, EndCause::Restarted, None, None, boot, now);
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
