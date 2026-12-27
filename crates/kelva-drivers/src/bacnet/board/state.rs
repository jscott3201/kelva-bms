//! The state behind the board's lock, and the changes that keep its parts in agreement.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::mem;
use std::time::Duration;

use kelva_base::clock::{Clock, Moment, MonotonicTime};
use kelva_base::id::PointId;

use crate::bacnet::values::ObjectAddress;
use crate::contract::{
    Collected, CollectionState, DeviceState, Down, DownReason, ExchangeId, Failure, LastError,
    NetworkState, Reason, Replacement, Update, UpdateSink, Usage, WriteBlocked,
};

pub(super) struct State {
    pub(super) network: NetworkState,
    pub(super) since: Moment,
    /// How often [`network`](Self::network) has changed.
    pub(super) changes: u64,
    pub(super) restarts: u64,
    pub(super) reopened: u64,
    pub(super) last_failure: Option<Failure>,
    pub(super) usage: Usage,
    pub(super) late_polls: u64,
    /// The last regular read ran late.
    pub(super) late: bool,
    /// Updates superseded in streams that have ended.
    pub(super) superseded: u64,
    pub(super) device: Device,
    pub(super) points: BTreeMap<PointId, Watched>,
    pub(super) streams: BTreeMap<u64, Stream>,
    /// The number given last to a stream, to the collection of a point or to a [`Place`].
    pub(super) last_number: u64,
}

/// A place in the order of what the board hears. What came about later has the greater one, also when
/// both have the same time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::bacnet) struct Place(u64);

/// A place in the order of what the board hears, and the time there.
#[derive(Clone, Copy, Debug)]
pub(in crate::bacnet) struct Mark {
    pub(in crate::bacnet) place: Place,
    pub(in crate::bacnet) at: Moment,
}

pub(super) struct Device {
    pub(super) state: DeviceState,
    pub(super) since: Moment,
    /// How often [`state`](Self::state) has changed.
    pub(super) changes: u64,
    pub(super) last_answer: Option<Moment>,
    /// The time of the newest sample of it that was handed on beside the regular reads: what a write read
    /// back. A regular read moves [`last_answer`](Self::last_answer), and its samples arrived no later.
    pub(super) handed_on: Option<Moment>,
    pub(super) missed: u32,
    pub(super) last_error: Option<LastError>,
    /// Why its points are down, while it is lost.
    pub(super) lost: Option<DownReason>,
    /// The last call to it brought no answer of any kind.
    pub(super) is_silent: bool,
    /// How often it was lost, whatever the reason.
    pub(super) losses: u64,
    pub(super) replacements: u64,
    pub(super) last_replacement: Option<Replacement>,
    /// Another device answered at its address, and it has not answered itself since.
    pub(super) is_replaced: bool,
    /// The place of the newest that is known of it. A regular read that began before counts for nothing.
    pub(super) newest: Place,
    /// The place where the regular read began that it answered last. Another device that was found before
    /// that is gone.
    pub(super) answered: Place,
    /// It left calls for many points unanswered, and answered for the same points one by one. That is
    /// how it is made, so a loss changes nothing of it.
    pub(super) smaller: Option<Smaller>,
}

/// A limit on the points of one call, below the usual one.
#[derive(Clone, Copy, Debug)]
pub(super) struct Smaller {
    pub(super) points: usize,
    /// When the usual number is tried again.
    pub(super) until: MonotonicTime,
}

pub(super) struct Watched {
    pub(super) address: ObjectAddress,
    pub(super) stream: u64,
    /// Tells this collection of the point from an earlier one under the same id.
    pub(super) collection: u64,
    /// Whether a sample came since the collection began or the point went down.
    pub(super) is_read: bool,
    /// How many calls in a row asked for it and got nothing usable. The device may have been silent
    /// as a whole.
    pub(super) missed: u32,
    /// Its last down mark, until it is read again.
    pub(super) down: Option<Down>,
    /// It is the reason why its calls fail, and is asked for alone and at a growing distance.
    pub(super) alone: Option<Alone>,
    pub(super) state: CollectionState,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Alone {
    pub(super) wait: Duration,
    /// When to ask for it again.
    pub(super) next: MonotonicTime,
}

pub(super) struct Stream {
    pub(super) sink: UpdateSink,
    /// How many points it still carries.
    pub(super) points: usize,
}

/// A point to read now.
#[derive(Clone, Copy, Debug)]
pub(in crate::bacnet) struct Target {
    pub(in crate::bacnet) point: PointId,
    pub(in crate::bacnet) address: ObjectAddress,
    /// Nothing was read yet since the collection began or the device came back.
    pub(in crate::bacnet) is_first: bool,
    /// How many calls in a row asked for it and got nothing usable.
    pub(in crate::bacnet) missed: u32,
    /// The last call that asked for it.
    pub(in crate::bacnet) last: Option<ExchangeId>,
    collection: u64,
}

impl Device {
    pub(super) const fn new(now: Moment) -> Self {
        Self {
            state: DeviceState::NotAsked,
            since: now,
            changes: 0,
            last_answer: None,
            handed_on: None,
            missed: 0,
            last_error: None,
            lost: None,
            is_silent: false,
            losses: 0,
            replacements: 0,
            last_replacement: None,
            is_replaced: false,
            newest: Place(0),
            answered: Place(0),
            smaller: None,
        }
    }

    /// Whether a regular read that began at `began` is newer than all that is known. It is the newest
    /// from now on if so.
    pub(super) fn hears_of_read(&mut self, began: Place) -> bool {
        let is_new = began > self.newest;
        self.newest = self.newest.max(began);
        is_new
    }

    /// Whether nothing newer is known than the regular read that began at `began`, which counted.
    pub(super) fn is_newest(&self, began: Place) -> bool {
        self.newest == began
    }

    /// Whether it is news that another device was found at `found`. It is, unless the device answered a
    /// read that began after that, or the board knew of another one already and has heard newer things
    /// since. No read that began before `found` counts from now on.
    pub(super) fn hears_of_another(&mut self, found: Place) -> bool {
        let is_newest = found > self.newest;
        self.newest = self.newest.max(found);
        is_newest || (!self.is_replaced && found > self.answered)
    }

    /// When its points go down that were found so at `at`: not before its last answer, and not before a
    /// sample of it that was handed on. No down mark is dated before a sample the driver handed on.
    ///
    /// What is found out while a read is under way is told after it, and is older than its values then. A
    /// mark from before them would look outdated to whoever keeps the newest of a point, and the point
    /// would stay as if it were answered for.
    pub(super) fn down_from(&self, at: Moment) -> Moment {
        let floors = [self.last_answer, self.handed_on].into_iter().flatten();
        floors.fold(at, |at, floor| {
            if floor.monotonic() > at.monotonic() {
                floor
            } else {
                at
            }
        })
    }

    /// Notes that a sample of it that arrived at `at` was handed on beside the regular reads.
    pub(super) fn hands_on(&mut self, at: Moment) {
        let newer = self
            .handed_on
            .filter(|was| was.monotonic() >= at.monotonic());
        self.handed_on = Some(newer.unwrap_or(at));
    }

    /// Why its points are down when `reason` says so too. That another device is in its place stands
    /// above everything else until it answers itself.
    pub(super) const fn cause(&self, reason: DownReason) -> DownReason {
        if self.is_replaced {
            DownReason::Replaced
        } else {
            reason
        }
    }
}

impl State {
    /// Whether the driver has an open link.
    pub(super) const fn is_open(&self) -> bool {
        matches!(self.network, NetworkState::Up | NetworkState::Degraded)
    }

    /// Whether nothing speaks against the device: the link is open, and it is neither lost nor replaced.
    pub(super) fn is_there(&self) -> Result<(), WriteBlocked> {
        if self.device.is_replaced {
            Err(WriteBlocked::Replaced)
        } else if !self.is_open() {
            Err(WriteBlocked::NotRunning)
        } else if let Some(reason) = self.device.lost {
            Err(WriteBlocked::DeviceLost(reason))
        } else {
            Ok(())
        }
    }

    /// Whether the device that was configured answers at its address, by what is known from the points.
    ///
    /// A point that is collected has to have an answer of it, and none of these since: the device was
    /// lost, the point went down alone, the driver failed, or the collection of the point ended or began
    /// anew. While no point is collected nothing asks who is there, so nothing is confirmed then either.
    pub(super) fn is_confirmed(&self) -> bool {
        self.collected().any(|one| one.is_read)
    }

    /// Whether the regular reads ask the device: it has a point that is collected.
    pub(super) fn is_asked(&self) -> bool {
        self.collected().next().is_some()
    }

    /// The points that somebody still collects.
    fn collected(&self) -> impl Iterator<Item = &Watched> {
        self.points.values().filter(|one| {
            let stream = self.streams.get(&one.stream);
            stream.is_some_and(|stream| stream.sink.has_reader())
        })
    }

    /// The point to ask for when the answer, or none, decides whether the device is there.
    ///
    /// The device may be there and leave this one point unanswered. So it is the one that speaks for
    /// the device best: one with the fewest misses, among those one that was read before, and if it
    /// missed none, the one with the youngest answer. Of several that are alike it is the one in the
    /// middle, because neighbours often fall silent together, such as the inputs of one module, and the
    /// first ones are asked anyway.
    pub(super) fn proof(&self) -> Option<Target> {
        let rank = |one: &Watched| {
            let is_answered = one.is_read && one.missed == 0;
            let answer = is_answered.then_some(Reverse(one.state.last_exchange));
            (one.missed, !one.is_read, answer)
        };
        let best = self.points.values().map(rank).min()?;
        let alike = self.points.iter().filter(|(_, one)| rank(one) == best);
        let alike: Vec<_> = alike.collect();
        let (point, watched) = *alike.get(alike.len() / 2)?;
        Some(watched.target(*point))
    }

    pub(super) const fn next_number(&mut self) -> u64 {
        self.last_number += 1;
        self.last_number
    }

    /// The place after all that were given so far.
    pub(super) const fn next_place(&mut self) -> Place {
        Place(self.next_number())
    }

    pub(super) fn mark(&mut self, clock: &Clock) -> Mark {
        Mark {
            place: self.next_place(),
            at: clock.now(),
        }
    }

    /// The watched point of `target` and its stream, unless its collection ended or began anew since.
    pub(super) fn collecting(&mut self, target: &Target) -> Option<(&mut Watched, &UpdateSink)> {
        let watched = self.points.get_mut(&target.point)?;
        let is_same = watched.collection == target.collection;
        let stream = self.streams.get(&watched.stream)?;
        is_same.then_some((watched, &stream.sink))
    }

    pub(super) fn unwatch(&mut self, point: PointId) {
        let Some(watched) = self.points.remove(&point) else {
            return;
        };
        if let Some(stream) = self.streams.get_mut(&watched.stream) {
            stream.sink.forget(point);
            stream.points -= 1;
            self.end_empty_streams();
        }
    }

    pub(super) fn let_go_of_unread_streams(&mut self) {
        let streams = &self.streams;
        self.points.retain(|_, watched| {
            let stream = streams.get(&watched.stream);
            stream.is_some_and(|stream| stream.sink.has_reader())
        });
        for stream in self.streams.values_mut() {
            if !stream.sink.has_reader() {
                stream.points = 0;
            }
        }
        self.end_empty_streams();
    }

    /// Ends every stream that carries no point any more, and keeps its count.
    pub(super) fn end_empty_streams(&mut self) {
        let superseded = &mut self.superseded;
        self.streams.retain(|_, stream| {
            if stream.points == 0 {
                *superseded += stream.sink.superseded();
            }
            stream.points > 0
        });
    }

    /// Marks every point down, and forgets the misses that led to it: they were the device's. A
    /// point that is down alone is asked for again as soon as the device answers.
    pub(super) fn all_down(&mut self, reason: DownReason, at: Moment) {
        let at = self.device.down_from(at);
        for (&point, watched) in &mut self.points {
            let sink = self.streams.get(&watched.stream).map(|stream| &stream.sink);
            if let Some(alone) = &mut watched.alone {
                *alone = Alone {
                    wait: Duration::ZERO,
                    next: at.monotonic(),
                };
            } else {
                watched.missed = 0;
            }
            let is_alone = false;
            watched.goes_down(
                Down {
                    point,
                    reason,
                    is_alone,
                    at,
                },
                sink,
            );
        }
    }

    pub(super) fn device_is(&mut self, device: DeviceState, at: Moment) {
        if self.device.state != device {
            self.device.state = device;
            self.device.since = at;
            self.device.changes = self.device.changes.saturating_add(1);
        }
    }

    pub(super) fn network_is(&mut self, network: NetworkState, at: Moment) {
        if self.network != network {
            self.network = network;
            self.since = at;
            self.changes = self.changes.saturating_add(1);
        }
    }

    /// Rolls the state of the device and of the regular reads up to an open network.
    pub(super) fn settle(&mut self, at: Moment) {
        let is_lost = matches!(
            self.device.state,
            DeviceState::Offline | DeviceState::Replaced
        );
        let network = if is_lost || self.late {
            NetworkState::Degraded
        } else {
            NetworkState::Up
        };
        if self.is_open() {
            self.network_is(network, at);
        }
    }
}

impl Watched {
    pub(super) const fn target(&self, point: PointId) -> Target {
        Target {
            point,
            address: self.address,
            is_first: !self.is_read,
            missed: self.missed,
            last: self.state.last_exchange,
            collection: self.collection,
        }
    }

    /// Whether the last call for it brought nothing, so that the next one may bring nothing either.
    pub(super) const fn is_doubtful(&self) -> bool {
        self.missed > 0 || self.alone.is_some()
    }

    /// Marks the point down, unless it is down for the same kind of reason already: it is the same
    /// silence, and its mark keeps the time at which it began.
    pub(super) fn goes_down(&mut self, down: Down, sink: Option<&UpdateSink>) {
        let kind = |down: &Down| (mem::discriminant(&down.reason), down.is_alone);
        if self.down.as_ref().map(kind) == Some(kind(&down)) {
            return;
        }
        self.down = Some(down);
        self.is_read = false;
        self.state.collected = not_collected(down.reason);
        if let Some(sink) = sink {
            sink.send(Update::Down(down));
        }
    }
}

/// How a point that is down for `reason` is collected.
pub(super) const fn not_collected(reason: DownReason) -> Collected {
    Collected::NotCollected(match reason {
        DownReason::Refused { .. } => Reason::Refused,
        DownReason::NoRoute => Reason::NoRoute,
        DownReason::Replaced => Reason::Replaced,
        DownReason::NoAnswer { .. }
        | DownReason::Unreadable { .. }
        | DownReason::DriverFailed
        | DownReason::DriverStopped => Reason::NoAnswer,
    })
}
