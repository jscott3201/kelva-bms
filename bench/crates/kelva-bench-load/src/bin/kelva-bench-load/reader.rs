//! The reader of a run that is checked. It reads the devices as a node does, on a thread of its own, and tells what it
//! saw that is not in the plan.
//!
//! It reads each point once, subscribes to those of a class with `cov` for [`LIFETIME`] and renews that before it ends,
//! and reads each class as often as the mix says. At the end it reads each point once more. That is how
//! `docs/design/driver-binding.md` has it ("Polling and COV"). The reader is no part of the node: nothing of a node
//! crate is in it, and the limits that the node has for one site are not here.
//!
//! Its thread has a runtime of its own, so that the system counts its processor time apart. The BACnet client does its
//! work there too, but for one thing: when its link starts, the stack looks up the network interface on another thread.
//! So the client starts before the points begin to change.

use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use bacnet_client::client::{BACnetClient, ClientOptions, CovEvent, ReceivedCOVNotification};
use bacnet_encoding::primitives::decode_application_value;
use bacnet_transport::port::TransportPort;
use bacnet_types::constructed::{PropertyReference, ReadAccessSpecification};
use bacnet_types::enums::PropertyIdentifier;
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_bench_load::mix::Mix;
use tokio::runtime;
use tokio::sync::broadcast::error::TryRecvError;
use tokio::sync::{Semaphore, broadcast, oneshot, watch};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, sleep_until, timeout};

use crate::asker::client_at;
use crate::cost::processor_time_of_thread;
use crate::device::{Counts, FIRST_INSTANCE};
use crate::list::Place;
use crate::seen::Seen;

#[cfg(test)]
mod tests;

/// How long a subscription lasts.
const LIFETIME: Duration = Duration::from_secs(300);
/// How long after it was asked for it is renewed.
const RENEWED_AFTER: Duration = Duration::from_secs(240);
/// Within this time from the beginning the reader has come to the last device. They do not all have their turn at once,
/// neither then nor at each later read.
const BEGINS_WITHIN: Duration = Duration::from_secs(10);
/// How many requests are on their way at one time, each to another device. The answers have to fit into the buffer of
/// one socket, which holds fewer than a hundred of them on Linux.
const AT_ONE_TIME: usize = 32;
/// How many points one request reads. Their answer fits into one frame.
const POINTS_OF_A_REQUEST: usize = 50;
/// How many notifications can wait for the reader. One that did not fit is a finding.
const NOTIFICATIONS_WAITING: usize = 4096;
/// How long a notification waits at most until it is looked at.
const LISTENS_EVERY: Duration = Duration::from_millis(100);
/// How long a notification can be on its way after the last change.
const TOLD_WITHIN: Duration = Duration::from_secs(3);
/// How long the last read of all devices takes at most.
const ENDS_WITHIN: Duration = Duration::from_secs(60);
/// The number that the reader gives its subscriptions.
const PROCESS: u32 = 1;

/// What the reader found.
#[derive(Debug, Default, PartialEq)]
pub struct Found {
    /// What was wrong, a sentence for each.
    pub findings: Vec<String>,
    /// How many changes it saw of each class of the mix: a value that was another one than the value before.
    pub changes: Vec<u64>,
}

/// How far the run is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    /// The points do not change yet.
    Ready,
    /// They change.
    Runs,
    /// Every change is made.
    Ended,
}

/// The reader's thread.
#[derive(Debug)]
pub struct Reader {
    phase: watch::Sender<Phase>,
    /// What it found and the processor time that it took. Nothing comes from a thread that panicked.
    ended: Ended,
}

impl Reader {
    /// Starts the thread and its client at `address`, and returns when the client can ask. It reads nothing yet. It has
    /// each of `devices` with what that one says it has done.
    ///
    /// # Errors
    ///
    /// The thread, its runtime or its client does not start.
    pub async fn start(
        mix: &Mix,
        seed: u32,
        address: Ipv4Addr,
        answer_within: Duration,
        devices: Vec<(Place, Arc<Counts>)>,
    ) -> Result<Self, String> {
        let (phase, told) = watch::channel(Phase::Ready);
        let (starts, started) = oneshot::channel();
        let mix = mix.clone();
        let ended = on_a_thread(async move || {
            let options = ClientOptions::default().with_cov_channel_capacity(NOTIFICATIONS_WAITING);
            let client = client_at(address, answer_within, options).await;
            let client = client.map_err(|error| format!("its client: {error}"))?;
            let reading = Reading::new(client, mix, seed, devices)?;
            let _ = starts.send(());
            // Without its sender the run has failed, and nobody waits for the reader any more.
            let waited = told
                .clone()
                .wait_for(|phase| *phase != Phase::Ready)
                .await
                .map(drop);
            waited.map_err(|_| "the run is over".to_owned())?;
            let before = processor_time_of_thread()?;
            Ok((reading.read_until_the_end(told).await, before))
        })?;
        let mut reader = Self { phase, ended };
        if started.await.is_err() {
            return Err(reader
                .found()
                .await
                .map_or_else(|why| why, |_| String::new()));
        }
        Ok(reader)
    }

    /// The points begin to change, and the reader begins to read.
    pub fn begin(&self) {
        self.phase.send_replace(Phase::Runs);
    }

    /// Every change is made. The reader reads each point once more, while all devices still answer, and is gone then.
    /// Gives what it found and the processor time that it took since [`Self::begin`].
    ///
    /// # Errors
    ///
    /// The reader failed, panicked or did not come to an end. Nothing is known of what it saw then.
    pub async fn end(mut self) -> Result<(Found, Duration), String> {
        self.phase.send_replace(Phase::Ended);
        let ended = timeout(ENDS_WITHIN, self.found()).await;
        ended.unwrap_or_else(|_| Err("the reader does not come to its end".to_owned()))
    }

    async fn found(&mut self) -> Result<(Found, Duration), String> {
        let ended = (&mut self.ended).await;
        let ended = ended.unwrap_or_else(|_| Err("it panicked".to_owned()));
        ended.map_err(|why| format!("the reader failed: {why}"))
    }
}

type Ended = oneshot::Receiver<Result<(Found, Duration), String>>;

/// Runs `work` on a thread and a runtime of its own. The work gives what the thread had used of the processor when it
/// began. What it has used when nothing is left to do, less that, is the time that comes back.
fn on_a_thread(
    work: impl AsyncFnOnce() -> Result<(Found, Duration), String> + Send + 'static,
) -> Result<Ended, String> {
    let (ends, ended) = oneshot::channel();
    let run = move || {
        let runtime = runtime::Builder::new_current_thread().enable_all().build();
        let runtime = runtime.map_err(|error| format!("its runtime: {error}"))?;
        let (found, before) = runtime.block_on(work())?;
        drop(runtime);
        Ok((found, processor_time_of_thread()?.saturating_sub(before)))
    };
    let thread = thread::Builder::new().name("reader".to_owned());
    let started = thread.spawn(move || {
        let _ = ends.send(run());
    });
    started.map_err(|error| format!("the reader has no thread: {error}"))?;
    Ok(ended)
}

/// The devices and what was seen of them so far.
struct Reading<T: TransportPort + 'static> {
    client: BACnetClient<T>,
    mix: Mix,
    devices: Vec<Device>,
    /// The place of each device in `devices`, by its data link address.
    at_address: HashMap<[u8; 6], usize>,
    /// What came and was not looked at yet.
    notifications: Mutex<broadcast::Receiver<CovEvent>>,
    requests: Semaphore,
    findings: Mutex<Vec<String>>,
}

struct Device {
    place: Place,
    counts: Arc<Counts>,
    seen: Mutex<Seen>,
}

impl Device {
    fn seen(&self) -> MutexGuard<'_, Seen> {
        locked(&self.seen)
    }
}

/// What a panic of another task left is still what was seen.
fn locked<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What is done again and again with some points of a device.
struct Turn {
    next: Instant,
    every: Duration,
    /// Whether they are read, or their subscriptions are renewed.
    is_read: bool,
    points: Vec<usize>,
}

impl<T: TransportPort + 'static> Reading<T> {
    fn new(
        client: BACnetClient<T>,
        mix: Mix,
        seed: u32,
        places: Vec<(Place, Arc<Counts>)>,
    ) -> Result<Arc<Self>, String> {
        let (mut devices, mut at_address) = (Vec::new(), HashMap::new());
        for (place, counts) in places {
            let seen = Seen::nothing(&mix, seed, place.instance - FIRST_INSTANCE);
            let seen = Mutex::new(seen.map_err(|error| place.failed(error))?);
            at_address.insert(place.mac(), devices.len());
            devices.push(Device {
                place,
                counts,
                seen,
            });
        }
        Ok(Arc::new(Self {
            notifications: Mutex::new(client.cov_notifications()),
            client,
            mix,
            devices,
            at_address,
            requests: Semaphore::new(AT_ONE_TIME),
            findings: Mutex::default(),
        }))
    }

    fn finds(&self, finding: String) {
        locked(&self.findings).push(finding);
    }

    /// Takes what came of a point of `device`. When that was wrong, it is a finding.
    fn takes(&self, device: &Device, came: Result<(), String>) {
        came.unwrap_or_else(|why| self.finds(device.place.failed(why)));
    }

    /// Reads every device until the phase is [`Phase::Ended`], and each point once more then.
    async fn read_until_the_end(self: Arc<Self>, phase: watch::Receiver<Phase>) -> Found {
        let begin = Instant::now();
        let mut tasks = JoinSet::new();
        for number in 0..self.devices.len() {
            let (reading, phase) = (self.clone(), phase.clone());
            let first = begin + BEGINS_WITHIN * number as u32 / self.devices.len() as u32;
            tasks.spawn(async move {
                let device = &reading.devices[number];
                if let Err(why) = reading.follow(device, first, phase).await {
                    reading.finds(device.place.failed(why));
                }
            });
        }
        // A task that panicked has not read its points at the end, and `found` tells that.
        let all_read = async { while tasks.join_next().await.is_some() {} };
        let listen = async {
            loop {
                sleep(LISTENS_EVERY).await;
                self.listen();
            }
        };
        tokio::select! {
            () = all_read => {}
            () = listen => {}
        }
        let is_silent = |device: &Device| !device.seen().silent(device.counts.made()).is_empty();
        let all_told = async {
            while self.devices.iter().any(is_silent) {
                sleep(LISTENS_EVERY).await;
                self.listen();
            }
        };
        let _ = timeout(TOLD_WITHIN, all_told).await;
        self.found()
    }

    /// Reads one device from the time `first` on.
    ///
    /// # Errors
    ///
    /// It does not answer. Everything else that is wrong is a finding, and the reader goes on.
    async fn follow(
        &self,
        device: &Device,
        first: Instant,
        mut phase: watch::Receiver<Phase>,
    ) -> Result<(), String> {
        let is_over = |phase: &Phase| *phase == Phase::Ended;
        tokio::select! {
            biased;
            _ = phase.wait_for(is_over) => {}
            () = sleep_until(first) => {}
        }
        let (mut all, mut subscribed) = (Vec::new(), Vec::new());
        let mut read_every = BTreeMap::<u32, Vec<usize>>::new();
        for (number, point) in device.seen().points().iter().enumerate() {
            all.push(number);
            if point.is_cov {
                subscribed.push(number);
            }
            let seconds = self.mix.classes()[point.class].read_every_seconds;
            read_every.entry(seconds).or_default().push(number);
        }
        self.read(device, &all).await?;
        self.subscribe(device, &subscribed).await;
        let now = Instant::now();
        let turn = |every, is_read, points| Turn {
            next: now + every,
            every,
            is_read,
            points,
        };
        let reads = read_every.into_iter();
        let reads =
            reads.map(|(seconds, points)| turn(Duration::from_secs(seconds.into()), true, points));
        let mut turns: Vec<_> = reads
            .chain([turn(RENEWED_AFTER, false, subscribed)])
            .collect();
        while let Some(turn) = turns.iter_mut().min_by_key(|turn| turn.next) {
            tokio::select! {
                biased;
                _ = phase.wait_for(is_over) => break,
                () = sleep_until(turn.next) => {}
            }
            turn.next += turn.every;
            if turn.is_read {
                self.read(device, &turn.points).await?;
            } else {
                self.subscribe(device, &turn.points).await;
            }
        }
        self.read(device, &all).await
    }

    /// Reads the points `points` of a device, as many as fit into a request at a time.
    async fn read(&self, device: &Device, points: &[usize]) -> Result<(), String> {
        for points in points.chunks(POINTS_OF_A_REQUEST) {
            let request = points.iter().map(|point| ReadAccessSpecification {
                object_identifier: device.seen().points()[*point].object,
                list_of_property_references: vec![PropertyReference {
                    property_identifier: PropertyIdentifier::PRESENT_VALUE,
                    property_array_index: None,
                }],
            });
            let (mac, request) = (device.place.mac(), request.collect());
            let turn = self.requests.acquire().await;
            let made = device.counts.made();
            let answer = self.client.read_property_multiple(&mac[..], request).await;
            let begun = device.counts.begun();
            drop(turn);
            let answer = answer.map_err(|error| format!("does not answer the reader: {error}"))?;
            // What came before the answer is looked at before it, so that the changes are counted in their order.
            self.listen();
            let results = answer.list_of_read_access_results;
            let mut seen = device.seen();
            for point in points {
                let object = seen.points()[*point].object;
                let mut of_point = results
                    .iter()
                    .filter(|it| it.object_identifier == object)
                    .flat_map(|it| &it.list_of_results)
                    .filter(|it| it.property_identifier == PropertyIdentifier::PRESENT_VALUE);
                let came = match of_point.find_map(|it| present_value(it.property_value.as_ref()?))
                {
                    Some(value) => seen.read(*point, &value, made, begun),
                    None => seen.trouble(*point, "an answer to the reader has no value for it"),
                };
                self.takes(device, came);
            }
        }
        Ok(())
    }

    /// Subscribes to the points `points` of a device, or renews that.
    async fn subscribe(&self, device: &Device, points: &[usize]) {
        for point in points {
            let object = device.seen().points()[*point].object;
            let (mac, lifetime) = (device.place.mac(), Some(LIFETIME.as_secs() as u32));
            let _turn = self.requests.acquire().await;
            device.seen().subscribes(*point);
            let subscribed = self
                .client
                .subscribe_cov(&mac[..], PROCESS, object, false, lifetime);
            if let Err(why) = subscribed.await {
                let what = format!("the subscription is refused: {why}");
                self.takes(device, device.seen().trouble(*point, &what));
            }
            // Each one brings a notification at once. When all devices subscribe together, as in a run that ends before
            // the reader has come to them, there is no room for those until the next look at them.
            self.listen();
        }
    }

    /// Looks at every notification that has come.
    fn listen(&self) {
        let mut notifications = locked(&self.notifications);
        loop {
            match notifications.try_recv() {
                Ok(CovEvent::Object(event)) => self.told(&event),
                // Nobody asked for the other kind.
                Ok(CovEvent::Multiple(_)) => {}
                Err(TryRecvError::Lagged(missed)) => {
                    self.finds(format!(
                        "the reader did not keep up, and missed {missed} notifications"
                    ));
                }
                Err(TryRecvError::Empty | TryRecvError::Closed) => return,
            }
        }
    }

    fn told(&self, event: &ReceivedCOVNotification) {
        let mac = <[u8; 6]>::try_from(&event.source_mac[..]).ok();
        // Whoever else sends something to this port is not a device of the run.
        let Some(&number) = mac.and_then(|mac| self.at_address.get(&mac)) else {
            return;
        };
        let (device, heard) = (&self.devices[number], &event.notification);
        let begun = device.counts.begun();
        let mut seen = device.seen();
        let object = heard.monitored_object_identifier;
        let point = seen
            .points()
            .iter()
            .position(|point| point.object == object);
        let mut values = heard.list_of_values.iter();
        let value = values.find(|it| it.property_identifier == PropertyIdentifier::PRESENT_VALUE);
        if let (Some(point), Some(value)) = (point, value.and_then(|it| present_value(&it.value))) {
            self.takes(device, seen.told(point, &value, begun));
        }
    }

    /// What was wrong until now, and what is missing at the end.
    fn found(&self) -> Found {
        let mut found = Found {
            findings: std::mem::take(&mut locked(&self.findings)),
            changes: vec![0; self.mix.classes().len()],
        };
        for device in &self.devices {
            let (made, mut seen) = (device.counts.made(), device.seen());
            let mut finds = |points: Vec<ObjectIdentifier>, what: &str| {
                if let Some(first) = points.first() {
                    let what = format!(
                        "{what} {} of its points, {first} the first of them",
                        points.len()
                    );
                    found.findings.push(device.place.failed(what));
                }
            };
            finds(
                seen.unread(made),
                "was not read at the beginning and at the end for",
            );
            finds(
                seen.silent(made),
                "did not tell its subscriber the last value of",
            );
            for point in seen.points() {
                found.changes[point.class] += point.changes;
            }
        }
        found
    }
}

fn present_value(encoded: &[u8]) -> Option<PropertyValue> {
    decode_application_value(encoded, 0).ok().map(|it| it.0)
}
