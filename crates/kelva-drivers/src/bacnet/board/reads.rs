//! What the regular reads bring, and whom a read without an answer speaks against: the device, or a
//! point that the device never answers for.

use std::time::Duration;

use kelva_base::clock::Moment;

use super::Board;
use super::state::{Alone, Mark, Smaller, State, Target};
use crate::bacnet::connection::{Answer, Failed, MOST_POINTS, Why};
use crate::bacnet::settings::{DAY, Limits};
use crate::contract::{
    CallError, Collected, CollectionState, DeviceIdentity, DeviceState, Down, DownReason,
    LastError, Reason, Replacement, Update,
};

/// Which of the watched points to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::bacnet) enum Which {
    All,
    Unread,
}

/// The points of one round of reads.
pub(in crate::bacnet) struct Round {
    /// Those whose last call was answered, and new ones, in the order of their ids.
    pub(in crate::bacnet) sound: Vec<Target>,
    /// Those whose last call was not, and which are due to be asked for again, and all points of a
    /// device that is lost. Points that are down alone come last, and else the one comes first that
    /// was asked for the longest time ago.
    pub(in crate::bacnet) doubtful: Vec<Target>,
}

/// Whom a call without an answer speaks against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::bacnet) enum Blame {
    /// It is not known: the device has not answered in this round, and the call was for more than one
    /// point or not chosen to speak for the device.
    Either,
    /// The device: the call was for the one point that was chosen to learn whether it is there.
    Device,
    /// The points of the call: the device answered another one just before.
    Points,
}

/// What a call without an answer leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::bacnet) enum Verdict {
    /// Nothing yet, for the device.
    Missed,
    /// As many misses in a row as the device may have, and they may be the points'. The next call has
    /// to prove that the device is there.
    Unproven,
    /// The device is lost. Also if the call is older than what is known: then another device was found
    /// while it was under way.
    Lost,
}

impl Board {
    /// The watched points to read. A point whose stream nobody reads any more is not watched any
    /// longer.
    pub(in crate::bacnet) fn round(&self, which: Which) -> Round {
        let now = self.clock.now().monotonic();
        let mut state = self.state();
        state.let_go_of_unread_streams();
        let is_lost = state.device.lost.is_some();
        let (mut sound, mut doubtful) = (Vec::new(), Vec::new());
        for (&point, watched) in &state.points {
            let target = watched.target(point);
            if is_lost || watched.is_doubtful() {
                let is_due = |alone: Alone| is_lost || alone.next <= now;
                if which == Which::All && watched.alone.is_none_or(is_due) {
                    doubtful.push((watched.alone.is_some(), target));
                }
            } else if which == Which::All || !watched.is_read {
                sound.push(target);
            }
        }
        doubtful.sort_by_key(|(is_alone, target)| (*is_alone, target.last));
        Round {
            sound,
            doubtful: doubtful.into_iter().map(|(_, target)| target).collect(),
        }
    }

    /// The one of `doubtful` to ask for first in a round without an answer: the first, or the one that
    /// speaks for the device best when one more miss would make it lost.
    pub(in crate::bacnet) fn scout(&self, doubtful: &[Target]) -> Option<Target> {
        let first = doubtful.first()?;
        let state = self.state();
        let device = &state.device;
        let missed = device.missed.saturating_add(1);
        let is_last = device.lost.is_none() && missed >= self.settings.limits.misses_before_offline;
        if is_last { state.proof() } else { Some(*first) }
    }

    /// The point to ask for after a [`Verdict::Unproven`], unless none is watched any more.
    pub(in crate::bacnet) fn proof(&self) -> Option<Target> {
        self.state().proof()
    }

    /// How many points the device is asked for in one call.
    pub(in crate::bacnet) fn most_points(&self) -> usize {
        let now = self.clock.now().monotonic();
        let mut state = self.state();
        let smaller = &mut state.device.smaller;
        *smaller = smaller.filter(|smaller| smaller.until > now);
        smaller.map_or(MOST_POINTS, |smaller| smaller.points)
    }

    /// The device answered a regular read of `targets`. Gives whether that counts: it does not when
    /// something newer is known, such as that another device was found while the read was under way.
    pub(in crate::bacnet) fn answered(&self, answer: Answer, targets: &[Target]) -> bool {
        let state = self.running();
        state.is_some_and(|mut state| state.take(answer, targets))
    }

    /// A regular read of `targets` got nothing usable.
    ///
    /// Every miss counts until the next answer, whatever it was for. The device is lost when there
    /// are as many as its limit and the last one was for the one point that was to speak for it, and
    /// at once when another device answers. Then every point of it is down, and it may be said again
    /// at each failed try. A point is down alone after as many misses, the last of them in a call for
    /// nothing else while the device was there.
    pub(in crate::bacnet) fn missed(
        &self,
        failed: &Failed,
        targets: &[Target],
        blame: Blame,
    ) -> Verdict {
        let at = failed.ended.at;
        let limit = self.settings.limits.misses_before_offline;
        let Some(mut state) = self.running() else {
            return Verdict::Lost;
        };
        let is_another = matches!(failed.why, Why::WrongDevice { .. });
        let is_new = if is_another {
            state.device.hears_of_another(failed.ended.place)
        } else {
            state.device.hears_of_read(failed.began)
        };
        if !is_new {
            return Verdict::Lost;
        }
        let text = failed.text.clone();
        state.device.last_error = Some(LastError { at, text });
        if state.device.state == DeviceState::NotAsked {
            state.device_is(DeviceState::Online, at);
        }
        for target in targets {
            if let Some((watched, _)) = state.collecting(target) {
                watched.missed = watched.missed.saturating_add(1);
                watched.state.last_exchange = Some(failed.exchange);
            }
        }
        let device = &mut state.device;
        device.missed = device.missed.saturating_add(1);
        device.is_silent = matches!(failed.why, Why::NoAnswer | Why::NoRoute);
        let is_at_limit = device.missed >= limit;
        let verdict =
            if device.lost.is_some() || is_another || (is_at_limit && blame == Blame::Device) {
                let reason = failed.why.down(device.missed);
                state.lose(reason, failed.why, at);
                Verdict::Lost
            } else if is_at_limit {
                Verdict::Unproven
            } else {
                if blame == Blame::Points {
                    state.doubt(targets, failed, &self.settings.limits);
                }
                Verdict::Missed
            };
        state.settle(at);
        verdict
    }

    /// The device answered for `proof` after a [`Verdict::Unproven`], so `failed` speaks against its
    /// `targets`, unless something newer than that failure was known before. Gives whether the answer
    /// counts, as [`answered`](Self::answered) does.
    pub(in crate::bacnet) fn proven(
        &self,
        answer: Answer,
        proof: Target,
        failed: &Failed,
        targets: &[Target],
    ) -> bool {
        let Some(mut state) = self.running() else {
            return false;
        };
        // The call for the proof began after that failure, so its answer counts then too.
        let is_newest = state.device.is_newest(failed.began);
        let counts = state.take(answer, &[proof]);
        if is_newest {
            state.doubt(targets, failed, &self.settings.limits);
        }
        counts
    }

    /// A call beside the regular reads found at `found` that another device answers at the address, with
    /// this `instance` if it said so. That is the same news as from a regular read, and it does not wait
    /// for the next one.
    ///
    /// Nothing is told here of such a call that the configured device answered: only a regular read ends
    /// what a replacement began.
    pub(in crate::bacnet) fn found_another(&self, found: Mark, instance: Option<u32>) {
        let Some(mut state) = self.running() else {
            return;
        };
        if !state.device.hears_of_another(found.place) {
            return;
        }
        let at = found.at;
        let text = CallError::WrongDevice.to_string();
        state.device.last_error = Some(LastError { at, text });
        state.device.is_silent = false;
        state.lose(DownReason::Replaced, Why::WrongDevice { instance }, at);
        state.settle(at);
    }

    /// Whether another device is in the place of the one configured and has not said which.
    pub(in crate::bacnet) fn has_unnamed_replacement(&self) -> bool {
        let state = self.state();
        let last = state.device.last_replacement.as_ref();
        state.device.is_replaced && last.is_some_and(|last| last.by.is_none())
    }

    /// The regular reads that were due are done.
    pub(in crate::bacnet) fn round_done(&self, late: bool) {
        let at = self.clock.now();
        if let Some(mut state) = self.running() {
            state.late_polls += u64::from(late);
            state.late = late;
            state.settle(at);
        }
    }
}

impl State {
    /// Takes the answer to a regular read of `targets`, unless something newer is known. Gives whether it
    /// did.
    fn take(&mut self, answer: Answer, targets: &[Target]) -> bool {
        let at = answer.ended.at;
        let device = &mut self.device;
        if !device.hears_of_read(answer.began) {
            return false;
        }
        device.answered = device.newest;
        device.last_answer = Some(at);
        device.missed = 0;
        device.lost = None;
        device.is_silent = false;
        device.is_replaced = false;
        self.device_is(DeviceState::Online, at);
        for (target, sample) in targets.iter().zip(answer.samples) {
            if let Some((watched, sink)) = self.collecting(target) {
                watched.is_read = true;
                watched.missed = 0;
                watched.down = None;
                watched.alone = None;
                watched.state = CollectionState {
                    collected: Collected::Polled(Reason::PollOnly),
                    last_exchange: Some(answer.exchange),
                };
                sink.send(Update::Sample(sample));
            }
        }
        self.settle(at);
        true
    }

    /// Takes every point of the device down. One that was replaced stays so when the other device
    /// falls silent or fails in another way: that brings back neither the one configured nor the
    /// right to write.
    fn lose(&mut self, reason: DownReason, why: Why, at: Moment) {
        let device = &mut self.device;
        let is_another = matches!(why, Why::WrongDevice { .. }) && !device.is_replaced;
        device.losses += u64::from(device.lost.is_none() || is_another);
        if let Why::WrongDevice { instance } = why {
            let by = instance.map(DeviceIdentity::Bacnet);
            if is_another {
                device.is_replaced = true;
                device.replacements += 1;
                device.last_replacement = Some(Replacement { at, by });
            } else if let (Some(last), Some(by)) = (&mut device.last_replacement, by) {
                last.by = Some(by);
            }
        }
        let reason = device.cause(reason);
        device.lost = Some(reason);
        let state = if device.is_replaced {
            DeviceState::Replaced
        } else {
            DeviceState::Offline
        };
        self.device_is(state, at);
        self.all_down(reason, at);
    }

    /// A call for `targets` got nothing while the device was there.
    ///
    /// A call for one point that has missed its limit finds the point at fault, so that the calls
    /// for others can be whole again. A call for several tells only that one of them may be, or that
    /// the device does not answer calls that large: they are asked for one by one from now on, and
    /// the calls for points that answer are half as large.
    fn doubt(&mut self, targets: &[Target], failed: &Failed, limits: &Limits) {
        let (why, at) = (failed.why, failed.ended.at);
        let limit = limits.misses_before_offline;
        let down_from = self.device.down_from(at);
        if let [target] = targets {
            let Some((watched, sink)) = self.collecting(target) else {
                return;
            };
            if watched.missed < limit {
                return;
            }
            let is_found_out = watched.alone.is_none();
            let before = watched.alone.map_or(Duration::ZERO, |alone| alone.wait);
            let wait = (before * 2).clamp(limits.poll_interval, limits.longest_probe_wait);
            let next = at.monotonic().saturating_add(wait);
            watched.alone = Some(Alone { wait, next });
            let down = Down {
                point: target.point,
                reason: why.down(watched.missed),
                is_alone: true,
                at: down_from,
            };
            watched.goes_down(down, Some(sink));
            if is_found_out {
                self.device.smaller = None;
            }
        } else if targets.iter().all(|target| target.missed + 1 >= limit) {
            self.device.smaller = Some(Smaller {
                points: (targets.len() / 2).max(1),
                until: at.monotonic().saturating_add(DAY),
            });
        }
    }
}
