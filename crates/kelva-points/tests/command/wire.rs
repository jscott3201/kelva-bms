//! The link between the node and the device, and what has to hold for each request that writes on it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use bacnet_encoding::apdu::{Apdu, ConfirmedRequest, decode_apdu, encode_apdu};
use bacnet_encoding::npdu::{Npdu, decode_npdu, encode_npdu};
use bacnet_encoding::primitives::{decode_application_value, encode_property_value};
use bacnet_services::write_property::WritePropertyRequest;
use bacnet_transport::port::{ReceivedNpdu, TransportPort};
use bacnet_types::data_link::DataLink;
use bacnet_types::enums::{ConfirmedServiceChoice, PropertyIdentifier};
use bacnet_types::error::Error;
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use bytes::{Bytes, BytesMut};
use kelva_base::clock::trust::BootWait;
use kelva_base::clock::{Clock, MonotonicTime};
use kelva_base::id::ClaimId;
use kelva_bench_device::{NodePort, SimulatedDevice};
use kelva_drivers::contract::Value;
use kelva_points::command::Boot;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use tokio::sync::mpsc;
use tokio::time::sleep;

/// For how long the driver writes by what it has read, from when it asked: half the time that it waits for
/// an answer, a pause between two requests, and the time that the slowest device here takes for its two
/// answers. What somebody else does in this time may be found too late by any node.
pub const READ_COUNTS_FOR: Duration = Duration::from_millis(1500 + 100 + 2 * 500);

/// How long a request that writes takes when it is late. The node has given it up by then.
pub const LATE: Duration = Duration::from_secs(5);

/// How long a write may still land after the node gave it up, as the driver says: twice the time that it
/// waits for an answer.
pub const IN_FLIGHT: Duration = Duration::from_secs(6);

/// How long the node waits for its clock when nobody says that the wait is over.
pub const LONGEST_WAIT: Duration = Duration::from_secs(10 * 60);

const WRITE: ConfirmedServiceChoice = ConfirmedServiceChoice::WRITE_PROPERTY;

/// The device that the node is configured for.
pub const INSTANCE: u32 = 1001;

/// One request that writes, as it left the node.
#[derive(Clone, Debug, PartialEq)]
pub struct Written {
    pub object: ObjectIdentifier,
    pub value: PropertyValue,
    pub priority: Option<u8>,
    /// The claim that it was sent for, or `None` when the ledger could not be asked.
    pub claim: Option<String>,
    /// Whether it was lost on its way.
    pub is_lost: bool,
    /// When it left.
    pub at: MonotonicTime,
}

/// What happens on the link, for every node and every device that was on it.
pub struct Wire {
    clock: Clock,
    line: Mutex<Line>,
}

/// What becomes of the requests that write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    Arrives,
    /// The device never sees it.
    Lost,
    /// It waits somewhere for this long, and is carried out then. Nobody answers it.
    Late(Duration),
    /// The device says yes at once, and its slot shows it only after this time.
    ShownLate(Duration),
    /// It is carried out and answered. The first read after it gets lost.
    ReadBackLost,
}

/// The claims that may have written what the node's slot of an object holds, and what the device made of
/// their values: all since somebody else wrote there last. A device does not say who wrote, so the node
/// cannot know this.
pub type Writers = Arc<Mutex<BTreeMap<ObjectIdentifier, Vec<(String, PropertyValue)>>>>;

/// What the driver has told the node that runs now, by claim: what was in its slot by the first read after the
/// device had taken its write, unless it was there before.
pub type Told = Arc<Mutex<BTreeMap<String, Option<Value>>>>;

struct Line {
    written: Vec<Written>,
    /// What was wrong with a request at the moment it left.
    wrong: Vec<String>,
    /// What becomes of the requests that write a value, and of those that release.
    fates: [Fate; 2],
    /// The device makes a number out of this step from the one that it is sent.
    rounds_to: Option<f64>,
    /// The device at the address.
    instance: u32,
    device: Arc<SimulatedDevice>,
    writers: Writers,
    told: Told,
    /// Whether the next request that reads gets lost.
    loses_a_read: bool,
    /// Whether nothing of the node comes to the device.
    is_cut: bool,
    /// When another device came or somebody else wrote.
    changed: MonotonicTime,
    /// The ledger, by a connection of its own. It goes on reading the file when that is moved away.
    ledger: Option<Connection>,
    /// Whether the node can store nothing now, so an end need not be in the ledger.
    storage_fails: bool,
    /// The run of the boot clock in which the node was started last, the claims whose end was decided by then, and when.
    start: Option<(Boot, BTreeSet<String>, MonotonicTime)>,
}

impl Wire {
    pub fn new(clock: Clock, device: Arc<SimulatedDevice>) -> Self {
        let line = Line {
            written: Vec::new(),
            wrong: Vec::new(),
            fates: [Fate::Arrives; 2],
            rounds_to: None,
            instance: INSTANCE,
            device,
            writers: Writers::default(),
            told: Told::default(),
            loses_a_read: false,
            is_cut: false,
            changed: clock.now().monotonic(),
            ledger: None,
            storage_fails: false,
            start: None,
        };
        Self {
            clock,
            line: Mutex::new(line),
        }
    }

    fn line(&self) -> MutexGuard<'_, Line> {
        self.line.lock().unwrap()
    }

    /// Reads the ledger at `path` from now on, unless it reads it already.
    pub fn read_ledger(&self, path: &Path) {
        self.line().ledger.get_or_insert_with(|| {
            let flags = OpenFlags::SQLITE_OPEN_READ_ONLY;
            let ledger = Connection::open_with_flags(path, flags).unwrap();
            // It opens the log now, which it cannot find when the file is away.
            let rows = "SELECT count(*) FROM points_claim";
            ledger
                .query_row(rows, [], |row| row.get::<_, i64>(0))
                .unwrap();
            ledger
        });
    }

    /// Another node runs from now on, and `told` is what its driver tells it.
    pub fn node_is_told(&self, told: Told) {
        self.line().told = told;
    }

    /// The node starts in this run of the boot clock, with what the ledger has now.
    pub fn node_starts_in(&self, boot: Boot) {
        let ended = self.in_ledger(|ledger| {
            let ended = "SELECT claim FROM points_claim WHERE ending_cause IS NOT NULL";
            let mut ended = ledger.prepare(ended).unwrap();
            let ended = ended.query_map([], |row| row.get(0)).unwrap();
            ended.map(Result::unwrap).collect()
        });
        self.line().start = Some((boot, ended, self.clock.now().monotonic()));
    }

    /// Whether `claim` has ended for `cause` before its time could be known: the node still waits for its clock, and the
    /// time of the claim belongs to `run` of the boot clock, which is an earlier one.
    pub fn is_ended_too_early(&self, claim: &str, run: &str, cause: &str) -> bool {
        let now = self.clock.now().monotonic();
        self.line().is_ended_too_early(claim, run, cause, now)
    }

    /// What `ask` finds in the ledger.
    pub fn in_ledger<T>(&self, ask: impl FnOnce(&Connection) -> T) -> T {
        ask(self.line().ledger.as_ref().unwrap())
    }

    /// The node is about to ask the device for something new: to write for its claim `own`, or anything else. Each
    /// of `released` is a claim whose release waits for nothing but that moment, so its end is in the ledger. Only
    /// the claim that is being written ends after that.
    pub fn asks_anew(&self, released: &BTreeSet<ClaimId>, own: Option<ClaimId>) {
        let mut line = self.line();
        if line.storage_fails {
            return;
        }
        for claim in released.iter().filter(|claim| own != Some(**claim)) {
            let state = "SELECT state FROM points_claim WHERE claim = ?1";
            let ledger = line.ledger.as_ref().unwrap();
            let state = ledger.query_row(state, [claim.to_string()], |row| row.get(0));
            let state: String = state.optional().unwrap().unwrap_or_default();
            if ["pending", "unconfirmed", "applied", "shadowed"].contains(&&*state) {
                let wrong = format!("{claim} is {state} in the ledger, and its release waits");
                line.wrong.push(wrong);
            }
        }
    }

    /// What somebody else has found wrong, beside the link. It fails the test like the rest.
    pub fn is_wrong(&self, what: Vec<String>) {
        self.line().wrong.extend(what);
    }

    pub fn storage_fails(&self, fails: bool) {
        self.line().storage_fails = fails;
    }

    /// What becomes of the requests that write from now on.
    pub fn writes_are(&self, fate: Fate) {
        self.fates_are(fate, fate);
    }

    /// What becomes of the requests that write a value from now on, and of those that release.
    pub fn fates_are(&self, values: Fate, releases: Fate) {
        self.line().fates = [values, releases];
    }

    /// From now on the device makes a number out of this step from each one that is written, or takes it as
    /// it is.
    pub fn round_to(&self, step: Option<f64>) {
        self.line().rounds_to = step;
    }

    /// Another device is at the address, with nothing in its slots. Gives who wrote to the one before.
    pub fn exchanged(&self, instance: u32, device: Arc<SimulatedDevice>) -> Writers {
        let mut line = self.line();
        line.instance = instance;
        line.device = device;
        line.changed = self.clock.now().monotonic();
        std::mem::take(&mut line.writers)
    }

    /// From now on nothing of the node comes to the device, or everything.
    pub fn is_cut(&self, is_cut: bool) {
        self.line().is_cut = is_cut;
    }

    /// The slots of the device at the address hold what `writers` wrote.
    pub fn restored(&self, writers: &Writers) {
        let writers = writers.lock().unwrap().clone();
        *self.line().writers.lock().unwrap() = writers;
    }

    /// Somebody else writes to the node's slot of `object`.
    pub fn written_by_another(&self, object: ObjectIdentifier) {
        let mut line = self.line();
        line.writers.lock().unwrap().remove(&object);
        line.changed = self.clock.now().monotonic();
    }

    /// The claim whose value is in the node's slot of `object`, which holds `held`. `None` when somebody else
    /// wrote it.
    pub fn claim_behind(&self, object: ObjectIdentifier, held: &PropertyValue) -> Option<String> {
        claim_behind(&self.line().writers, object, held)
    }

    /// What the node's slot of the object that `frame` writes holds now, if it writes one.
    async fn slot(&self, frame: &[u8]) -> PropertyValue {
        let object = match service(frame) {
            Some((_, request)) if request.service_choice == WRITE => {
                let write = WritePropertyRequest::decode(&request.service_request).unwrap();
                write.object_identifier
            }
            _ => return PropertyValue::Null,
        };
        let device = Arc::clone(&self.line().device);
        let slots = device.priority_array(object).await;
        slots.unwrap()[7].clone()
    }

    /// Every request that writes, in order.
    pub fn written(&self) -> Vec<Written> {
        self.line().written.clone()
    }

    /// Fails the test if any request was not allowed to leave.
    pub fn check(&self) {
        let wrong = std::mem::take(&mut self.line().wrong);
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}

impl Line {
    /// Takes one frame of the node, which finds `held` in the slot that it writes. Gives what the device
    /// gets.
    fn take(&mut self, frame: &[u8], held: &PropertyValue, now: MonotonicTime) -> Option<Bytes> {
        let same = (!self.is_cut).then(|| Bytes::copy_from_slice(frame));
        let Some((npdu, request)) = service(frame) else {
            return same;
        };
        let service = request.service_choice;
        let reads = [
            ConfirmedServiceChoice::READ_PROPERTY,
            ConfirmedServiceChoice::READ_PROPERTY_MULTIPLE,
        ];
        if reads.contains(&service) {
            let is_lost = std::mem::take(&mut self.loses_a_read);
            return same.filter(|_| !is_lost);
        }
        if service != WRITE {
            self.wrong.push(format!("the service {service} was sent"));
            return same;
        }
        let write = WritePropertyRequest::decode(&request.service_request).unwrap();
        let (value, _) = decode_application_value(&write.property_value, 0).unwrap();
        let claim = self.check(&write, &value, held, now);
        let fate = match (self.is_cut, &value) {
            (true, _) => Fate::Lost,
            (_, PropertyValue::Null) => self.fates[1],
            _ => self.fates[0],
        };
        self.written.push(Written {
            object: write.object_identifier,
            value: value.clone(),
            priority: write.priority,
            claim: claim.clone(),
            is_lost: matches!(fate, Fate::Lost | Fate::Late(_)),
            at: now,
        });
        let made_of_it = self.made_of(&value);
        let landing = Landing {
            device: Arc::clone(&self.device),
            writers: Arc::clone(&self.writers),
            object: write.object_identifier,
            value: made_of_it.clone(),
            claim,
        };
        match fate {
            Fate::Lost => return None,
            Fate::Late(after) => {
                tokio::spawn(landing.carry_out(after));
                return None;
            }
            // It gets what it has already, so that it says yes and changes nothing.
            Fate::ShownLate(after) => {
                tokio::spawn(landing.carry_out(after));
                return Some(rewritten(npdu, request, write, held));
            }
            Fate::Arrives => {}
            Fate::ReadBackLost => self.loses_a_read = true,
        }
        landing.note();
        if made_of_it == value {
            return same;
        }
        Some(rewritten(npdu, request, write, &made_of_it))
    }

    /// What the device makes of a value.
    fn made_of(&self, value: &PropertyValue) -> PropertyValue {
        match (value, self.rounds_to) {
            (PropertyValue::Real(number), Some(step)) => {
                PropertyValue::Real(((f64::from(*number) / step).round() * step) as f32)
            }
            _ => value.clone(),
        }
    }

    /// Says what is wrong with a request that writes at the moment it leaves, and gives its claim.
    fn check(
        &mut self,
        write: &WritePropertyRequest,
        value: &PropertyValue,
        held: &PropertyValue,
        now: MonotonicTime,
    ) -> Option<String> {
        let object = write.object_identifier;
        let is_release = *value == PropertyValue::Null;
        let place = format!(
            "bacnet:{INSTANCE}/{}:{}/85",
            object.object_type().to_raw(),
            object.instance_number()
        );
        let mut wrong = Vec::new();
        if write.property_identifier != PropertyIdentifier::PRESENT_VALUE
            || write.property_array_index.is_some()
            || write.priority != Some(8)
        {
            wrong.push("it writes something else than the node's slot".to_owned());
        }
        // Whatever has just happened may be found too late.
        let since = now.checked_duration_since(self.changed).unwrap();
        if since >= READ_COUNTS_FOR {
            if self.instance != INSTANCE {
                wrong.push(format!("the device {} is there", self.instance));
            }
            let is_free = *held == PropertyValue::Null;
            if !is_free && !self.is_ours(object, &place, is_release, held) {
                wrong.push(format!("the slot holds {held:?}, which is not the node's"));
            }
        }
        let ledger = self.ledger.as_ref().unwrap();
        let row = "SELECT claim, state, write_sent, sent_value, release_sent, ends_in_boot,
                coalesce(ending_cause, '') FROM points_claim
            WHERE place = ?1 AND state NOT IN ('over', 'refused')";
        let row = ledger
            .query_row(row, [place], |row| {
                let text = |column: usize| row.get::<_, String>(column).unwrap();
                Ok([0, 1, 2, 3, 4, 5, 6].map(text))
            })
            .optional()
            .unwrap();
        let claim = match (row, is_release) {
            (Some([claim, state, sent, held, ..]), false) => {
                if state != "pending" || sent != "unknown" {
                    wrong.push(format!("the claim {claim} is {state}, and sent {sent}"));
                }
                if held != as_stored(value) {
                    wrong.push(format!("the claim {claim} is for {held}"));
                }
                let is_again = |written: &Written| {
                    written.claim.as_ref() == Some(&claim) && written.value != PropertyValue::Null
                };
                if self.written.iter().any(is_again) {
                    wrong.push(format!("the claim {claim} was sent already"));
                }
                Some(claim)
            }
            (Some([claim, state, _, _, sent, run, cause]), true) => {
                if self.is_ended_too_early(&claim, &run, &cause, now) {
                    wrong.push(format!(
                        "the claim {claim} is {cause}, and the clock is not known"
                    ));
                }
                if !self.storage_fails && (state != "ending" || sent == "no") {
                    wrong.push(format!("the claim {claim} is {state}, and not to end"));
                }
                Some(claim)
            }
            (None, _) => {
                wrong.push("no claim for it is in the ledger".to_owned());
                None
            }
        };
        let wrong = wrong.into_iter();
        self.wrong
            .extend(wrong.map(|wrong| format!("{object} <- {value:?} at {now:?}: {wrong}")));
        claim
    }

    fn is_ended_too_early(&self, claim: &str, run: &str, cause: &str, now: MonotonicTime) -> bool {
        self.start.as_ref().is_some_and(|(boot, ended, began)| {
            boot.clock.now().wait == BootWait::Waiting
                && now < began.saturating_add(LONGEST_WAIT)
                && boot.id.as_str() != run
                && ["expired", "restarted"].contains(&cause)
                && !ended.contains(claim)
        })
    }

    /// Whether `held` is a value that the node has in the slot of `object`, which is at `place`.
    ///
    /// It is if the claim there wrote it, or the one before that claim. And so is the same value of somebody
    /// else, since nobody can tell the two apart: what was found in the slot or what was sent, for the claim
    /// when it is released, and for the one before until the claim itself was seen.
    ///
    /// What was found is in the ledger. Only while the node can store nothing, the number that its driver has
    /// [told](Told) it for the claim that is released counts as well.
    fn is_ours(
        &self,
        object: ObjectIdentifier,
        place: &str,
        is_release: bool,
        held: &PropertyValue,
    ) -> bool {
        let ours = "SELECT own.claim, own.outcome IN ('applied', 'shadowed'), own.write_after,
                own.sent_value, before.claim, before.write_after, before.sent_value
            FROM points_claim own LEFT JOIN points_claim before ON before.claim = own.replaces
            WHERE own.place = ?1 AND own.state NOT IN ('over', 'refused')";
        let ledger = self.ledger.as_ref().unwrap();
        let ours = ledger.query_row(ours, [place], |row| {
            let text = |column: usize| row.get::<_, Option<String>>(column);
            let was_seen: bool = row.get(1)?;
            let found = text(2)?.filter(|_| was_seen);
            let own = [text(0)?, found, text(3)?].map(|one| one.filter(|_| is_release));
            let before = [text(4)?, text(5)?, text(6)?].map(|one| one.filter(|_| !was_seen));
            Ok([own, before])
        });
        let ours: [[Option<String>; 3]; 2] = ours.optional().unwrap().unwrap_or_default();
        let claim = claim_behind(&self.writers, object, held);
        let was_told = self.storage_fails
            && ours[0][0].as_ref().is_some_and(|released| {
                let told = self.told.lock().unwrap().get(released).cloned().flatten();
                matches!((told, held), (Some(Value::Number(told)), PropertyValue::Real(held))
                    if told == f64::from(*held))
            });
        let held = Some(as_stored(held));
        was_told
            || ours.iter().any(|[of, found, sent]| {
                (claim.is_some() && claim == *of) || held == *found || held == *sent
            })
    }
}

fn claim_behind(
    writers: &Writers,
    object: ObjectIdentifier,
    held: &PropertyValue,
) -> Option<String> {
    let writers = writers.lock().unwrap();
    let mut writers = writers.get(&object)?.iter().rev();
    let (claim, _) = writers.find(|(_, value)| value == held)?;
    Some(claim.clone())
}

/// A request that writes on its way to the device.
struct Landing {
    device: Arc<SimulatedDevice>,
    writers: Writers,
    object: ObjectIdentifier,
    value: PropertyValue,
    claim: Option<String>,
}

impl Landing {
    fn note(&self) {
        let writer = (self.claim.clone().unwrap_or_default(), self.value.clone());
        let mut writers = self.writers.lock().unwrap();
        writers.entry(self.object).or_default().push(writer);
    }

    async fn carry_out(self, after: Duration) {
        sleep(after).await;
        self.note();
        let write = self.device.write_slot(self.object, 8, self.value);
        write.await.unwrap();
    }
}

/// A value as the ledger has it.
fn as_stored(value: &PropertyValue) -> String {
    match value {
        PropertyValue::Real(number) => format!("number:{:?}", f64::from(*number)),
        PropertyValue::Enumerated(state) => format!("boolean:{}", *state == 1),
        PropertyValue::Unsigned(state) => format!("state:{state}"),
        other => panic!("{other:?}"),
    }
}

/// The frame and the request in it, if it asks a device for something.
fn service(frame: &[u8]) -> Option<(Npdu, ConfirmedRequest)> {
    let npdu = decode_npdu(Bytes::copy_from_slice(frame)).unwrap();
    if npdu.is_network_message() {
        return None;
    }
    match decode_apdu(npdu.payload.clone()).unwrap() {
        Apdu::ConfirmedRequest(request) => Some((npdu, request)),
        _ => None,
    }
}

/// The frame with another value in it.
fn rewritten(
    npdu: Npdu,
    request: ConfirmedRequest,
    write: WritePropertyRequest,
    value: &PropertyValue,
) -> Bytes {
    let (mut octets, mut service_request, mut payload, mut frame) = (
        BytesMut::new(),
        BytesMut::new(),
        BytesMut::new(),
        BytesMut::new(),
    );
    encode_property_value(&mut octets, value).unwrap();
    let write = WritePropertyRequest {
        property_value: octets.to_vec(),
        ..write
    };
    write.encode(&mut service_request).unwrap();
    let request = Apdu::ConfirmedRequest(ConfirmedRequest {
        service_request: service_request.freeze(),
        ..request
    });
    encode_apdu(&mut payload, &request).unwrap();
    let npdu = Npdu {
        payload: payload.freeze(),
        ..npdu
    };
    encode_npdu(&mut frame, &npdu).unwrap();
    frame.freeze()
}

/// The end of the link in one node.
pub struct Cable {
    pub port: NodePort,
    pub wire: Arc<Wire>,
    /// Set when the node has lost its power: nothing of it is sent any more.
    pub is_dead: Arc<AtomicBool>,
}

impl TransportPort for Cable {
    async fn start(&mut self) -> Result<mpsc::Receiver<ReceivedNpdu>, Error> {
        self.port.start().await
    }

    async fn stop(&self) -> Result<(), Error> {
        self.port.stop().await
    }

    fn abort(&self) {
        self.port.abort();
    }

    fn closed_on_purpose(&self) -> bool {
        self.port.closed_on_purpose()
    }

    async fn send_unicast(&self, npdu: &[u8], mac: &[u8]) -> Result<(), Error> {
        if self.is_dead.load(Ordering::Relaxed) {
            return Ok(());
        }
        let held = self.wire.slot(npdu).await;
        // The power can go while the device is asked what it holds.
        if self.is_dead.load(Ordering::Relaxed) {
            return Ok(());
        }
        let now = self.wire.clock.now().monotonic();
        let frame = {
            let mut line = self.wire.line();
            let written = line.written.len();
            let frame = line.take(npdu, &held, now);
            if line.written.len() > written && mac[0] != 127 {
                let wrong = format!("a write goes to {mac:?}, which is not on loopback");
                line.wrong.push(wrong);
            }
            frame
        };
        match frame {
            Some(frame) => self.port.send_unicast(&frame, mac).await,
            None => Ok(()),
        }
    }

    async fn send_broadcast(&self, npdu: &[u8]) -> Result<(), Error> {
        if self.is_dead.load(Ordering::Relaxed) {
            return Ok(());
        }
        let now = self.wire.clock.now().monotonic();
        self.wire.line().take(npdu, &PropertyValue::Null, now);
        self.port.send_broadcast(npdu).await
    }

    fn data_link(&self) -> Option<DataLink> {
        self.port.data_link()
    }

    fn local_mac(&self) -> &[u8] {
        self.port.local_mac()
    }

    fn local_receive_apdu_capacity(&self) -> u16 {
        self.port.local_receive_apdu_capacity()
    }
}

mod tests {
    use std::future::poll_fn;
    use std::pin::pin;
    use std::task::Poll;

    use kelva_bench_device::InMemoryLink;

    use super::*;
    use crate::support::{SECOND, SETPOINT, Site, set};

    /// The driver's client asks it when nothing more comes through.
    #[tokio::test(start_paused = true)]
    async fn a_cable_that_was_stopped_says_so() {
        let (site, _node) = Site::with_node().await;
        let mut cable = Cable {
            port: InMemoryLink::new().node_port(),
            wire: Arc::clone(&site.wire),
            is_dead: Arc::default(),
        };
        let _received = cable.start().await.unwrap();
        assert!(!cable.closed_on_purpose());
        cable.stop().await.unwrap();
        assert!(cable.closed_on_purpose());
    }

    /// The cable asks the device what the slot holds before it lets a write through, and the power can go meanwhile.
    #[tokio::test(start_paused = true)]
    async fn a_write_that_waits_in_the_cable_when_the_power_goes_never_leaves() {
        let (site, node) = Site::with_node().await;
        let claim = site.claim(&node, set("a", 21.0)).await.id;
        let frames = site.link.sent_by_node();
        let writes = |frame: &Bytes| service(frame).is_some_and(|it| it.1.service_choice == WRITE);
        let write = frames.into_iter().find(writes).unwrap();
        site.release(&node, claim).await.unwrap();
        assert_eq!((site.sent(), site.slots(SETPOINT).await), ((1, 1), vec![]));
        let cable = Cable {
            port: site.link.node_port(),
            wire: Arc::clone(&site.wire),
            is_dead: Arc::clone(&node.is_dead),
        };
        let mut sends = pin!(cable.send_unicast(&write, &InMemoryLink::DEVICE_MAC));
        let now = poll_fn(|context| Poll::Ready(sends.as_mut().poll(context))).await;
        assert!(now.is_pending(), "it does not wait in the cable");
        node.crash(&site).await;
        sends.await.unwrap();
        site.pass(SECOND).await;
        assert_eq!((site.sent(), site.slots(SETPOINT).await), ((1, 1), vec![]));
    }

    /// The node sends no such release, so this one is made here and given to the check.
    #[tokio::test(start_paused = true)]
    async fn a_release_of_what_the_node_was_not_told_for_that_claim_is_wrong_whatever_the_disk_does()
     {
        let (site, node) = Site::with_node().await;
        let claim = site.claim(&node, set("a", 21.0)).await.id.to_string();
        let held = PropertyValue::Real(26.0);
        site.foreign_write(SETPOINT, 8, held.clone()).await;
        site.pass(3 * SECOND).await;
        let release = WritePropertyRequest {
            object_identifier: SETPOINT.object(),
            property_identifier: PropertyIdentifier::PRESENT_VALUE,
            property_array_index: None,
            property_value: Vec::new(),
            priority: Some(8),
        };
        let number = |number| Some(Value::Number(number));
        let another = || "another".to_owned();
        let cases = [
            // Only this one is the node's: the disk fails, and it was told this number for this claim.
            (true, vec![(claim.clone(), number(26.0))], true),
            (false, vec![(claim.clone(), number(26.0))], false),
            (true, vec![], false),
            (true, vec![(claim.clone(), None)], false),
            (true, vec![(claim.clone(), number(27.0))], false),
            (true, vec![(another(), number(26.0))], false),
            (
                true,
                vec![(claim, number(21.0)), (another(), number(26.0))],
                false,
            ),
        ];
        for (disk_fails, told, is_the_nodes) in cases {
            let case = format!("{disk_fails} {told:?}");
            let mut line = site.wire.line();
            line.storage_fails = disk_fails;
            line.told = Arc::new(Mutex::new(told.into_iter().collect()));
            line.check(&release, &PropertyValue::Null, &held, site.now());
            let wrong = std::mem::take(&mut line.wrong);
            let is_reported = wrong
                .iter()
                .any(|wrong| wrong.ends_with("which is not the node's"));
            assert_eq!(is_reported, !is_the_nodes, "{case}: {wrong:?}");
        }
        site.wire.storage_fails(false);
    }
}
