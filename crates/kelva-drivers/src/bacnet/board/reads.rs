//! What the regular reads bring, and whom a read without an answer speaks against: the device, or a
//! point that the device never answers for.

use std::time::Duration;

use kelva_base::clock::Moment;

use super::Board;
use super::state::{Alone, Smaller, State, Target};
use crate::bacnet::connection::{Answer, Failed, MOST_POINTS, Why};
use crate::bacnet::settings::{DAY, Limits};
use crate::contract::{
    Collected, CollectionState, DeviceIdentity, DeviceState, Down, DownReason, LastError, Reason,
    Replacement, Update,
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
    /// The device, as far as is known.
    Device,
    /// The points of the call: the device answered another one just before.
    Points,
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

    /// How many points the device is asked for in one call.
    pub(in crate::bacnet) fn most_points(&self) -> usize {
        let now = self.clock.now().monotonic();
        let mut state = self.state();
        let smaller = &mut state.device.smaller;
        *smaller = smaller.filter(|smaller| smaller.until > now);
        smaller.map_or(MOST_POINTS, |smaller| smaller.points)
    }

    /// The device answered a regular read of `targets`.
    pub(in crate::bacnet) fn answered(&self, answer: Answer, targets: &[Target]) {
        let Some(mut state) = self.running() else {
            return;
        };
        let device = &mut state.device;
        device.last_answer = Some(answer.at);
        if device.lost.is_some() {
            device.forget_misses();
        }
        device.missed = 0;
        device.is_replaced = false;
        state.device_is(DeviceState::Online, answer.at);
        for (target, sample) in targets.iter().zip(answer.samples) {
            if let Some((watched, sink)) = state.collecting(target) {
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
        state.settle(answer.at);
    }

    /// A regular read of `targets` got nothing usable. Gives whether the device is lost.
    ///
    /// The device is lost after a number of misses in a row that speak against it, and at once when
    /// another one answers. Then every point of it is down, and it may be said again at each failed
    /// try. A point is down alone after as many misses, the last of them in a call for nothing else
    /// while the device was there.
    pub(in crate::bacnet) fn missed(
        &self,
        failed: &Failed,
        targets: &[Target],
        blame: Blame,
    ) -> bool {
        let at = failed.at;
        let limits = &self.settings.limits;
        let Some(mut state) = self.running() else {
            return true;
        };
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
        if blame == Blame::Device {
            device.missed = device.missed.saturating_add(1);
        }
        let is_lost = device.lost.is_some()
            || device.missed >= limits.misses_before_offline
            || matches!(failed.why, Why::WrongDevice { .. });
        if is_lost {
            let reason = failed.why.down(device.missed);
            state.lose(reason, failed.why, at);
        } else if blame == Blame::Points {
            state.doubt(targets, failed.why, limits, at);
        }
        state.settle(at);
        is_lost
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
    /// Takes every point of the device down.
    fn lose(&mut self, reason: DownReason, why: Why, at: Moment) {
        let device = &mut self.device;
        device.lost = Some(reason);
        let Why::WrongDevice { instance } = why else {
            self.device_is(DeviceState::Offline, at);
            self.all_down(reason, at);
            return;
        };
        let by = instance.map(DeviceIdentity::Bacnet);
        if !device.is_replaced {
            device.is_replaced = true;
            device.replacements += 1;
            device.last_replacement = Some(Replacement { at, by });
        } else if let (Some(last), Some(by)) = (&mut device.last_replacement, by) {
            last.by = Some(by);
        }
        self.device_is(DeviceState::Replaced, at);
        self.all_down(reason, at);
    }

    /// A call for `targets` got nothing while the device was there.
    ///
    /// A call for one point that has missed its limit finds the point at fault, so that the calls
    /// for others can be whole again. A call for several tells only that one of them may be, or that
    /// the device does not answer calls that large: they are asked for one by one from now on, and
    /// the calls for points that answer are half as large.
    fn doubt(&mut self, targets: &[Target], why: Why, limits: &Limits, at: Moment) {
        let limit = limits.misses_before_offline;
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
                at,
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
