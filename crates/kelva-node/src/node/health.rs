//! How the parts that run are doing, and the lines in the log when that changes.
//!
//! Nobody reads a line for each value, frame or message, so there is none. Each part has one line at the start and
//! one for each change of its state after that, with the counts as they are then. The node looks once a second at
//! most, by the clock that it was given, so a part that changes all the time fills no disk. The line of a network or
//! a device says how many changes of its state since the line before have none, as `held_back`.
//!
//! The streams of the API are not here, because `kelva-api` says nothing about them.

use std::convert::Infallible;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use kelva_api::ApiFootprint;
use kelva_base::clock::{Clock, MonotonicTime};
use kelva_base::store::{Checkpoints, LongHold, ReadTime, ReadTimes, Store, StoreError};
use kelva_drivers::contract::{
    DeviceHealth, DeviceIdentity, DeviceState, FailureKind, NetworkHealth, NetworkState, ReadHalf,
};
use kelva_faults::recorder::{self, Monitor, Now, Unknown};
use kelva_points::collection::{Collector, Counts};
use kelva_points::command::{NodeCommands, Orphans};
use kelva_points::table::LatestValues;
use kelva_runtime::rule::Footprint;
use kelva_runtime::scan::ThreadMeter;
use tokio::task::spawn_blocking;
use tokio::time::sleep;
use tracing::{error, info, warn};

use super::flash::FlashWear;

/// How long it is from one look to the next.
pub(super) const LOOK: Duration = Duration::from_secs(1);

/// How the parts of a node are doing.
#[derive(Clone, Debug)]
pub struct Health {
    /// The driver and its devices.
    pub network: NetworkHealth,
    /// What became of the updates of the driver.
    pub values: Counts,
    /// The frames of the rule, and the events that are stored of them.
    pub rule: recorder::Status,
    /// The ledger of the claims.
    pub ledger: Ledger,
    /// How the store moves its write-ahead log into the database.
    pub checkpoints: Checkpoints,
    /// Who held the lock of the store for long since the node started.
    pub long_holds: Vec<LongHold>,
    /// Who reads the store now, and who did for long.
    pub read_times: ReadTimes,
}

/// How the ledger of the claims is doing.
#[derive(Clone, Debug)]
pub struct Ledger {
    /// How many claims are not over.
    pub open: usize,
    /// How many of them stand in the store as they did before. Nothing more can be stored while that is so for
    /// longer than a moment.
    pub unrecorded: usize,
    /// Why nothing can be stored, until something can be again. The node writes nothing new meanwhile. When the store
    /// was only busy, each new write is still tried.
    pub storage_error: Option<StoreError>,
    /// The slots of the node's levels that hold a value which no claim stands for.
    pub orphans: Orphans,
}

/// Where the health of a node comes from, and how much memory its parts take. It also says how a part is doing that has
/// ended.
pub(super) struct Sources {
    pub(super) read: Arc<dyn ReadHalf>,
    pub(super) collector: Arc<Collector>,
    pub(super) monitor: Monitor,
    pub(super) commands: NodeCommands,
    pub(super) latest: LatestValues,
    /// One for each rule.
    pub(super) engines: Vec<Footprint>,
    pub(super) api: ApiFootprint,
    /// The number of this start, and that of the entry in the journal with which it began.
    pub(super) start: u64,
    pub(super) began: u64,
    /// It keeps the store open, so whoever stops the node drops this first.
    pub(super) store: Store,
    /// How worn the flash with its file is.
    pub(super) flash: Arc<FlashWear>,
    /// What each scan thread counts, with the name of the thread.
    pub(super) scan_threads: Vec<(String, ThreadMeter)>,
}

impl Sources {
    /// Asks every part how it is doing. That takes the locks of nearly all of them.
    pub(super) fn health(&self) -> Health {
        self.with(self.read.health())
    }

    /// The same for the log, which takes the [copy](ReadHalf::health_copy) that the driver has left.
    fn for_the_log(&self) -> Health {
        self.with(self.read.health_copy().health.clone())
    }

    fn with(&self, network: NetworkHealth) -> Health {
        let open = self.commands.open_claims();
        Health {
            network,
            values: self.collector.counts(),
            rule: self.monitor.status(),
            ledger: Ledger {
                open: open.len(),
                unrecorded: open.iter().filter(|claim| !claim.is_recorded).count(),
                storage_error: self.commands.storage_error(),
                orphans: self.commands.orphans(),
            },
            checkpoints: self.store.checkpoints(),
            long_holds: self.store.long_holds(),
            read_times: self.store.read_times(),
        }
    }
}

/// When the node looks. Its clock decides that, and a timer only waits for it.
#[derive(Debug)]
pub(super) struct Pace {
    clock: Clock,
    last: Option<MonotonicTime>,
}

impl Pace {
    pub(super) const fn by(clock: Clock) -> Self {
        Self { clock, last: None }
    }

    /// How long it is until the next look. Zero when that is now, and the one after it is a whole [`LOOK`] away then.
    pub(super) fn left(&mut self) -> Duration {
        let now = self.clock.now().monotonic();
        let passed = self.last.and_then(|last| now.checked_duration_since(last));
        let left = passed.map_or(Duration::ZERO, |passed| LOOK.saturating_sub(passed));
        if left.is_zero() {
            self.last = Some(now);
        }
        left
    }
}

/// Logs the health of a node when it changes.
pub(super) struct Told {
    pub(super) sources: Arc<Sources>,
    pub(super) pace: Pace,
    /// What the log says.
    last: Option<Health>,
}

impl fmt::Debug for Told {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Told").finish_non_exhaustive()
    }
}

impl Told {
    pub(super) fn new(sources: Sources, clock: Clock) -> Self {
        Self {
            sources: Arc::new(sources),
            pace: Pace::by(clock),
            last: None,
        }
    }

    /// Looks at the parts once a second. Nothing is lost when this is dropped.
    ///
    /// The look has a thread of its own, one at a time. When a part hangs with its lock, that look waits for it, and there
    /// is no other one until it has come back. The log says nothing of the health meanwhile, and nobody else waits. The
    /// driver is the exception, and what the log says of it can be a second older for that.
    pub(super) async fn follow(&mut self) -> Infallible {
        loop {
            let mut left = self.pace.left();
            if left.is_zero() {
                let sources = Arc::clone(&self.sources);
                if let Ok(health) = spawn_blocking(move || sources.for_the_log()).await {
                    health.tell(self.last.as_ref());
                    self.last = Some(health);
                }
                left = LOOK;
            }
            sleep(left).await;
        }
    }
}

impl Health {
    /// Logs each part that is in another state than `before`, or all of them without one.
    fn tell(&self, before: Option<&Self>) {
        let network = &self.network;
        if before.map(|it| state_of_network(&it.network)) != Some(state_of_network(network)) {
            tell_network(
                network,
                held_back(before.map(|it| it.network.changes), network.changes),
            );
        }
        for (place, device) in network.devices.iter().enumerate() {
            let before = before.and_then(|it| it.network.devices.get(place));
            if before.map(state_of_device) != Some(state_of_device(device)) {
                tell_device(
                    device,
                    held_back(before.map(|it| it.changes), device.changes),
                );
            }
        }
        if before.map(|it| state_of_values(&it.values)) != Some(state_of_values(&self.values)) {
            tell_values(&self.values);
        }
        if before.map(|it| state_of_rule(&it.rule)) != Some(state_of_rule(&self.rule)) {
            tell_rule(&self.rule);
        }
        tell_ledger(before.map(|it| &it.ledger), &self.ledger);
        tell_checkpoints(before.map(|it| &it.checkpoints), &self.checkpoints);
        tell_long_holds(before.map_or(&[], |it| &it.long_holds), &self.long_holds);
        let long_before = before.map_or(&[][..], |it| &it.read_times.long);
        tell_long_reads(long_before, &self.read_times.long);
    }
}

/// How many changes of a state have no line: all but the last one since the look before. `None` for none. What came
/// about before the first look is no change to whoever reads the log.
pub(super) fn held_back(before: Option<u64>, now: u64) -> Option<u64> {
    let changes = now.checked_sub(before?)?;
    changes.checked_sub(1).filter(|held_back| *held_back > 0)
}

/// The count tells of a state that went and came back between two looks.
const fn state_of_network(network: &NetworkHealth) -> (NetworkState, u64, u64) {
    (network.state, network.restarts, network.changes)
}

fn tell_network(health: &NetworkHealth, held_back: Option<u64>) {
    let (network, restarts, reopened) = (health.network, health.restarts, health.reopened);
    let (late_polls, superseded) = (health.late_polls, health.superseded);
    let failure = health.last_failure.as_ref().map(|it| match it.kind {
        FailureKind::Link => "the link",
        FailureKind::Panicked => "a panic",
    });
    let state = match health.state {
        NetworkState::Starting => "starting",
        NetworkState::Up => "up",
        NetworkState::Degraded => "degraded",
        NetworkState::Down { .. } => "down",
        NetworkState::Stopped => "stopped",
    };
    if matches!(health.state, NetworkState::Starting | NetworkState::Up) {
        info!(
            %network, state, restarts, reopened, failure, late_polls, superseded, held_back, "network"
        );
    } else {
        warn!(
            %network, state, restarts, reopened, failure, late_polls, superseded, held_back, "network"
        );
    }
}

/// The last one is the name of the device that took its place. It says that name later than it is found out.
fn state_of_device(
    device: &DeviceHealth,
) -> (DeviceState, u64, u64, usize, Option<&DeviceIdentity>) {
    let replaced_by = device.last_replacement.as_ref();
    let replaced_by = replaced_by.and_then(|it| it.by.as_ref());
    let (state, changes, down) = (device.state, device.changes, device.points_down);
    (state, changes, device.replacements, down, replaced_by)
}

pub(super) fn tell_device(health: &DeviceHealth, held_back: Option<u64>) {
    let name = |identity: &DeviceIdentity| match identity {
        DeviceIdentity::Bacnet(instance) => instance.to_string(),
        other => format!("{other:?}"),
    };
    let device = health.device;
    let identity = health.identity.as_ref().map(name);
    let (points, points_down, missed) = (health.points, health.points_down, health.missed);
    let replacements = health.replacements;
    let replaced_by = health.last_replacement.as_ref();
    let replaced_by = replaced_by.and_then(|it| it.by.as_ref()).map(name);
    let state = match health.state {
        DeviceState::NotAsked => "not asked",
        DeviceState::Online => "online",
        DeviceState::Offline => "offline",
        DeviceState::Replaced => "replaced",
    };
    let is_well = match health.state {
        DeviceState::NotAsked => true,
        DeviceState::Online => points_down == 0,
        DeviceState::Offline | DeviceState::Replaced => false,
    };
    if is_well {
        info!(
            %device, state, identity, points, points_down, replacements, replaced_by, held_back, "device"
        );
    } else {
        // It can quote the device, and a text in a field is escaped.
        let error = health.last_error.as_ref().map(|it| it.text.as_str());
        warn!(
            %device, state, identity, points, points_down, missed, replacements, replaced_by, held_back, error,
            "device"
        );
    }
}

/// Whether there are any of the updates that should never come.
const fn state_of_values(counts: &Counts) -> [bool; 3] {
    let Counts {
        unknown,
        after_now,
        device_ahead,
        ..
    } = counts;
    [*unknown > 0, *after_now > 0, *device_ahead > 0]
}

fn tell_values(counts: &Counts) {
    let Counts {
        samples,
        downs,
        outdated,
        disabled,
        unknown,
        after_now,
        device_ahead,
        furthest_ahead,
    } = *counts;
    let ahead_s = furthest_ahead.as_secs();
    if state_of_values(counts) == [false; 3] {
        info!(samples, downs, outdated, disabled, "values");
    } else {
        warn!(
            samples,
            downs, outdated, disabled, unknown, after_now, device_ahead, ahead_s, "values"
        );
    }
}

/// How the frames come.
const fn frames(status: &recorder::Status) -> &'static str {
    match status.now {
        Now::Says { .. } => "come",
        Now::Unknown(Unknown::NoFrameYet) => "none yet",
        Now::Unknown(Unknown::Silent { .. }) => "silent",
        Now::Unknown(Unknown::Ended) => "ended",
    }
}

/// How the events are stored. A recorder can know that it stores none also while none waits. When none runs, the rest is
/// what the last one found, and nobody stores anything.
const fn storage(status: &recorder::Status) -> &'static str {
    if matches!(status.now, Now::Unknown(Unknown::Ended)) {
        "ended"
    } else if status.file_is_gone {
        "file is gone"
    } else if status.storage_fails {
        "fails"
    } else {
        "works"
    }
}

const fn state_of_rule(status: &recorder::Status) -> (&'static str, &'static str, [bool; 3]) {
    let is_lost = [
        status.events_lost > 0,
        status.frames_dropped > 0,
        status.frames_refused > 0,
    ];
    (frames(status), storage(status), is_lost)
}

pub(super) fn tell_rule(status: &recorder::Status) {
    let (frames, storage, is_lost) = state_of_rule(status);
    let recorder::Status {
        frames_dropped,
        frames_refused,
        events_waiting,
        events_lost,
        ..
    } = *status;
    let is_well = matches!(frames, "come" | "none yet") && is_lost == [false; 3];
    let error = status.last_error.as_ref().map(|it| it.error.to_string());
    if storage != "works" {
        error!(
            frames,
            storage,
            events_waiting,
            events_lost,
            frames_dropped,
            frames_refused,
            error,
            "fault rule"
        );
    } else if is_well {
        info!(frames, storage, "fault rule");
    } else {
        warn!(
            frames,
            storage, events_waiting, events_lost, frames_dropped, frames_refused, "fault rule"
        );
    }
}

/// What is wrong with the checkpoints of the store.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Trouble {
    Fails,
    IsLong,
}

fn trouble_of(checkpoints: &Checkpoints) -> Option<Trouble> {
    if checkpoints.failed.is_some() {
        Some(Trouble::Fails)
    } else {
        checkpoints.is_long().then_some(Trouble::IsLong)
    }
}

/// There is no line while all is well, also not at the start: the store does this for itself, and few people know of
/// it.
pub(super) fn tell_checkpoints(before: Option<&Checkpoints>, now: &Checkpoints) {
    let trouble = trouble_of(now);
    if before.and_then(trouble_of) == trouble {
        return;
    }
    let seconds = |time: Option<Duration>| time.map(|time| time.as_secs());
    let (last_s, running_s) = (seconds(now.last), seconds(now.running));
    let error = now.failed.as_ref().map(ToString::to_string);
    match trouble {
        Some(Trouble::Fails) => error!(
            last_s,
            error, "the store cannot move its log into the database, and the log grows"
        ),
        Some(Trouble::IsLong) => warn!(
            last_s,
            running_s, "the store takes long to move its log into the database"
        ),
        None => info!(last_s, "the store moves its log into the database again"),
    }
}

/// The store counts a hold once until one of the same crate is quick again, so each that it counts has a line.
pub(super) fn tell_long_holds(before: &[LongHold], now: &[LongHold]) {
    for hold in now {
        let told = before.iter().find(|it| it.by == hold.by);
        if told.map_or(0, |it| it.told) == hold.told {
            continue;
        }
        let held_s = hold.lasted.as_secs();
        match hold.by {
            Some(by) => warn!(by, held_s, "a part of the node held the store for long"),
            None => warn!(
                held_s,
                "a program outside of the node held the store for long"
            ),
        }
    }
}

/// Each long reading has one line, while it goes on or after it. The store names one for as long as it is open, and then until
/// 32 later ones are over. So what it named at the look before is all that has a line already. The highest number of them does
/// not say that: one that began earlier can be long, or over, after a later one was told.
pub(super) fn tell_long_reads(before: &[ReadTime], now: &[ReadTime]) {
    for read in now {
        if before.iter().all(|it| it.number != read.number) {
            let (by, read_s) = (read.by, read.lasts.as_secs());
            warn!(by, read_s, "a part of the node read the store for long");
        }
    }
}

/// Only a try to store something changes the error, so one with other words each time has a line for each try at most.
/// After every failure the ledger waits for twice as long, up to a minute.
pub(super) fn tell_ledger(before: Option<&Ledger>, now: &Ledger) {
    if before.map(Ledger::state) != Some(now.state()) {
        now.tell();
    }
}

impl Ledger {
    /// Why it cannot store, and how many slots hold a value without a claim.
    const fn state(&self) -> (Option<&StoreError>, usize) {
        (self.storage_error.as_ref(), self.orphans.found.len())
    }

    fn tell(&self) {
        let (open, unrecorded) = (self.open, self.unrecorded);
        let (orphans, not_read) = (self.orphans.found.len(), self.orphans.not_read.len());
        match &self.storage_error {
            Some(error) => {
                let error = error.to_string();
                error!(
                    open,
                    unrecorded, orphans, not_read, error, "the ledger cannot store"
                );
            }
            None if orphans > 0 => warn!(open, orphans, not_read, "ledger"),
            None => info!(open, orphans, not_read, "ledger"),
        }
        for orphan in &self.orphans.found {
            let (point, level, slot) = (orphan.point, orphan.level.code(), orphan.slot);
            warn!(%point, level, slot, "a slot of the node holds a value without a claim");
        }
    }
}
