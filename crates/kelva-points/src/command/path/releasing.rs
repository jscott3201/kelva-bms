//! From the request to end a claim to its answer.
//!
//! **A release that waits is decided and stored before the device is asked for anything new.** So
//! [`decide_releases`](CommandPath::decide_releases) comes right before each call to the device. A release waits
//! for the one call that is running and for what is asked of the disk meanwhile, however many requests wait. A
//! node that stops after that finds an end that is decided, and goes on with it.
//!
//! All that wait are stored in one change. What follows takes as long as the device does, so only one caller at
//! a time is told what came of the first try: the one whose claim is released next. Everybody else is told that
//! the end is decided as soon as it is stored.

use kelva_base::clock::Moment;
use kelva_base::id::{ClaimId, PointId};
use tokio::sync::oneshot;

use super::{CommandPath, MOST_WAITING};
use crate::command::claim::{Claim, ClaimState, EndCause};
use crate::command::handle::Release;

/// Whoever is told what came of the first try to release a claim. That try is the next one.
#[derive(Debug)]
pub(super) struct First {
    pub(super) point: PointId,
    claim: ClaimId,
    answer: oneshot::Sender<Option<Claim>>,
}

/// What a round of decisions has to store, and then to answer.
#[derive(Default)]
struct Decided {
    changed: Vec<Claim>,
    answers: Vec<(oneshot::Sender<Option<Claim>>, Claim)>,
}

impl CommandPath {
    /// Decides every release that waits, and stores that in one change.
    ///
    /// More may come while the disk is busy, so it looks again after each change. It comes to an end: what has
    /// to be stored ends a claim that was not to end before.
    pub(super) async fn decide_releases(&mut self) {
        loop {
            for _ in 0..MOST_WAITING {
                let Ok(release) = self.releases.try_recv() else {
                    break;
                };
                self.waiting.push(release);
            }
            let now = self.clock.now();
            let mut decided = Decided::default();
            for release in std::mem::take(&mut self.waiting) {
                self.decide(release, now, &mut decided);
            }
            let is_last = decided.changed.is_empty();
            self.record(decided.changed).await;
            let view = self.ledger.view();
            for (answer, claim) in decided.answers {
                let is_recorded = view.shown(claim.id).is_none_or(|shown| shown.is_recorded);
                // Whoever asked may be gone.
                let _ = answer.send(Some(Claim {
                    is_recorded,
                    ..claim
                }));
            }
            if is_last {
                return;
            }
        }
    }

    /// Ends the claim of `release` if it is open, or if it comes back when the later one in its place never
    /// landed.
    fn decide(&mut self, release: Release, now: Moment, decided: &mut Decided) {
        let Release { request, answer } = release;
        for (point, spot) in &mut self.spots {
            let Some(held) = &mut spot.held else {
                continue;
            };
            let (by, reason) = (request.by.clone(), request.reason.clone());
            if held.claim.id == request.claim {
                if held.claim.state == ClaimState::Pending {
                    // Its write is the next thing that goes to the device. It ends after that.
                    self.waiting.push(Release { request, answer });
                    return;
                }
                let is_new = held.end(EndCause::Released, Some(by), reason, now);
                let claim = held.claim.clone();
                if is_new {
                    decided.changed.push(claim.clone());
                    spot.hurry(now.monotonic());
                } else {
                    spot.advance(now.monotonic());
                }
                if is_new && self.first.is_none() {
                    self.first = Some(First {
                        point: *point,
                        claim: request.claim,
                        answer,
                    });
                } else {
                    decided.answers.push((answer, claim));
                }
                return;
            }
            if let Some((earlier, row)) = held.end_earlier(request.claim, by, reason, now) {
                decided.changed.extend(row);
                decided.answers.push((answer, earlier));
                return;
            }
        }
        // Nothing is to be decided, and the ledger has all that there is to say.
        let _ = answer.send(None);
    }

    /// Tells the caller who waits for a try on `point` how the claim is now, after that try.
    pub(super) fn answer_the_first(&mut self, point: PointId) {
        if let Some(first) = self.first.take_if(|first| first.point == point) {
            // One that is over and stored is not here any more.
            let _ = first.answer.send(self.ledger.view().shown(first.claim));
        }
    }
}
