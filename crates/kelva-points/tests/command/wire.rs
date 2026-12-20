//! The link between the node and the device, and what has to hold for each request that writes on it.

use std::collections::BTreeMap;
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
use kelva_base::clock::{Clock, MonotonicTime};
use kelva_bench_device::{NodePort, SimulatedDevice};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use tokio::sync::mpsc;
use tokio::time::sleep;

/// For how long the driver writes by what it has read, from when it asked: half the time that it waits for
/// an answer, a pause between two requests, and the time that the slowest device here takes for its two
/// answers. What somebody else does in this time may be found too late by any node.
const READ_COUNTS_FOR: Duration = Duration::from_millis(1500 + 100 + 2 * 500);

/// How long a request that writes takes when it is late. The node has given it up by then.
pub const LATE: Duration = Duration::from_secs(5);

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
    /// It waits somewhere, and is carried out when nobody waits for an answer any more.
    Late,
}

struct Line {
    written: Vec<Written>,
    /// What was wrong with a request at the moment it left.
    wrong: Vec<String>,
    fate: Fate,
    /// The device makes a number out of this step from the one that it is sent.
    rounds_to: Option<f64>,
    /// The device at the address.
    instance: u32,
    device: Arc<SimulatedDevice>,
    /// What others wrote last to each slot that is the node's.
    foreign: BTreeMap<ObjectIdentifier, PropertyValue>,
    /// When another device came or somebody else wrote.
    changed: MonotonicTime,
    /// The ledger, by a connection of its own. It goes on reading the file when that is moved away.
    ledger: Option<Connection>,
    /// Whether the node can store nothing now, so an end need not be in the ledger.
    storage_fails: bool,
}

impl Wire {
    pub fn new(clock: Clock, device: Arc<SimulatedDevice>) -> Self {
        let line = Line {
            written: Vec::new(),
            wrong: Vec::new(),
            fate: Fate::Arrives,
            rounds_to: None,
            instance: INSTANCE,
            device,
            foreign: BTreeMap::new(),
            changed: clock.now().monotonic(),
            ledger: None,
            storage_fails: false,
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

    /// What `ask` finds in the ledger.
    pub fn in_ledger<T>(&self, ask: impl FnOnce(&Connection) -> T) -> T {
        ask(self.line().ledger.as_ref().unwrap())
    }

    pub fn storage_fails(&self, fails: bool) {
        self.line().storage_fails = fails;
    }

    /// What becomes of the requests that write from now on.
    pub fn writes_are(&self, fate: Fate) {
        self.line().fate = fate;
    }

    /// From now on the device rounds each number that is written.
    pub fn round_to(&self, step: f64) {
        self.line().rounds_to = Some(step);
    }

    /// Another device is at the address, with nothing of others in its slots.
    pub fn exchanged(&self, instance: u32, device: Arc<SimulatedDevice>) {
        let mut line = self.line();
        line.instance = instance;
        line.device = device;
        line.foreign.clear();
        line.changed = self.clock.now().monotonic();
    }

    /// Somebody else has written `value` to the node's slot of `object`.
    pub fn written_by_another(&self, object: ObjectIdentifier, value: PropertyValue) {
        let mut line = self.line();
        line.foreign.insert(object, value);
        line.changed = self.clock.now().monotonic();
    }

    /// Whether somebody else wrote `held` to the node's slot of `object` last.
    pub fn is_foreign(&self, object: ObjectIdentifier, held: &PropertyValue) -> bool {
        self.line().foreign.get(&object) == Some(held)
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
        let same = Some(Bytes::copy_from_slice(frame));
        let Some((npdu, request)) = service(frame) else {
            return same;
        };
        let service = request.service_choice;
        let reads = [
            ConfirmedServiceChoice::READ_PROPERTY,
            ConfirmedServiceChoice::READ_PROPERTY_MULTIPLE,
        ];
        if reads.contains(&service) {
            return same;
        }
        if service != WRITE {
            self.wrong.push(format!("the service {service} was sent"));
            return same;
        }
        let write = WritePropertyRequest::decode(&request.service_request).unwrap();
        let (value, _) = decode_application_value(&write.property_value, 0).unwrap();
        let claim = self.check(&write, &value, held, now);
        self.written.push(Written {
            object: write.object_identifier,
            value: value.clone(),
            priority: write.priority,
            claim,
            is_lost: self.fate != Fate::Arrives,
        });
        match self.fate {
            Fate::Arrives => {}
            Fate::Lost => return None,
            Fate::Late => {
                let device = Arc::clone(&self.device);
                let object = write.object_identifier;
                tokio::spawn(async move {
                    sleep(LATE).await;
                    device.write_slot(object, 8, value).await.unwrap();
                });
                return None;
            }
        }
        match (value, self.rounds_to) {
            (PropertyValue::Real(number), Some(step)) => {
                let number = ((f64::from(number) / step).round() * step) as f32;
                Some(rewritten(
                    npdu,
                    request,
                    write,
                    &PropertyValue::Real(number),
                ))
            }
            _ => same,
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
            let is_free = *held == PropertyValue::Null && !is_release;
            if !is_free && !self.is_ours(&place, is_release, held) {
                wrong.push(format!("the slot holds {held:?}, which is not the node's"));
            }
        }
        let ledger = self.ledger.as_ref().unwrap();
        let row = "SELECT claim, state, write_sent, sent_value, release_sent FROM points_claim
            WHERE place = ?1 AND state NOT IN ('over', 'refused')";
        let row = ledger
            .query_row(row, [place], |row| {
                let text = |column: usize| row.get::<_, String>(column).unwrap();
                Ok([text(0), text(1), text(2), text(3), text(4)])
            })
            .optional()
            .unwrap();
        let claim = match (row, is_release) {
            (Some([claim, state, sent, held, _]), false) => {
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
            (Some([claim, state, _, _, sent]), true) => {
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

    /// Whether `held` is the value that the node has at `place`, by its ledger. Nobody can tell it from the
    /// same value of somebody else.
    ///
    /// The claim's own value counts for a release, and that of the claim before it for as long as nobody
    /// knows what came of the write.
    fn is_ours(&self, place: &str, is_release: bool, held: &PropertyValue) -> bool {
        let ours = "SELECT coalesce(own.write_after, own.sent_value), own.outcome,
                coalesce(before.write_after, before.sent_value)
            FROM points_claim own LEFT JOIN points_claim before ON before.claim = own.replaces
            WHERE own.place = ?1 AND own.state NOT IN ('over', 'refused')";
        let ledger = self.ledger.as_ref().unwrap();
        let ours = ledger.query_row(ours, [place], |row| {
            let (own, outcome): (String, String) = (row.get(0)?, row.get(1)?);
            let before: Option<String> = row.get(2)?;
            let own = is_release.then_some(own);
            Ok([own, before.filter(|_| outcome == "unknown")])
        });
        let ours = ours.optional().unwrap().unwrap_or_default();
        *held != PropertyValue::Null && ours.contains(&Some(as_stored(held)))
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

    async fn send_unicast(&self, npdu: &[u8], mac: &[u8]) -> Result<(), Error> {
        if self.is_dead.load(Ordering::Relaxed) {
            return Ok(());
        }
        let held = self.wire.slot(npdu).await;
        let now = self.wire.clock.now().monotonic();
        let frame = self.wire.line().take(npdu, &held, now);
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
