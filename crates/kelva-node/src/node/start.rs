//! Starts the parts, one after another.

use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use kelva_api::{State, WatchedRule, serve};
use kelva_base::clock::{BootId, Clock};
use kelva_base::journal;
use kelva_base::store::{Shape, Store, WRITER_SHAPE, start as start_counter};
use kelva_base::supervision::{Fence, Heartbeat};
use kelva_base::time_zone::TimeZone;
use kelva_drivers::bacnet::{InvalidSettings, NetworkSettings};
use kelva_drivers::contract::Driver;
use kelva_faults::reader::EventReader;
use kelva_faults::recorder::{Backlog, Monitor, Now, Unknown};
use kelva_faults::store::{SHAPE as EVENTS_SHAPE, StoreError as EventsError};
use kelva_points::collection::Collector;
use kelva_points::command::{Boot, CommandPath, CommandSettings, Commands, LEDGER_SHAPE};
use kelva_points::point::Point;
use kelva_points::table::Intake;
use kelva_runtime::instance::Instance;
use kelva_runtime::losses::Losses;
use kelva_runtime::record;
use kelva_runtime::scan::ScanPool;
use kelva_runtime::sink::frame_queue;
use kelva_runtime::snapshot;
use kelva_runtime::state_writer::Captures;
use tokio::sync::{oneshot, watch};
use tokio::task::spawn_blocking;
use tokio::time::timeout;
use tracing::{info, warn};

use super::health::Sources;
use super::journal::Journal;
use super::lock::StoreLock;
use super::parts::{Api, Authority, Parts, Recorded, RunningDriver, Task, cause_of};
use super::records::{Records, Stored};
use super::timekeeping::{Timekeeping, Watch};
use super::zone_data::{self, ZoneDataChanged};
use super::{Ended, Outside, Part, StartFailed, claims, snapshots, specs};
use crate::configuration::Configuration;

/// How long one step at the disk may take. Another process can keep the store busy for five seconds at a time.
pub(super) const LONGEST_STEP: Duration = Duration::from_secs(20);

/// How many frames of the rule wait for the recorder. It can be held up for five seconds and more by a busy disk, and
/// then a frame that finds no room is lost. At the 5 s period of AHU-0039 that is more than five minutes of the rule;
/// a rule with a shorter period gets less time, and at 1 s, the shortest, it is about a minute.
const FRAMES: NonZeroUsize = NonZeroUsize::MIN.saturating_add(63);

/// How many threads run the rules. One is enough for the one rule that there is.
const SCAN_THREADS: NonZeroUsize = NonZeroUsize::MIN;

/// How many connections wait at the port until the API takes them.
const BACKLOG: u32 = 128;

/// Every table that a running node has in the store. When the node begins to open those of another crate, they
/// belong in here too.
pub(super) const TABLES: [Shape; 15] = {
    let [
        programs,
        program_revisions,
        program_engines,
        program_files,
        bindings,
        binding_inputs,
    ] = record::SHAPES;
    [
        WRITER_SHAPE,
        start_counter::SHAPE,
        journal::SHAPE,
        journal::SUBJECT_SHAPE,
        journal::SERVICE_SHAPE,
        journal::IDENTITY_SHAPE,
        EVENTS_SHAPE,
        LEDGER_SHAPE,
        programs,
        program_revisions,
        program_engines,
        program_files,
        bindings,
        binding_inputs,
        snapshot::SHAPE,
    ]
};

/// The tables of an earlier build that no part has any more. A store with one of them is refused, because what is in it would
/// be missing without a word.
const NO_LONGER: [&str; 1] = ["faults_event"];

/// Starts every part and puts it into `parts`. Gives what tells how they do. After an error, those that are in
/// `parts` run.
pub(super) async fn start<Connect>(
    configuration: &Configuration,
    outside: Outside<Connect>,
    asked: &watch::Receiver<bool>,
    parts: &mut Parts,
) -> Result<Sources, StartFailed>
where
    Connect: FnOnce(NetworkSettings, Clock, Heartbeat) -> Result<Driver, InvalidSettings>,
{
    let Outside {
        clock,
        timekeeping,
        boot,
        port,
        connect,
        ..
    } = outside;
    // Every part shows it here when it is up, and what becomes of it after that.
    let supervisor = &parts.supervisor;
    supervisor.add(Part::Store, specs::STORE);
    let file: Arc<Path> = configuration.store().into();

    go_on(asked)?;
    let path = Arc::clone(&file);
    let lock = on_disk(Part::Store, move || StoreLock::take(&path)).await?;
    let lock = lock.map_err(StartFailed::Lock)?;
    let held = lock.path().to_owned();
    parts.locks.push(lock);

    go_on(asked)?;
    let path = Arc::clone(&file);
    let store = on_disk(Part::Store, move || Store::open(&path)).await?;
    let store = store.map_err(StartFailed::Store)?;
    parts.store = Some(store.clone());

    go_on(asked)?;
    let path = Arc::clone(&file);
    let another = move || StoreLock::take_another(&path, &held);
    let another = on_disk(Part::Store, another).await?;
    parts.locks.extend(another.map_err(StartFailed::Lock)?);

    // No other node can have the store now, and nothing of this one uses it yet.
    go_on(asked)?;
    let (counted, by_clock, in_boot) = (store.clone(), clock.clone(), boot.clone());
    let zone = zone_data::of_the_site(configuration).clone();
    let count = move || count_this_start(&counted, timekeeping, by_clock, in_boot, &zone);
    let (start, journal, mut watch) = on_disk(Part::Store, count).await??;
    let trust = watch.trust();
    let (stamps, recorder_id) = (journal.stamps(), journal.recorder());
    let records = Records::of(configuration, &journal);
    supervisor.keep(journal);
    let losses = Losses::new(clock.clone());
    let told = losses.clone();
    watch.on_time_lost(move |before, after| told.clock_stepped(before, after));
    supervisor.watches_the_clock(watch);
    info!(start, "this start has its number");
    zone_data::tell(zone_data::of_the_site(configuration));
    supervisor.runs(Part::Store);

    go_on(asked)?;
    let (rule, equipment) = (Arc::clone(configuration.rule()), configuration.equipment());
    let events = store.clone();
    let (queue, frames) = frame_queue(FRAMES);
    let clock_of_frames = clock.clone();
    let backlog = Backlog::of(
        &rule,
        equipment,
        stamps,
        recorder_id,
        frames,
        clock_of_frames,
    );
    let turn = backlog.next_turn();
    let recorder = on_disk(Part::Recorder, move || turn.open(&events)).await?;
    let recorder = recorder.map_err(|error| StartFailed::Events(Part::Recorder, error))?;
    match recorder.cannot_store() {
        None => {}
        // It keeps the events and tries again by itself.
        Some(EventsError::Busy) => {
            warn!("the store is busy, so the fault events wait until it is free");
        }
        Some(error) => return Err(StartFailed::Events(Part::Recorder, error)),
    }

    go_on(asked)?;
    let heartbeat = supervisor.watch(Part::Loader, specs::LOADER);
    let loader = parts.engines.next_turn().start(heartbeat);
    let loader = loader.map_err(|error| StartFailed::Thread(Part::Loader, error))?;
    supervisor.serves(Part::Loader, parts.engines.clone(), Box::new(loader));

    go_on(asked)?;
    let heartbeat = supervisor.watch(Part::Driver, specs::DRIVER);
    let driver = connect(configuration.network().clone(), clock.clone(), heartbeat);
    let driver = driver.map_err(StartFailed::Driver)?;
    let Driver {
        read, write, task, ..
    } = driver;
    parts.driver = Some(RunningDriver {
        read: Arc::clone(&read),
        task,
    });
    supervisor.runs(Part::Driver);

    go_on(asked)?;
    let settings = CommandSettings {
        table: configuration.level_table().clone(),
        allowed: allowed(configuration),
        boot: Boot {
            id: boot.clone(),
            clock: trust.clone(),
        },
    };
    let path_clock = clock.clone();
    let heartbeat = supervisor.watch(Part::Commands, specs::COMMANDS);
    let claims = store.clone();
    let path = move || CommandPath::open(settings, write, &claims, path_clock, heartbeat);
    let path = on_disk(Part::Commands, path).await?;
    let (path, commands) = path.map_err(StartFailed::Commands)?;
    let by = claims::writer().map_err(|error| ended(Part::Commands, error.to_string()))?;
    tell_of_the_ledger(&commands);
    for (claim, point) in path.claims_off_loopback() {
        warn!(
            %claim, %point,
            "a claim cannot end, because its device is not on the loopback interface; give the device its \
             loopback address back, or release the value on it by hand"
        );
    }
    let authority = parts.authority.insert(Authority {
        ledger: claims::ledger_of(&commands),
        commands: commands.clone(),
        by,
        path: None,
    });

    // The driver reads from here on, and the command path may ask it for what the ledger holds from before.
    let points = configuration.points().iter().map(|it| it.point.clone());
    let intake = Intake::new(points, clock.clone(), start);
    let intake = intake.map_err(StartFailed::Point)?;
    let latest = intake.latest_values();
    let sources = configuration.points().iter().map(|it| it.source.clone());
    let updates = read.watch(sources.collect());
    let mut updates = updates.map_err(StartFailed::Watch)?;
    let heartbeat = supervisor.watch(Part::Collection, specs::COLLECTION);
    let collector = Arc::new(Collector::new(intake, heartbeat));
    let taking = Arc::clone(&collector);
    let collection = async move {
        taking.run(&mut updates).await;
        Ok(())
    };
    parts.collection = Some(Task::spawn(collection));
    supervisor.runs(Part::Collection);
    authority.path = Some(Task::spawn(async move { match path.run().await {} }));
    supervisor.runs(Part::Commands);

    go_on(asked)?;
    let rule = configuration.rule();
    let bound = rule.bind(configuration.inputs().iter().cloned(), &latest);
    let bound = bound.map_err(StartFailed::Rule)?;
    let heartbeat = supervisor.watch(Part::Recorder, specs::RECORDER);
    let recording = recorder.start(heartbeat);
    let recording = recording.map_err(|error| StartFailed::Thread(Part::Recorder, error))?;
    recording.begin();
    let monitor = recording.monitor();
    parts.recording = Some(Recorded {
        recording,
        has_ended: has_ended(monitor.clone()),
    });
    supervisor.runs(Part::Recorder);

    // Command authority has every claim from before by now, and no frame has run.
    go_on(asked)?;
    let (at, path, by_clock) = (store.clone(), Arc::clone(&file), clock.clone());
    let stored = move || records.store(&at, &path, &by_clock);
    let told = on_disk(Part::Scan, stored).await?.and_then(Stored::tell);
    let may_run = told.map_err(StartFailed::NotRecorded)?;

    let captures = Captures::of(snapshots::this_start(start, &boot));
    parts.captures = Some(captures.clone());
    snapshots::start(supervisor, store.clone(), captures, clock.clone()).await?;

    supervisor.add(Part::Scan, specs::SCAN);
    let heartbeat = || supervisor.heartbeat(Part::Scan);
    let scan = ScanPool::start(SCAN_THREADS, &latest, &clock, &trust, heartbeat);
    let scan = scan.map_err(|error| StartFailed::Thread(Part::Scan, error))?;
    let scan = parts.scan.insert(scan);
    for (thread, meter) in scan.meters() {
        let meter = meter.clone();
        // In this order, because the thread counts a frame before it tells of it.
        supervisor.reads(thread, move || (meter.take_overran(), meter.overruns()));
    }
    let start = if may_run {
        Instance::start
    } else {
        Instance::start_parked
    };
    let instance = start(bound, equipment, clock.now(), &parts.engines, &losses);
    // Nothing else waits for the thread yet, so this does not wait either.
    let added = scan.add(equipment, instance, queue);
    added.map_err(|died| ended(Part::Scan, died.to_string()))?;
    supervisor.runs(Part::Scan);

    go_on(asked)?;
    let sources = Sources {
        read,
        collector,
        monitor: monitor.clone(),
        commands: commands.clone(),
        store,
    };
    let events = on_disk(Part::Api, move || EventReader::open(&file)).await?;
    let fence = Fence::default();
    let pass = fence.pass();
    let of_the_api = on_disk(Part::Api, move || commands.for_part(pass)).await?;
    let of_the_api = of_the_api.map_err(|error| StartFailed::Claims(Part::Api, error))?;
    let state = State {
        clock,
        points: latest,
        events: events.map_err(|error| StartFailed::Events(Part::Api, error))?,
        rules: vec![WatchedRule {
            rule: rule.id().to_owned(),
            equipment,
            monitor,
        }],
        commands: of_the_api,
        boot,
        commands_per_minute: configuration.commands_per_minute(),
    };
    go_on(asked)?;
    let listener = port.listen(BACKLOG).map_err(StartFailed::Listen)?;
    // The one that the socket has: the file may leave the port to the operating system. A program that starts the node
    // waits for this line, so it comes before the first answer.
    let address = listener.local_addr().map_err(StartFailed::Listen)?;
    info!(api = %address, "the API listens");
    let (stop, stopped) = oneshot::channel();
    let stopped = async move {
        // It is told to stop, or nobody can tell it any more.
        let _ = stopped.await;
    };
    let heartbeat = supervisor.watch(Part::Api, specs::API);
    let api = async move {
        let ended = serve(listener, state, heartbeat, stopped).await;
        ended.map_err(|error| error.to_string())
    };
    parts.api = Some(Api {
        stop,
        task: Task::spawn(api),
        fence,
    });
    supervisor.runs(Part::Api);
    Ok(sources)
}

/// Asks whether the recorder has ended. That takes the lock of its monitor.
pub(super) fn has_ended(monitor: Monitor) -> Arc<dyn Fn() -> bool + Send + Sync> {
    Arc::new(move || monitor.status().now == Now::Unknown(Unknown::Ended))
}

fn ended(part: Part, cause: String) -> StartFailed {
    StartFailed::Ended(Ended { part, cause })
}

/// Whether the node is to stop. Without its sender nobody could ask for that any more, so that counts as well.
pub(super) fn is_asked(asked: &watch::Receiver<bool>) -> bool {
    *asked.borrow() || asked.has_changed().is_err()
}

/// Ends the start when the node is to stop.
fn go_on(asked: &watch::Receiver<bool>) -> Result<(), StartFailed> {
    if is_asked(asked) {
        return Err(StartFailed::Asked);
    }
    Ok(())
}

/// Does `work` for `part` where it may block. A disk that never answers keeps the thread, and the start goes no
/// further.
pub(super) async fn on_disk<T: Send + 'static>(
    part: Part,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, StartFailed> {
    match timeout(LONGEST_STEP, spawn_blocking(work)).await {
        Ok(Ok(done)) => Ok(done),
        Ok(Err(error)) => Err(ended(part, cause_of(error))),
        Err(_) => Err(StartFailed::NoAnswer(part)),
    }
}

/// The points that may be commanded.
fn allowed(configuration: &Configuration) -> Vec<Point> {
    let points = configuration.points().iter().map(|it| &it.point);
    let allowed = points.filter(|point| configuration.allow_list().contains(&point.id));
    allowed.cloned().collect()
}

/// Looks at the clock for the first time, and gives this start [its number and its entry in the
/// journal](Journal::start), which says whether the clock is trusted. The zone data of `zone` has an entry in the same
/// change when it is not that of the newest one. After that it [looks](snapshots::tell_of_the_refused) at what the last
/// stop has stored of the fault rules.
///
/// Every table is looked at before anything is written, so a store with a table of another shape is left as it was. Then
/// those that are missing are made: a service starts without its table when the store is busy, and whoever reads that
/// table does not.
fn count_this_start(
    store: &Store,
    timekeeping: Timekeeping,
    clock: Clock,
    boot: BootId,
    zone: &TimeZone,
) -> Result<(u64, Journal, Watch), StartFailed> {
    let is_ours = store.refuse_tables(&NO_LONGER);
    is_ours
        .and_then(|()| store.check(&TABLES))
        .map_err(StartFailed::Store)?;
    let mut writer = store.writer(&TABLES).map_err(StartFailed::Store)?;
    let watch = Watch::begin(timekeeping, clock.clone(), &boot, &mut writer);
    let zone_data = ZoneDataChanged::since_the_newest(zone, &mut writer);
    drop(writer);
    let (start, mut journal) =
        Journal::start(store, clock, watch.trust(), boot.clone(), zone_data)?;
    snapshots::tell_of_the_refused(&mut journal, &snapshots::this_start(start, &boot));
    Ok((start, journal, watch))
}

/// Says what the ledger holds from before, and what of it needs a person.
fn tell_of_the_ledger(commands: &Commands) {
    for claim in commands.open_claims() {
        let (id, point, state) = (claim.id, claim.point, claim.state.code());
        info!(claim = %id, %point, state, "the ledger has a claim from before this start");
    }
    for row in &commands.unreadable_claims() {
        claims::tell_of_unreadable(row);
    }
}
