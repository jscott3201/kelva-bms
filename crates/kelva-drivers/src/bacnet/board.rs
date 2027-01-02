//! What a network's task and the holders of its halves share: the watched points, the state of the
//! device and the network, and the exchange log.
//!
//! It outlives the task, so a task that fails loses no watched point and no count. Once the driver is
//! stopped the board stays as it is then, whatever a part of the task still does. Only the account and
//! the record of a call that was cut off then are still added.
//!
//! # The order of what it hears
//!
//! Calls run beside each other, so the board may hear last what came about first. Everything that tells
//! of the device therefore has its place in one order ([`Place`]): where a call began, where it ended, and
//! where something was found. What is older than what the board already knows changes nothing: not the
//! state of the device, no count of misses, no down mark and no value.
//!
//! - A regular read counts if its call began after the newest that is known. That is the place where the
//!   last regular read that counted began, where another device was found, or where the driver failed.
//!   Whatever a call brings that began before may be from before.
//! - That another device answers counts from where it was found, so also when that call began before a
//!   newer answer. It is over only when the configured device answered a regular read that began after
//!   that place. A miss or a failure since then says nothing of who is there, and ends nothing. Once the
//!   board knows of another device, only what is newer than everything else tells more of it.
//! - What a call brings for a point counts for the collection of the point that it was made for, and not
//!   for a later one under the same id.
//!
//! So a write is allowed only while the newest that is known of who answers is an answer of the
//! configured device.

mod call;
mod copy;
mod line;
mod read_back;
mod reads;
mod requests;
mod signs;
mod state;
#[cfg(test)]
pub(super) mod tests;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bacnet_ops::limits::TokenBucket;
use kelva_base::clock::Clock;
use kelva_base::id::{DeviceId, PointId};
use kelva_base::supervision::{Calls, Heartbeat};
use tokio::sync::Notify;

pub(super) use self::call::{AllTurns, Call, Turn, Turns};
use self::copy::{Changing, Left};
use self::line::Line;
pub(super) use self::line::{InLine, Wants};
pub(super) use self::reads::{Blame, Round, Verdict, Which};
pub(super) use self::requests::{Requests, Sink};
use self::state::{Device, State, Stream, Watched, not_collected};
pub(super) use self::state::{Mark, Place, Target};
use super::settings::Checked;
use super::values::ObjectAddress;
use crate::contract::{
    Collected, CollectionState, DeviceHealth, DeviceIdentity, DeviceState, Down, DownReason,
    ExchangeLog, Failure, HealthCopy, NetworkHealth, NetworkState, PointSource, Update, Updates,
    Usage, WatchRefused, WriteBlocked,
};

pub(super) struct Board {
    pub(super) clock: Clock,
    /// Where the task of the network marks that it goes on. Nobody else does.
    pub(super) heartbeat: Heartbeat,
    /// The calls of the orders, for whoever waits for an order or for its turn behind one.
    pub(super) calls: Calls,
    pub(super) settings: Checked,
    pub(super) log: Arc<ExchangeLog>,
    /// Who asks now, for the records of the requests.
    pub(super) requests: Arc<Requests>,
    /// Tells the network's task that points are new.
    pub(super) news: Notify,
    pub(super) turns: Turns,
    /// Who may ask the device now.
    pub(super) line: Line,
    /// The share of the request rate that whoever looks for a fault may use.
    diagnose_share: Arc<TokenBucket>,
    state: Mutex<State>,
    /// The last [copy](copy) of the health. It is outside of the lock of the state.
    left: Left,
}

impl Board {
    pub(super) fn new(settings: Checked, clock: Clock, heartbeat: Heartbeat) -> Self {
        let now = clock.now();
        let limits = settings.limits;
        let state = State {
            network: NetworkState::Starting,
            since: now,
            changes: 0,
            restarts: 0,
            reopened: 0,
            last_failure: None,
            usage: Usage::default(),
            late_polls: 0,
            late: false,
            superseded: 0,
            device: Device::new(now),
            points: BTreeMap::new(),
            streams: BTreeMap::new(),
            last_number: 0,
        };
        let health = health_of(&settings, &state, 0);
        let log = Arc::new(ExchangeLog::new(
            settings.exchanges_kept,
            limits.text_octets_kept,
            settings.exchanges_waiting,
        ));
        let device = (settings.address.clone(), settings.device);
        let requests = Requests::new(clock.clone(), Arc::clone(&log), device);
        Self {
            log,
            requests: Arc::new(requests),
            news: Notify::new(),
            turns: Turns::new(),
            line: Line::default(),
            diagnose_share: Arc::new(TokenBucket::new((limits.requests_per_second / 4).max(1), 1)),
            state: Mutex::new(state),
            left: Left::first(HealthCopy { health, at: now }),
            settings,
            clock,
            heartbeat,
            calls: Calls::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // No code that can panic runs between two changes that belong together.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The state to change, or `None` once the driver was stopped: nothing changes it then.
    fn running(&self) -> Option<Changing<'_>> {
        let state = self.state();
        (state.network != NetworkState::Stopped).then(|| self.changing(state))
    }

    /// The next place in the order of what the board hears, at the time it is now.
    pub(super) fn mark(&self) -> Mark {
        self.state().mark(&self.clock)
    }

    /// Begins to collect `points`, all of them or none. The points of a device that is known to be
    /// lost are down from the start, and so are all points while the driver does not run.
    pub(super) fn watch(&self, points: Vec<PointSource>) -> Result<Updates, WatchRefused> {
        let mut state = self.running().ok_or(WatchRefused::Stopped)?;
        let mut new = BTreeMap::new();
        for PointSource {
            point,
            device,
            address,
        } in points
        {
            if device != self.settings.device {
                return Err(WatchRefused::UnknownDevice(device));
            }
            let address =
                ObjectAddress::checked(address).ok_or(WatchRefused::InvalidAddress(point))?;
            if state.points.contains_key(&point) || new.insert(point, address).is_some() {
                return Err(WatchRefused::AlreadyWatched(point));
            }
        }
        let (sink, updates) = Updates::channel();
        if new.is_empty() {
            return Ok(updates);
        }
        let at = self.clock.now();
        let is_down = matches!(state.network, NetworkState::Down { .. });
        let reason = if is_down {
            Some(state.device.cause(DownReason::DriverFailed))
        } else {
            state.device.lost
        };
        let stream = state.next_number();
        let count = new.len();
        for (point, address) in new {
            let down = reason.map(|reason| Down {
                point,
                reason,
                is_alone: false,
                at,
            });
            if let Some(down) = down {
                sink.send(Update::Down(down));
            }
            let collection = state.next_number();
            let watched = Watched {
                address,
                stream,
                collection,
                is_read: false,
                missed: 0,
                down,
                alone: None,
                state: CollectionState {
                    collected: reason.map_or(Collected::Waiting, not_collected),
                    last_exchange: None,
                },
            };
            state.points.insert(point, watched);
        }
        let points = count;
        state.streams.insert(stream, Stream { sink, points });
        drop(state);
        self.news.notify_one();
        Ok(updates)
    }

    pub(super) fn unwatch(&self, points: &[PointId]) {
        let mut state = self.state();
        for point in points {
            state.unwatch(*point);
        }
    }

    /// The named points as targets, in the order asked.
    pub(super) fn targets_of(&self, points: &[PointId]) -> Result<Vec<Target>, PointId> {
        let state = self.state();
        let target = |point: &PointId| {
            let watched = state.points.get(point).ok_or(*point)?;
            Ok(watched.target(*point))
        };
        points.iter().map(target).collect()
    }

    /// Why the device is lost, while it is.
    pub(super) fn lost(&self) -> Option<DownReason> {
        self.state().device.lost
    }

    /// Whether the device is lost and the last call to it brought no answer of any kind, so that the
    /// link may be at fault.
    pub(super) fn is_silent(&self) -> bool {
        let device = &self.state().device;
        device.lost.is_some() && device.is_silent
    }

    /// Whether something may be written to `device`, by what is known now.
    pub(super) fn may_write(&self, device: DeviceId) -> Result<(), WriteBlocked> {
        if device != self.settings.device {
            return Err(WriteBlocked::UnknownDevice(device));
        }
        let state = self.state();
        state.is_there()?;
        if state.is_confirmed() {
            Ok(())
        } else {
            Err(WriteBlocked::NotConfirmed)
        }
    }

    /// Whether what was written to `device` may be released, or looked at, by what is known now. `since` is
    /// where the question began that was to say who is there, once it was asked.
    ///
    /// No point needs to be read for it, and it does not matter whether the device is lost: whoever releases
    /// asks the device who it is anyway, and gets no answer from one that is gone. The points that are
    /// collected may be the very ones that the device never answers for, and then it counts as lost while
    /// it is there.
    ///
    /// Another device at the address does matter, until the configured one answers a regular read. When no
    /// point is collected none comes. Then only the question of the release counts, and what was found
    /// after it.
    pub(super) fn may_release(
        &self,
        device: DeviceId,
        since: Option<Place>,
    ) -> Result<(), WriteBlocked> {
        if device != self.settings.device {
            return Err(WriteBlocked::UnknownDevice(device));
        }
        let state = self.state();
        let counts = state.is_asked() || since.is_some_and(|since| state.device.newest > since);
        if state.device.is_replaced && counts {
            Err(WriteBlocked::Replaced)
        } else if !state.is_open() {
            Err(WriteBlocked::NotRunning)
        } else {
            Ok(())
        }
    }

    /// How often `device` was lost so far, also because the driver failed.
    pub(super) fn losses(&self, device: DeviceId) -> u64 {
        if device == self.settings.device {
            self.state().device.losses
        } else {
            0
        }
    }

    /// The task opens its link.
    pub(super) fn starting(&self) {
        let at = self.clock.now();
        if let Some(mut state) = self.running() {
            let is_first = state.last_failure.is_none();
            state.restarts += u64::from(!is_first);
            state.network_is(NetworkState::Starting, at);
        }
    }

    /// The link is open.
    pub(super) fn started(&self) {
        let at = self.clock.now();
        if let Some(mut state) = self.running() {
            state.network_is(NetworkState::Up, at);
        }
    }

    /// The link was closed and opened again because the device is silent.
    pub(super) fn reopened(&self) {
        if let Some(mut state) = self.running() {
            state.reopened += 1;
        }
    }

    /// The task failed. Every point is down at once, and stays so until it is read again. A device
    /// that was replaced stays so: what failed is the node's, and says nothing of who answers there.
    pub(super) fn failed(&self, failure: Failure, next_start: Duration) {
        let at = failure.at;
        let Some(mut state) = self.running() else {
            return;
        };
        state.device.newest = state.next_place();
        state.last_failure = Some(failure);
        state.network_is(NetworkState::Down { next_start }, at);
        state.late = false;
        state.device.losses += 1;
        state.device.missed = 0;
        if !state.device.is_replaced {
            state.device.lost = None;
            state.device_is(DeviceState::NotAsked, at);
        }
        let reason = state.device.cause(DownReason::DriverFailed);
        state.all_down(reason, at);
    }

    /// The task ends for good. Every point is down and every stream ends.
    pub(super) fn stopped(&self) {
        let at = self.clock.now();
        let Some(mut state) = self.running() else {
            return;
        };
        state.network_is(NetworkState::Stopped, at);
        if !state.device.is_replaced {
            state.device_is(DeviceState::NotAsked, at);
        }
        state.all_down(DownReason::DriverStopped, at);
        state.points.clear();
        for stream in state.streams.values_mut() {
            stream.points = 0;
        }
        state.end_empty_streams();
    }

    /// How the network and its device are now. This waits for whoever has the lock.
    pub(super) fn health(&self) -> NetworkHealth {
        self.log.take_in();
        health_of(&self.settings, &self.state(), self.log.dropped())
    }

    pub(super) fn collection(&self, point: PointId) -> Option<CollectionState> {
        Some(self.state().points.get(&point)?.state)
    }

    pub(super) fn memory(&self) -> u64 {
        let points = self.state().points.len() * size_of::<(PointId, Watched)>();
        let bytes = points + self.log.memory();
        bytes.try_into().unwrap_or(u64::MAX)
    }
}

/// What `state` says of a network that has these `settings`, with so many requests `unrecorded`.
fn health_of(settings: &Checked, state: &State, unrecorded: u64) -> NetworkHealth {
    let open: u64 = state
        .streams
        .values()
        .map(|one| one.sink.superseded())
        .sum();
    let device = &state.device;
    let down = state.points.values().filter(|one| one.down.is_some());
    let instance = settings.identity.instance_number();
    NetworkHealth {
        network: settings.network,
        state: state.network,
        since: state.since,
        changes: state.changes,
        restarts: state.restarts,
        reopened: state.reopened,
        last_failure: state.last_failure.clone(),
        usage: state.usage,
        late_polls: state.late_polls,
        superseded: state.superseded + open,
        unrecorded,
        devices: vec![DeviceHealth {
            device: settings.device,
            identity: Some(DeviceIdentity::Bacnet(instance)),
            state: device.state,
            since: device.since,
            changes: device.changes,
            last_answer: device.last_answer,
            missed: device.missed,
            last_error: device.last_error.clone(),
            replacements: device.replacements,
            last_replacement: device.last_replacement.clone(),
            points: state.points.len(),
            points_down: down.count(),
        }],
    }
}
