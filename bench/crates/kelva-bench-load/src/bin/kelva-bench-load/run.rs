//! A run: every device starts and answers, their points change until the end, and the report says what was due, what
//! was made and what it cost.

use std::collections::HashMap;
use std::convert::Infallible;
use std::net::Ipv4Addr;
use std::pin::pin;
use std::time::Duration;

use bacnet_transport::bip::BipTransport;
use bacnet_transport::bvll::decode_bip_mac;
use bacnet_types::error::Error;
use kelva_bench_load::mix::Mix;
use kelva_bench_load::plan::Plan;
use serde::Serialize;
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::asker::Asker;
use crate::cost::{peak_memory, processor_time};
use crate::device::{Device, FIRST_INSTANCE, Made};
use crate::link::on_a_free_port;
use crate::list::Place;

#[cfg(test)]
mod tests;

/// What to run.
#[derive(Clone, Debug)]
pub struct Settings {
    /// The name of the design load, for the report.
    pub load: &'static str,
    /// How many devices, at least 1.
    pub devices: u32,
    /// The points of each device and how they change.
    pub mix: Mix,
    /// Decides every change. The same seed gives the same ones at the same times.
    pub seed: u32,
    /// How long the points change, when no stop comes before.
    pub length: Duration,
    /// The address of all devices, which this machine has to have.
    pub address: Ipv4Addr,
    /// How long a device has to answer when it is asked whether it is there. It is asked three times.
    pub answer_within: Duration,
    /// How long it takes to ask each device once while the run goes on.
    pub ask_all_within: Duration,
}

/// What a run was, in numbers. It names neither the machine nor a path.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Report {
    /// The name of the design load.
    pub load: &'static str,
    /// How many devices answered from the beginning to the end.
    pub devices: u32,
    /// The seed that decided the changes.
    pub seed: u32,
    /// How long the points changed.
    pub seconds: f64,
    /// Each class of the mix.
    pub classes: Vec<ClassReport>,
    /// How long after its time the latest change was made. A generator that keeps up stays far below a second.
    pub latest_change_seconds: f64,
    /// What the generator itself took of the machine.
    pub generator: Cost,
}

/// The changes of one class, on all devices together.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ClassReport {
    /// The name of the class.
    pub name: String,
    /// How many points it has.
    pub points: u64,
    /// The mean number of changes that the mix gives for a run of this length.
    pub configured: f64,
    /// How many changes the plan of this seed has until the end, counted anew after it.
    pub due: u64,
    /// How many changes the devices made. A run in which it is not `due` has no report.
    pub made: u64,
}

/// What the generator took, by the count of the operating system.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Cost {
    /// Processor time until every device had answered.
    pub start_cpu_seconds: f64,
    /// Processor time from there to the end. What readers ask of the devices is in it.
    pub run_cpu_seconds: f64,
    /// The most memory that was resident at one time.
    pub peak_memory_bytes: u64,
}

/// Runs the devices until the length is over or `stop` is ready. `ready` gets their places once all of them answer,
/// and the points begin to change after it.
///
/// # Errors
///
/// A stop before every device had answered, the first device that does not start, does not answer or cannot make a
/// change, and what `ready` refuses. There is no report then, and the devices are gone.
pub async fn run(
    settings: &Settings,
    stop: impl Future<Output = ()>,
    ready: impl FnOnce(&[Place]) -> Result<(), String>,
) -> Result<Report, String> {
    let at_first = processor_time()?;
    // Not needed before the end. A system that does not say it ends the run here, and not after a month.
    peak_memory()?;
    let mut stop = pin!(stop);
    let (devices, asker) = tokio::select! {
        biased;
        () = &mut stop => return Err("told to stop before every device had answered".to_owned()),
        started = start(settings) => started?,
    };
    ready(&places_of(&devices))?;
    let at_begin = processor_time()?;
    let (until, ended) = change(settings, devices, &asker, stop).await?;
    let generator = Cost {
        start_cpu_seconds: at_begin.saturating_sub(at_first).as_secs_f64(),
        run_cpu_seconds: processor_time()?.saturating_sub(at_begin).as_secs_f64(),
        peak_memory_bytes: peak_memory()?,
    };
    let mut made = Vec::new();
    for (place, device, of_device) in ended {
        let stopped = device.stop().await;
        stopped.map_err(|error| place.failed(format!("does not stop: {error}")))?;
        made.push((place, of_device));
    }
    report(settings, until, made, generator).await
}

type Started = (Place, Device<BipTransport>);

fn places_of(devices: &[Started]) -> Vec<Place> {
    devices.iter().map(|(place, _)| *place).collect()
}

/// Starts every device, and returns once each has answered over the wire.
async fn start(settings: &Settings) -> Result<(Vec<Started>, Asker), String> {
    let mut devices = Vec::new();
    for number in 0..settings.devices {
        let instance = FIRST_INSTANCE + number;
        let start = async |link| Device::start(&settings.mix, settings.seed, number, link).await;
        let started = on_a_free_port(settings.address, start).await;
        let placed = started.and_then(|device| {
            let (address, port) = decode_bip_mac(device.mac())?;
            let address = address.into();
            let place = Place {
                address,
                port,
                instance,
            };
            Ok((place, device))
        });
        let failed = |error: Error| format!("device {instance} does not start: {error}");
        devices.push(placed.map_err(failed)?);
    }
    let asker = Asker::start(settings.address, settings.answer_within).await;
    let asker = asker.map_err(|error| format!("nobody can ask the devices: {error}"))?;
    asker.ask_each(&places_of(&devices)).await?;
    Ok((devices, asker))
}

type Ended = (Place, Device<BipTransport>, Made);

/// Lets the points of every device change until the length is over or `stop` is ready. Gives the end, from the
/// beginning of the run, and what each device made. All of them still answer then.
async fn change(
    settings: &Settings,
    devices: Vec<Started>,
    asker: &Asker,
    stop: impl Future<Output = ()>,
) -> Result<(Duration, Vec<Ended>), String> {
    let places = places_of(&devices);
    let begin = Instant::now();
    let (end, told) = watch::channel(settings.length);
    let (mut tasks, mut place_of) = (JoinSet::new(), HashMap::new());
    for (place, mut device) in devices {
        let told = told.clone();
        let task = tasks.spawn(async move {
            let made = device.change(begin, told).await;
            let made = made.map_err(|why| place.failed(why))?;
            Ok::<Ended, String>((place, device, made))
        });
        place_of.insert(task.id(), place);
    }
    // A stop only brings the end nearer. Every device then still makes what was due before it.
    let stop = async {
        stop.await;
        end.send_replace(begin.elapsed().min(settings.length));
        std::future::pending::<Infallible>().await
    };
    let all_ended = async {
        let mut all = Vec::new();
        while let Some(ended) = tasks.join_next().await {
            let ended = ended.map_err(|error| place_of[&error.id()].failed("panicked"))?;
            all.push(ended?);
        }
        Ok::<_, String>(all)
    };
    let all = tokio::select! {
        biased;
        never = stop => match never {},
        all = all_ended => all?,
        why = asker.ask_in_turn(&places, settings.ask_all_within) => return Err(why),
    };
    // A device that died since it was asked last is found here, before anything is reported.
    asker.ask_each(&places).await?;
    let until = *end.borrow();
    Ok((until, all))
}

/// Puts the numbers together, and holds what each device made against its plan, which is worked out anew. That is most
/// of the work after a long run, so each device is a task of its own and every core has a part.
async fn report(
    settings: &Settings,
    until: Duration,
    made: Vec<(Place, Made)>,
    generator: Cost,
) -> Result<Report, String> {
    let mut counts = JoinSet::new();
    for (place, made) in made {
        let number = place.instance - FIRST_INSTANCE;
        let plan = Plan::new(&settings.mix, settings.seed, number);
        // A stop can overtake a change that was due in the same moment.
        let until = until.max(made.last);
        counts.spawn(async move { (place, made, plan.due_by(until)) });
    }
    let mut totals = vec![(0, 0); settings.mix.classes().len()];
    let mut latest = Duration::ZERO;
    while let Some(counted) = counts.join_next().await {
        let counted = counted.map_err(|error| format!("what was due cannot be counted: {error}"));
        let (place, made, due) = counted?;
        latest = latest.max(made.latest);
        if due != made.changes {
            let changes = &made.changes;
            return Err(place.failed(format!("made {changes:?} changes where {due:?} were due")));
        }
        for (all, (due, made)) in totals.iter_mut().zip(due.iter().zip(&made.changes)) {
            *all = (all.0 + due, all.1 + made);
        }
    }
    let seconds = until.as_secs_f64();
    let classes = settings.mix.classes().iter().zip(&totals);
    let classes = classes.map(|(class, &(due, made))| {
        let points = u64::from(class.points) * u64::from(settings.devices);
        ClassReport {
            name: class.name.clone(),
            points,
            configured: points as f64 * seconds / f64::from(class.change_every_seconds),
            due,
            made,
        }
    });
    Ok(Report {
        load: settings.load,
        devices: settings.devices,
        seed: settings.seed,
        seconds,
        classes: classes.collect(),
        latest_change_seconds: latest.as_secs_f64(),
        generator,
    })
}
