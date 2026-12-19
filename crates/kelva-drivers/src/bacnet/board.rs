//! What a network's task and the holders of its halves share: the watched points, the state of the
//! device and the network, and the exchange log.
//!
//! It outlives the task, so a task that fails loses no watched point and no count.

use std::collections::BTreeMap;
use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bacnet_ops::limits::{Account, TokenBucket, charged};
use kelva_base::clock::{Clock, Moment};
use kelva_base::id::{DeviceId, PointId};
use tokio::sync::Notify;

use super::settings::Checked;
use super::values::ObjectAddress;
use crate::contract::{
    Cause, Collected, CollectionState, Covers, DeviceHealth, DeviceState, Down, DownReason, Ended,
    ExchangeId, ExchangeLog, Failure, LastError, NetworkHealth, NetworkState, Operation, Outcome,
    PointSource, RawText, Reason, Sample, Update, UpdateSink, Updates, Usage, WatchRefused,
};

pub(super) struct Board {
    pub(super) clock: Clock,
    pub(super) settings: Checked,
    pub(super) log: ExchangeLog,
    /// Tells the network's task that points are new.
    pub(super) news: Notify,
    /// The share of the request rate that whoever looks for a fault may use.
    diagnose_share: Arc<TokenBucket>,
    state: Mutex<State>,
}

struct State {
    network: NetworkState,
    since: Moment,
    restarts: u64,
    last_failure: Option<Failure>,
    usage: Usage,
    late_polls: u64,
    /// The last regular read ran late.
    late: bool,
    /// Updates superseded in streams that have ended.
    superseded: u64,
    device: Device,
    points: BTreeMap<PointId, Watched>,
    streams: BTreeMap<u64, Stream>,
    /// The number given last to a stream or to the collection of a point.
    last_number: u64,
}

struct Device {
    state: DeviceState,
    since: Moment,
    last_answer: Option<Moment>,
    missed: u32,
    last_error: Option<LastError>,
    /// Why its points are down, while it is lost.
    lost: Option<DownReason>,
}

struct Watched {
    address: ObjectAddress,
    stream: u64,
    /// Tells this collection of the point from an earlier one under the same id.
    collection: u64,
    /// Whether a sample came since the collection began or the device was lost.
    is_read: bool,
    /// Why it is down, since its last down mark.
    down: Option<DownReason>,
    state: CollectionState,
}

struct Stream {
    sink: UpdateSink,
    /// How many points it still carries.
    points: usize,
}

/// A point to read now.
#[derive(Clone, Copy, Debug)]
pub(super) struct Target {
    pub(super) point: PointId,
    pub(super) address: ObjectAddress,
    /// Nothing was read yet since the collection began or the device came back.
    pub(super) is_first: bool,
    collection: u64,
}

/// Which of the watched points to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Which {
    All,
    Unread,
}

impl Board {
    pub(super) fn new(settings: Checked, clock: Clock) -> Self {
        let now = clock.now();
        let limits = settings.limits;
        Self {
            log: ExchangeLog::new(settings.exchanges_kept, limits.text_octets_kept),
            news: Notify::new(),
            diagnose_share: Arc::new(TokenBucket::new((limits.requests_per_second / 4).max(1), 1)),
            state: Mutex::new(State {
                network: NetworkState::Starting,
                since: now,
                restarts: 0,
                last_failure: None,
                usage: Usage::default(),
                late_polls: 0,
                late: false,
                superseded: 0,
                device: Device {
                    state: DeviceState::NotAsked,
                    since: now,
                    last_answer: None,
                    missed: 0,
                    last_error: None,
                    lost: None,
                },
                points: BTreeMap::new(),
                streams: BTreeMap::new(),
                last_number: 0,
            }),
            settings,
            clock,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // No code that can panic runs between two changes that belong together.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Begins to collect `points`, all of them or none. The points of a device that is known to be
    /// lost are down from the start, and so are all points while the driver does not run.
    pub(super) fn watch(&self, points: Vec<PointSource>) -> Result<Updates, WatchRefused> {
        let mut state = self.state();
        if state.network == NetworkState::Stopped {
            return Err(WatchRefused::Stopped);
        }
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
        let now = self.clock.now();
        let is_down = matches!(state.network, NetworkState::Down { .. });
        let reason = if is_down {
            Some(DownReason::DriverFailed)
        } else {
            state.device.lost
        };
        let stream = state.next_number();
        let count = new.len();
        for (point, address) in new {
            let collected = reason.map_or(Collected::Waiting, not_collected);
            if let Some(reason) = reason {
                let at = now;
                sink.send(Update::Down(Down { point, reason, at }));
            }
            let collection = state.next_number();
            let watched = Watched {
                address,
                stream,
                collection,
                is_read: false,
                down: reason,
                state: CollectionState {
                    collected,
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

    /// The watched points to read, in the order of their ids. A point whose stream nobody reads any
    /// more is not watched any longer.
    pub(super) fn targets(&self, which: Which) -> Vec<Target> {
        let mut state = self.state();
        state.let_go_of_unread_streams();
        let watched = state.points.iter();
        watched
            .filter(|(_, watched)| which == Which::All || !watched.is_read)
            .map(|(point, watched)| watched.target(*point))
            .collect()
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

    /// Starts the record of one call.
    pub(super) fn begin(
        &self,
        device: Option<DeviceId>,
        cause: Cause,
        operation: Operation,
    ) -> Call<'_> {
        let share =
            matches!(cause, Cause::Diagnose { .. }).then(|| Arc::clone(&self.diagnose_share));
        Call {
            board: self,
            account: Arc::new(Account::new(share)),
            device,
            cause,
            operation,
            began: self.clock.now(),
            is_open: true,
        }
    }

    /// The device answered a regular read of `targets`. The samples are theirs, in the same order.
    pub(super) fn answered(
        &self,
        at: Moment,
        exchange: ExchangeId,
        targets: &[Target],
        samples: Vec<Sample>,
    ) {
        let mut state = self.state();
        let device = &mut state.device;
        device.last_answer = Some(at);
        device.missed = 0;
        device.lost = None;
        state.device_is(DeviceState::Online, at);
        for (target, sample) in targets.iter().zip(samples) {
            if let Some((watched, sink)) = state.collecting(target) {
                watched.is_read = true;
                watched.down = None;
                watched.state = CollectionState {
                    collected: Collected::Polled(Reason::PollOnly),
                    last_exchange: Some(exchange),
                };
                sink.send(Update::Sample(sample));
            }
        }
        state.settle(at);
    }

    /// A regular read of `targets` got nothing usable. Gives the number of them in a row.
    pub(super) fn missed(
        &self,
        at: Moment,
        exchange: ExchangeId,
        targets: &[Target],
        error: String,
    ) -> u32 {
        let mut state = self.state();
        let device = &mut state.device;
        device.missed = device.missed.saturating_add(1);
        device.last_error = Some(LastError { at, text: error });
        let missed = device.missed;
        if device.state == DeviceState::NotAsked {
            state.device_is(DeviceState::Online, at);
        }
        for target in targets {
            if let Some((watched, _)) = state.collecting(target) {
                watched.state.last_exchange = Some(exchange);
            }
        }
        state.settle(at);
        missed
    }

    /// The device is lost: every point of it is down from now on. It may be said again at each
    /// failed try.
    pub(super) fn lost(&self, reason: DownReason) {
        let at = self.clock.now();
        let mut state = self.state();
        state.device.lost = Some(reason);
        let lost = match reason {
            DownReason::Replaced => DeviceState::Replaced,
            _ => DeviceState::Offline,
        };
        state.device_is(lost, at);
        state.all_down(reason, at);
        state.settle(at);
    }

    /// A regular read of all points is done.
    pub(super) fn round_done(&self, late: bool) {
        let at = self.clock.now();
        let mut state = self.state();
        state.late_polls += u64::from(late);
        state.late = late;
        state.settle(at);
    }

    /// The task opens its link.
    pub(super) fn starting(&self) {
        let at = self.clock.now();
        let mut state = self.state();
        let is_first = state.last_failure.is_none();
        state.restarts += u64::from(!is_first);
        state.network_is(NetworkState::Starting, at);
    }

    /// The link is open.
    pub(super) fn started(&self) {
        let at = self.clock.now();
        let mut state = self.state();
        state.network_is(NetworkState::Up, at);
    }

    /// The task failed. Every point is down at once, and stays so until it is read again.
    pub(super) fn failed(&self, failure: Failure, next_start: Duration) {
        let at = failure.at;
        let mut state = self.state();
        state.last_failure = Some(failure);
        state.network_is(NetworkState::Down { next_start }, at);
        state.late = false;
        state.device.missed = 0;
        state.device.lost = None;
        state.device_is(DeviceState::NotAsked, at);
        state.all_down(DownReason::DriverFailed, at);
    }

    /// The task ends for good. Every point is down and every stream ends.
    pub(super) fn stopped(&self) {
        let at = self.clock.now();
        let mut state = self.state();
        state.network_is(NetworkState::Stopped, at);
        state.device_is(DeviceState::NotAsked, at);
        state.all_down(DownReason::DriverStopped, at);
        state.points.clear();
        for stream in state.streams.values_mut() {
            stream.points = 0;
        }
        state.end_empty_streams();
    }

    pub(super) fn health(&self) -> NetworkHealth {
        let state = self.state();
        let open: u64 = state
            .streams
            .values()
            .map(|one| one.sink.superseded())
            .sum();
        let device = &state.device;
        NetworkHealth {
            network: self.settings.network,
            state: state.network,
            since: state.since,
            restarts: state.restarts,
            last_failure: state.last_failure.clone(),
            usage: state.usage,
            late_polls: state.late_polls,
            superseded: state.superseded + open,
            devices: vec![DeviceHealth {
                device: self.settings.device,
                state: device.state,
                since: device.since,
                last_answer: device.last_answer,
                missed: device.missed,
                last_error: device.last_error.clone(),
                points: state.points.len(),
            }],
        }
    }

    pub(super) fn collection(&self, point: PointId) -> Option<CollectionState> {
        Some(self.state().points.get(&point)?.state)
    }
}

impl State {
    fn next_number(&mut self) -> u64 {
        self.last_number += 1;
        self.last_number
    }

    /// The watched point of `target` and its stream, unless its collection ended or began anew since.
    fn collecting(&mut self, target: &Target) -> Option<(&mut Watched, &UpdateSink)> {
        let watched = self.points.get_mut(&target.point)?;
        let is_same = watched.collection == target.collection;
        let stream = self.streams.get(&watched.stream)?;
        is_same.then_some((watched, &stream.sink))
    }

    fn unwatch(&mut self, point: PointId) {
        let Some(watched) = self.points.remove(&point) else {
            return;
        };
        if let Some(stream) = self.streams.get_mut(&watched.stream) {
            stream.sink.forget(point);
            stream.points -= 1;
            self.end_empty_streams();
        }
    }

    fn let_go_of_unread_streams(&mut self) {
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
    fn end_empty_streams(&mut self) {
        let superseded = &mut self.superseded;
        self.streams.retain(|_, stream| {
            if stream.points == 0 {
                *superseded += stream.sink.superseded();
            }
            stream.points > 0
        });
    }

    /// Marks every point down, except those that are down for the same kind of reason already: it is
    /// the same silence, and its mark keeps the time at which it began.
    fn all_down(&mut self, reason: DownReason, at: Moment) {
        let kind = mem::discriminant(&reason);
        for (&point, watched) in &mut self.points {
            if watched.down.as_ref().map(mem::discriminant) == Some(kind) {
                continue;
            }
            watched.down = Some(reason);
            watched.is_read = false;
            watched.state.collected = not_collected(reason);
            if let Some(stream) = self.streams.get(&watched.stream) {
                stream.sink.send(Update::Down(Down { point, reason, at }));
            }
        }
    }

    fn device_is(&mut self, device: DeviceState, at: Moment) {
        if self.device.state != device {
            self.device.state = device;
            self.device.since = at;
        }
    }

    fn network_is(&mut self, network: NetworkState, at: Moment) {
        if self.network != network {
            self.network = network;
            self.since = at;
        }
    }

    /// Rolls the state of the device and of the regular reads up to an open network.
    fn settle(&mut self, at: Moment) {
        let is_lost = matches!(
            self.device.state,
            DeviceState::Offline | DeviceState::Replaced
        );
        let network = if is_lost || self.late {
            NetworkState::Degraded
        } else {
            NetworkState::Up
        };
        if matches!(self.network, NetworkState::Up | NetworkState::Degraded) {
            self.network_is(network, at);
        }
    }
}

impl Watched {
    fn target(&self, point: PointId) -> Target {
        Target {
            point,
            address: self.address,
            is_first: !self.is_read,
            collection: self.collection,
        }
    }
}

/// How a point that is down for `reason` is collected.
const fn not_collected(reason: DownReason) -> Collected {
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

/// One call to the stack while it runs, and then its record in the exchange log.
///
/// The record is written whatever happens to the call: one that is dropped before its end, because
/// its caller left or the driver failed, is recorded as abandoned with what it had cost by then.
pub(super) struct Call<'a> {
    board: &'a Board,
    account: Arc<Account>,
    device: Option<DeviceId>,
    cause: Cause,
    operation: Operation,
    pub(super) began: Moment,
    is_open: bool,
}

impl Call<'_> {
    /// Runs a part of the call, with every request it sends on the call's account.
    pub(super) async fn charge<F: Future>(&self, part: F) -> F::Output {
        charged(Arc::clone(&self.account), part).await
    }

    /// When the answer arrived that ended the call at `ended`.
    ///
    /// With more than one request it is not known which of their answers brought a value. The time
    /// at which the call began is then given, so that no value looks fresher than it is.
    pub(super) fn arrived(&self, ended: Moment) -> Moment {
        if self.account.requests() <= 1 {
            ended
        } else {
            self.began
        }
    }

    /// Records the end of the call.
    pub(super) fn end(
        mut self,
        ended: Moment,
        outcome: Outcome,
        texts: Vec<RawText>,
    ) -> ExchangeId {
        self.record(ended, outcome, texts)
    }

    fn record(&mut self, ended: Moment, outcome: Outcome, texts: Vec<RawText>) -> ExchangeId {
        self.is_open = false;
        let (requests, waited) = (self.account.requests(), self.account.throttled());
        let mut state = self.board.state();
        let spent = state.usage.of(self.cause);
        spent.exchanges += 1;
        spent.requests += u64::from(requests);
        spent.waited += waited;
        drop(state);
        self.board.log.record(Ended {
            covers: Covers::Call { requests, waited },
            device: self.device,
            cause: self.cause,
            operation: self.operation,
            began: self.began,
            ended,
            outcome,
            texts,
        })
    }
}

impl Drop for Call<'_> {
    fn drop(&mut self) {
        if self.is_open {
            let ended = self.board.clock.now();
            self.record(ended, Outcome::Abandoned, Vec::new());
        }
    }
}
