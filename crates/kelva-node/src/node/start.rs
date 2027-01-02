//! Starts the parts, one after another.

pub(super) mod site;

use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use kelva_api::{ApiFootprint, CommandCount, State, WatchedRule};
use kelva_base::clock::{BootId, Clock};
use kelva_base::id::PointId;
use kelva_base::journal;
use kelva_base::store::{Shape, Store, WRITER_SHAPE, start as start_counter};
use kelva_base::supervision::Heartbeat;
use kelva_base::time_zone::TimeZone;
use kelva_drivers::bacnet::{InvalidSettings, IpPort, NetworkSettings};
use kelva_drivers::contract::Driver;
use kelva_faults::recorder::Backlog;
use kelva_faults::store::{SHAPE as EVENTS_SHAPE, StoreError as EventsError};
use kelva_model::{draft, revision};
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
use tokio::sync::watch;
use tokio::time::timeout;
use tracing::{info, warn};

use self::site::WorkedOut;
use super::api::ApiService;
use super::file_authority::{FileAuthority, Unrecorded};
use super::flash::FlashWear;
use super::health::Sources;
use super::journal::Journal;
use super::lock::StoreLock;
use super::parts::{Authority, FaultRecorder, Parts, RunningDriver, Task, cause_of};
use super::records::{Records, Stored};
use super::runtimes::{CoreRuntime, OneOfTheTwo};
use super::supervisor::Supervisor;
use super::timekeeping::{FirstLook, Timekeeping, Watch};
use super::zone_data::{self, ZoneDataChanged};
use super::{Ended, Outside, Part, StartFailed, claims, snapshots, specs};
use crate::configuration::{Configuration, ConfiguredPoint, binding_basis};
use crate::head::NodeFile;

/// How long one step at the disk may take. Another process can keep the store busy for five seconds at a time.
pub(super) const LONGEST_STEP: Duration = Duration::from_secs(20);

/// How many frames of the rule wait for the recorder. It can be held up for five seconds and more by a busy disk, and
/// then a frame that finds no room is lost. At the 5 s period of AHU-0039 that is more than five minutes of the rule;
/// a rule with a shorter period gets less time, and at 1 s, the shortest, it is about a minute.
const FRAMES: NonZeroUsize = NonZeroUsize::MIN.saturating_add(63);

/// How many threads run the rules. One is enough for the one rule that there is.
const SCAN_THREADS: NonZeroUsize = NonZeroUsize::MIN;

/// Every table that a running node has in the store. When the node begins to open those of another crate, they
/// belong in here too.
pub(crate) const TABLES: [Shape; 20] = {
    let ([parts, changed_parts, revisions], [drafts, changes]) = (revision::SHAPES, draft::SHAPES);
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
        parts,
        changed_parts,
        revisions,
        drafts,
        changes,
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
pub(crate) const NO_LONGER: [&str; 1] = ["faults_event"];

/// Starts every part and puts it into `parts`. Gives what tells how they do. After an error, those that are in
/// `parts` run.
///
/// This runs on `core`. What it does for the API alone it has done on the runtime of the services.
pub(super) async fn start<Connect>(
    configuration: Configuration,
    outside: Outside<Connect>,
    core: &CoreRuntime,
    asked: &watch::Receiver<bool>,
    parts: &mut Parts,
) -> Result<Sources, StartFailed>
where
    Connect: FnOnce(IpPort, NetworkSettings, Clock, Heartbeat) -> Result<Driver, InvalidSettings>,
{
    let Outside {
        clock,
        timekeeping,
        boot,
        port,
        connect,
        services,
        ..
    } = outside;
    // Every part shows it here when it is up, and what becomes of it after that.
    let supervisor = &parts.supervisor;
    supervisor.add(Part::Store, specs::STORE);
    let file: Arc<Path> = configuration.store().into();
    // What no site revision says, and the file decides at each start.
    let unrecorded = Unrecorded::of(&configuration);

    go_on(asked)?;
    let path = Arc::clone(&file);
    let lock = on_disk(supervisor, Part::Store, move || StoreLock::take(&path)).await?;
    let lock = lock.map_err(StartFailed::Lock)?;
    let held = lock.path().to_owned();
    parts.locks.push(lock);

    go_on(asked)?;
    let path = Arc::clone(&file);
    let store = on_disk(supervisor, Part::Store, move || Store::open(&path)).await?;
    let store = store.map_err(StartFailed::Store)?;
    parts.store = Some(store.clone());

    go_on(asked)?;
    let path = Arc::clone(&file);
    let another = move || StoreLock::take_another(&path, &held);
    let another = on_disk(supervisor, Part::Store, another).await?;
    parts.locks.extend(another.map_err(StartFailed::Lock)?);

    // No other node can have the store now, and nothing of this one uses it yet. Whoever comes after this has the site of
    // the head, and no configuration any more.
    let site = WorkedOut::of(configuration, supervisor, &store, asked).await?;
    go_on(asked)?;
    let (counted, by_clock, in_boot) = (store.clone(), clock.clone(), boot.clone());
    let (zone, first_look) = (site.zone().clone(), FirstLook::default());
    let at_the_clock = first_look.clone();
    let count = move || {
        let clock = (timekeeping, by_clock, &first_look);
        count_this_start(&counted, clock, in_boot, &zone)
    };
    let counted = on_disk(supervisor, Part::Store, count).await;
    let counted = counted.map_err(|why| at_the_clock.or_the_disk(why));
    let (start, journal, mut watch) = counted??;
    let trust = watch.trust();
    let (stamps, recorder_id, began) = (journal.stamps(), journal.recorder(), journal.began());
    let (node, service) = (journal.node(), journal.service());
    let node_file = NodeFile {
        id: journal.node_file(),
        digest: site.file(),
        stamps: stamps.clone(),
        clock: clock.clone(),
    };
    supervisor.keep(journal);
    let losses = Losses::new(clock.clone());
    let told = losses.clone();
    watch.on_time_lost(move |before, after| told.clock_stepped(before, after));
    supervisor.watches_the_clock(watch);
    info!(start, "this start has its number");
    // Every part is built from this.
    let published = site.publish(node_file, supervisor, &store, &file, asked);
    let runs_by = published.await?;
    zone_data::tell(runs_by.zone());
    let records = Records::of(&runs_by, node, stamps.clone());

    // Nobody can go by them before the journal has them.
    go_on(asked)?;
    let (at, to) = (store.clone(), stamps.clone());
    let recorded = on_disk(supervisor, Part::Store, move || {
        unrecorded.record(&at, service, &to)
    })
    .await?;
    let FileAuthority {
        level_table,
        allow_list,
        commands_per_minute,
    } = recorded.map_err(StartFailed::FileAuthority)?;
    supervisor.runs(Part::Store);

    go_on(asked)?;
    let (rule, equipment) = (runs_by.rule(), runs_by.equipment());
    let events = store.clone();
    let (queue, frames) = frame_queue(FRAMES);
    let backlog = Backlog::of(rule, equipment, stamps, recorder_id, frames, clock.clone());
    let turn = backlog.next_turn();
    let recorder = on_disk(supervisor, Part::Recorder, move || turn.open(&events)).await?;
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
    let network = runs_by.network().clone();
    let driver = connect(runs_by.port(), network, clock.clone(), heartbeat);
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
        table: level_table,
        allowed: allowed(runs_by.points(), &allow_list),
        boot: Boot {
            id: boot.clone(),
            clock: trust.clone(),
        },
    };
    let path_clock = clock.clone();
    let heartbeat = supervisor.watch(Part::Commands, specs::COMMANDS);
    let claims = store.clone();
    let path = move || CommandPath::open(settings, write, &claims, path_clock, heartbeat);
    let path = on_disk(supervisor, Part::Commands, path).await?;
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
    let points = runs_by.points().iter().map(|it| it.point.clone());
    let intake = Intake::new(points, clock.clone(), start);
    let intake = intake.map_err(StartFailed::Point)?;
    let latest = intake.latest_values();
    let sources = runs_by.points().iter().map(|it| it.source.clone());
    let updates = read.watch(sources.collect());
    let mut updates = updates.map_err(StartFailed::Watch)?;
    let heartbeat = supervisor.watch(Part::Collection, specs::COLLECTION);
    let collector = Arc::new(Collector::new(intake, heartbeat));
    let taking = Arc::clone(&collector);
    let collection = async move {
        taking.run(&mut updates).await;
        Ok(())
    };
    parts.collection = Some(Task::spawn(core, collection));
    supervisor.runs(Part::Collection);
    let runs = async move { match path.run().await {} };
    authority.path = Some(Task::spawn(core, runs));
    supervisor.runs(Part::Commands);

    go_on(asked)?;
    let inputs = runs_by.inputs().iter().map(|it| it.binding.clone());
    let bound = rule.bind(inputs, &latest);
    let bound = bound.map_err(StartFailed::Rule)?;
    let bound = bound.with_basis(|point| binding_basis(runs_by.rows(), point));
    let heartbeat = supervisor.watch(Part::Recorder, specs::RECORDER);
    let recording = recorder.start(heartbeat);
    let recording = recording.map_err(|error| StartFailed::Thread(Part::Recorder, error))?;
    let monitor = backlog.monitor();
    parts.fault_events = Some(backlog.clone());
    let service = FaultRecorder {
        events: backlog,
        store: store.clone(),
    };
    supervisor.serves(Part::Recorder, service, Box::new(recording));

    // Command authority has every claim from before by now, and no frame has run.
    go_on(asked)?;
    let (at, path, by_clock) = (store.clone(), Arc::clone(&file), clock.clone());
    let stored = move || records.store(&at, &path, &by_clock);
    let told = on_disk(supervisor, Part::Scan, stored)
        .await?
        .and_then(Stored::tell);
    let may_run = told.map_err(StartFailed::NotRecorded)?;

    let this = snapshots::this_start(start, &boot);
    let captures = Captures::of(this.clone());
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
    let book = &parts.engines;
    let instance = if may_run {
        let found = snapshots::look_for(supervisor, &store, &bound, equipment, this).await?;
        Instance::start_from(bound, equipment, found, trust.read(&clock), book, &losses)
    } else {
        Instance::start_parked(bound, equipment, clock.now(), book, &losses)
    };
    // Nothing else waits for the thread yet, so this does not wait either.
    let added = scan.add(equipment, instance, queue);
    added.map_err(|died| ended(Part::Scan, died.to_string()))?;
    supervisor.runs(Part::Scan);

    go_on(asked)?;
    let footprint = ApiFootprint::default();
    let command_count = CommandCount::new(commands_per_minute);
    let sources = Sources {
        read,
        collector,
        monitor: monitor.clone(),
        commands: commands.clone(),
        latest: latest.clone(),
        engines: vec![rule.footprint()],
        api: footprint.clone(),
        start,
        began,
        store,
        flash: FlashWear::under(Arc::clone(&file), clock.clone()).into(),
        scan_threads: scan
            .meters()
            .map(|(thread, meter)| (thread.to_owned(), meter.clone()))
            .collect(),
    };
    let rules = vec![WatchedRule {
        rule: rule.id().to_owned(),
        equipment,
        monitor,
    }];
    // These are the same for every API of this start of the node.
    let state = move |events, commands, pass| State {
        clock: clock.clone(),
        points: latest.clone(),
        events,
        began,
        rules: rules.clone(),
        commands,
        pass,
        boot: boot.clone(),
        command_count: command_count.clone(),
        footprint: footprint.clone(),
    };
    // The one that the socket has: the file may leave the port to the operating system.
    let address = port.local_addr().map_err(StartFailed::Listen)?;
    let service = ApiService::new(services.clone(), address, file, commands, state);
    let first = service.clone();
    let state = in_a_step(supervisor, Part::Api, &services, move || first.open()).await??;
    go_on(asked)?;
    let heartbeat = supervisor.watch(Part::Api, specs::API);
    let api = service.first(port, state, heartbeat);
    let api = api.map_err(StartFailed::Listen)?;
    supervisor.serves(Part::Api, service, Box::new(api));
    Ok(sources)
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
    supervisor: &Supervisor,
    part: Part,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, StartFailed> {
    in_a_step(supervisor, part, &CoreRuntime::of_this_task(), work).await
}

/// Does `work` for `part` on a thread of this runtime that may block, and waits for it for as long as a step may take. The
/// service manager is asked for that time before the work begins. So whoever has a step does not begin its work.
async fn in_a_step<T: Send + 'static>(
    supervisor: &Supervisor,
    part: Part,
    runtime: &impl OneOfTheTwo,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, StartFailed> {
    supervisor.begins_a_step(LONGEST_STEP);
    let work = runtime.handle().spawn_blocking(work);
    match timeout(LONGEST_STEP, work).await {
        Ok(Ok(done)) => Ok(done),
        Ok(Err(error)) => Err(ended(part, cause_of(error))),
        Err(_) => Err(StartFailed::NoAnswer(part)),
    }
}

/// Those of `points` that may be commanded.
fn allowed(points: &[ConfiguredPoint], allow_list: &[PointId]) -> Vec<Point> {
    let points = points.iter().map(|it| &it.point);
    let allowed = points.filter(|point| allow_list.contains(&point.id));
    allowed.cloned().collect()
}

/// Looks at this clock for the first time, and gives this start [its number and its entry in the
/// journal](Journal::start), which says whether the clock is trusted. The zone data of `zone` has an entry in the same
/// change when it is not that of the newest one. After that it [looks](snapshots::tell_of_the_refused) at what the last
/// stop has stored of the fault rules.
fn count_this_start(
    store: &Store,
    (timekeeping, clock, first_look): (Timekeeping, Clock, &FirstLook),
    boot: BootId,
    zone: &TimeZone,
) -> Result<(u64, Journal, Watch), StartFailed> {
    let mut writer = store.writer(&TABLES).map_err(StartFailed::Store)?;
    let watch = Watch::begin(timekeeping, clock.clone(), &boot, &mut writer, first_look);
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
