//! An in-memory link that the node and the devices can leave and take up again.

use std::collections::BTreeMap;
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use bacnet_transport::port::{ReceivedNpdu, TransportPort, stopped_for_good};
use bacnet_types::data_link::DataLink;
use bacnet_types::error::Error;
use bytes::Bytes;
use tokio::sync::mpsc;

/// A data link address: an IPv4 address and a port.
type Mac = [u8; 6];

/// The data link addresses of the node and of the first place. They are BACnet/IP ones: the stack takes an
/// address of one octet for an MS/TP station and refuses it on any other link. And they are on loopback,
/// because the node writes to no other device yet.
const NODE_MAC: Mac = [127, 0, 0, 1, 0xBA, 0xC0];
const DEVICE_MAC: Mac = [127, 0, 0, 2, 0xBA, 0xC0];

/// Frames that wait for one station, as many as the transports queue.
const QUEUE_FRAMES: usize = 256;

/// An in-memory link between the node and any number of devices, one segment of a network, for tests on
/// Tokio's paused clock.
///
/// A frame reaches the station at the address that it names and no other, and a broadcast reaches every
/// station but its sender.
///
/// **One device at each address.** One that joins at an address, or is moved to it, takes the place of the
/// device there, which hears nothing more. What that one still sends goes on under the address that it had.
///
/// **The first place** is there from the beginning, also without a device: [`Self::DEVICE_MAC`], or where
/// [`Self::move_device`] put it. [`SimulatedDevice::start_on`] joins there and
/// [`SimulatedDevice::start_at`] at any address. A test with one device needs no other place.
///
/// Unlike the ends that [`SimulatedDevice::start_in_memory`] gives, a station can let go and a new
/// one takes its place under the same address. So a test restarts a device, puts another device
/// in its place, or lets the node open its link again after a failure. [`Self::cut_off_node`] makes
/// the node's own socket fail, which is not the same as a device that does not answer.
///
/// It keeps every frame that the node sent.
///
/// [`SimulatedDevice::start_at`]: crate::SimulatedDevice::start_at
/// [`SimulatedDevice::start_in_memory`]: crate::SimulatedDevice::start_in_memory
/// [`SimulatedDevice::start_on`]: crate::SimulatedDevice::start_on
#[derive(Clone, Default)]
pub struct InMemoryLink(Arc<Segment>);

#[derive(Default)]
struct Segment {
    /// The devices, each under the address where it is now.
    devices: Mutex<BTreeMap<Mac, Station>>,
    /// The way to the node, while it has a port open.
    node: Mutex<Option<OpenPort>>,
    /// The way to a port of the node that hears nothing any more. It is kept so that the port does
    /// not learn of it.
    silenced: Mutex<Option<OpenPort>>,
    sent_by_node: Mutex<Vec<Bytes>>,
    node_cut_off: AtomicBool,
    /// Where the first place is, once a test has moved it.
    moved_to: Mutex<Option<Mac>>,
}

/// The link's side of a device. Dropped, it ends the receive side of the device's port.
struct Station {
    /// What the frames of the device say that they come from. Its port has it too, and keeps it when
    /// another device takes the place.
    address: Arc<Mutex<Mac>>,
    to_device: mpsc::Sender<ReceivedNpdu>,
}

/// The link's side of a port that the node has open. Dropped, it ends the receive side of the port.
struct OpenPort {
    to_node: mpsc::Sender<ReceivedNpdu>,
    /// What the port answers when it is asked whether it was closed on purpose.
    closed: Arc<AtomicBool>,
}

impl Segment {
    fn first_place(&self) -> Mac {
        lock(&self.moved_to).unwrap_or(DEVICE_MAC)
    }

    /// Moves the device at `from`, if there is one, which takes the place of the one at `to`. Gives whether
    /// there was one.
    fn move_device(&self, from: Mac, to: Mac) -> bool {
        let mut devices = lock(&self.devices);
        let Some(device) = devices.remove(&from) else {
            return false;
        };
        *lock(&device.address) = to;
        devices.insert(to, device);
        true
    }

    /// Brings a frame that comes from `source` to the station at `to`, or to all when it names none. Its
    /// `sender` never gets it, which is the node when it is no device.
    ///
    /// A frame that finds a queue full is lost, as on the real links, and so is one for a station that
    /// stopped. The sender does not learn of it.
    fn carry(&self, npdu: &[u8], source: Mac, to: Option<&[u8]>, sender: Option<&DevicePort>) {
        let is_named = |address: &Mac| to.is_none_or(|to| to == address);
        let bring = |station: &mpsc::Sender<ReceivedNpdu>| {
            let npdu = Bytes::copy_from_slice(npdu);
            let frame = ReceivedNpdu::unverified(npdu, source.into(), to.is_none(), vec![], None);
            let _ = station.try_send(frame);
        };
        if sender.is_some()
            && is_named(&NODE_MAC)
            && let Some(node) = &*lock(&self.node)
        {
            bring(&node.to_node);
        }
        for (address, device) in &*lock(&self.devices) {
            if is_named(address) && !sender.is_some_and(|sender| sender.is_at(device)) {
                bring(&device.to_device);
            }
        }
    }
}

impl InMemoryLink {
    /// The data link address of the first place, also before there is a device, until
    /// [`Self::move_device`] gives it another.
    pub const DEVICE_MAC: [u8; 6] = DEVICE_MAC;

    /// A link without a station.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A port for the node, ready for a BACnet client to start on. It takes the place of the port
    /// before it when it starts.
    #[must_use]
    pub fn node_port(&self) -> NodePort {
        NodePort {
            link: self.clone(),
            closed: Arc::default(),
        }
    }

    /// The address of the first place now, also while no device is there.
    #[must_use]
    pub fn device_address(&self) -> SocketAddrV4 {
        let [a, b, c, d, high, low] = self.0.first_place();
        SocketAddrV4::new(Ipv4Addr::new(a, b, c, d), u16::from_be_bytes([high, low]))
    }

    /// Gives the first place another address: the device there moves with it, and whatever device starts on
    /// the link later joins there. The device keeps what it holds, hears nothing at the address before, and
    /// nothing leaves this process.
    ///
    /// [`SimulatedDevice::mac`] does not follow. [`Self::device_address`] gives the new address.
    ///
    /// [`SimulatedDevice::mac`]: crate::SimulatedDevice::mac
    pub fn move_device(&self, to: SocketAddrV4) {
        let (from, to) = (self.0.first_place(), mac_of(to));
        *lock(&self.0.moved_to) = Some(to);
        self.0.move_device(from, to);
    }

    /// Gives the device at `from` the address `to`, and gives whether there was one. The first place stays
    /// where it is. The device keeps what it holds and hears nothing at the address before.
    ///
    /// [`SimulatedDevice::mac`] does not follow: a test that moves a device knows where it is.
    ///
    /// [`SimulatedDevice::mac`]: crate::SimulatedDevice::mac
    #[must_use = "without a device at the address nothing has moved"]
    pub fn move_device_from(&self, from: SocketAddrV4, to: SocketAddrV4) -> bool {
        self.0.move_device(mac_of(from), mac_of(to))
    }

    /// Makes the node's socket fail: an open port refuses to send and a new one does not start.
    pub fn cut_off_node(&self) {
        self.0.node_cut_off.store(true, Ordering::Relaxed);
    }

    /// Ends [`Self::cut_off_node`].
    pub fn reconnect_node(&self) {
        self.0.node_cut_off.store(false, Ordering::Relaxed);
    }

    /// Ends the receive side of the node's open port and nothing else: the port still sends, and what
    /// comes for the node is lost until it opens another. The stack's UDP port is left like this when
    /// the reads from its socket have failed for ten seconds on end.
    pub fn end_receiving(&self) {
        lock(&self.0.node).take();
    }

    /// Ends the receive side of the node's open port as [`Self::end_receiving`] does, and lets the port
    /// say that it was closed on purpose: somebody closed it past the client that uses it.
    pub fn close_node(&self) {
        if let Some(port) = lock(&self.0.node).take() {
            // The client asks the port as soon as its receive side has ended, which it does when `port` is dropped.
            port.closed.store(true, Ordering::Release);
        }
    }

    /// Lets the node's open port hear nothing any more, without a sign of it, until the node opens
    /// another.
    pub fn silence_receiving(&self) {
        *lock(&self.0.silenced) = lock(&self.0.node).take();
    }

    /// Hands the node a frame that seems to come from the first place. Anyone on a real network
    /// can send one.
    pub fn hand_to_node(&self, npdu: Bytes) {
        self.hand_to_node_from(self.0.first_place(), npdu);
    }

    /// Hands the node a frame that comes from the station at `mac`.
    pub fn hand_to_node_from(&self, mac: [u8; 6], npdu: Bytes) {
        let frame = ReceivedNpdu::unverified(npdu, mac.into(), false, vec![], None);
        if let Some(node) = &*lock(&self.0.node) {
            let _ = node.to_node.try_send(frame);
        }
    }

    /// Every frame that the node sent so far, in order, also the ones that no device took.
    #[must_use]
    pub fn sent_by_node(&self) -> Vec<Bytes> {
        lock(&self.0.sent_by_node).clone()
    }

    /// The port of a device that joins at `address`, or at the first place when it says none. It takes the
    /// place of the device there when it starts.
    pub(crate) fn device_port(&self, address: Option<SocketAddrV4>) -> DevicePort {
        let joins_at = address.map_or_else(|| self.0.first_place(), mac_of);
        DevicePort {
            segment: Arc::clone(&self.0),
            mac: address.map_or(DEVICE_MAC, mac_of),
            address: Arc::new(Mutex::new(joins_at)),
            stopped: AtomicBool::new(false),
        }
    }

    /// Brings what the node sends to the device at `to`, or to all, unless the node's socket fails.
    fn send(&self, npdu: &[u8], to: Option<&[u8]>) -> Result<(), Error> {
        if self.0.node_cut_off.load(Ordering::Relaxed) {
            return Err(cut_off());
        }
        lock(&self.0.sent_by_node).push(Bytes::copy_from_slice(npdu));
        self.0.carry(npdu, NODE_MAC, to, None);
        Ok(())
    }
}

fn mac_of(address: SocketAddrV4) -> Mac {
    let [a, b, c, d] = address.ip().octets();
    let [high, low] = address.port().to_be_bytes();
    [a, b, c, d, high, low]
}

fn cut_off() -> Error {
    Error::Transport(io::Error::new(
        io::ErrorKind::NetworkDown,
        "the script cut the node off",
    ))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A pointer or a list is whole after any panic.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The node's end of an [`InMemoryLink`].
pub struct NodePort {
    link: InMemoryLink,
    /// Whether it was closed on purpose since it last started.
    closed: Arc<AtomicBool>,
}

impl NodePort {
    /// Closes the port, unless it is closed already. The port that the node opened after this one goes on.
    fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let is_this = |port: &mut OpenPort| Arc::ptr_eq(&port.closed, &self.closed);
        lock(&self.link.0.node).take_if(is_this);
    }
}

impl TransportPort for NodePort {
    async fn start(&mut self) -> Result<mpsc::Receiver<ReceivedNpdu>, Error> {
        if self.link.0.node_cut_off.load(Ordering::Relaxed) {
            return Err(cut_off());
        }
        let (to_node, from_link) = mpsc::channel(QUEUE_FRAMES);
        self.closed.store(false, Ordering::Release);
        let closed = Arc::clone(&self.closed);
        *lock(&self.link.0.node) = Some(OpenPort { to_node, closed });
        Ok(from_link)
    }

    async fn stop(&self) -> Result<(), Error> {
        self.close();
        Ok(())
    }

    fn abort(&self) {
        self.close();
    }

    fn closed_on_purpose(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    async fn send_unicast(&self, npdu: &[u8], mac: &[u8]) -> Result<(), Error> {
        self.link.send(npdu, Some(mac))
    }

    async fn send_broadcast(&self, npdu: &[u8]) -> Result<(), Error> {
        self.link.send(npdu, None)
    }

    fn data_link(&self) -> Option<DataLink> {
        Some(DataLink::Loopback)
    }

    fn local_mac(&self) -> &[u8] {
        &NODE_MAC
    }

    fn local_receive_apdu_capacity(&self) -> u16 {
        1476
    }
}

/// A device's end of an [`InMemoryLink`]. It starts once.
pub(crate) struct DevicePort {
    segment: Arc<Segment>,
    /// The address that the port was made with, which it gives as its own wherever it is.
    mac: Mac,
    /// Where the device is, or was when another one took its place.
    address: Arc<Mutex<Mac>>,
    stopped: AtomicBool,
}

impl DevicePort {
    /// Whether `station` is the link's side of this port.
    fn is_at(&self, station: &Station) -> bool {
        Arc::ptr_eq(&station.address, &self.address)
    }

    /// Leaves the link, unless another device has the place already.
    fn close(&self) {
        self.stopped.store(true, Ordering::Release);
        lock(&self.segment.devices).retain(|_, station| !self.is_at(station));
    }

    fn send(&self, npdu: &[u8], to: Option<&[u8]>) -> Result<(), Error> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(stopped_for_good());
        }
        let source = *lock(&self.address);
        self.segment.carry(npdu, source, to, Some(self));
        Ok(())
    }
}

impl TransportPort for DevicePort {
    async fn start(&mut self) -> Result<mpsc::Receiver<ReceivedNpdu>, Error> {
        let (to_device, from_link) = mpsc::channel(QUEUE_FRAMES);
        let address = Arc::clone(&self.address);
        let joins_at = *lock(&address);
        let station = Station { address, to_device };
        lock(&self.segment.devices).insert(joins_at, station);
        Ok(from_link)
    }

    async fn stop(&self) -> Result<(), Error> {
        self.close();
        Ok(())
    }

    fn abort(&self) {
        self.close();
    }

    fn closed_on_purpose(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    async fn send_unicast(&self, npdu: &[u8], mac: &[u8]) -> Result<(), Error> {
        self.send(npdu, Some(mac))
    }

    async fn send_broadcast(&self, npdu: &[u8]) -> Result<(), Error> {
        self.send(npdu, None)
    }

    fn data_link(&self) -> Option<DataLink> {
        Some(DataLink::Loopback)
    }

    fn local_mac(&self) -> &[u8] {
        &self.mac
    }

    fn local_receive_apdu_capacity(&self) -> u16 {
        1476
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: u8 = 2;

    fn mac(number: u8) -> Mac {
        [127, 0, 0, number, 0xBA, 0xC0]
    }

    fn at(number: u8) -> SocketAddrV4 {
        SocketAddrV4::new([127, 0, 0, number].into(), 47808)
    }

    async fn send(port: &impl TransportPort, to: Option<u8>) {
        let sent = match to {
            Some(number) => port.send_unicast(b"a frame", &mac(number)).await,
            None => port.send_broadcast(b"a frame").await,
        };
        sent.unwrap();
    }

    /// Where each frame that waits comes from, and whether it was sent to all.
    fn heard(from_link: &mut mpsc::Receiver<ReceivedNpdu>) -> Vec<(Vec<u8>, bool)> {
        let frames = std::iter::from_fn(|| from_link.try_recv().ok());
        let frame = |frame: ReceivedNpdu| (frame.source_mac.to_vec(), frame.link_layer_group);
        frames.map(frame).collect()
    }

    #[tokio::test]
    async fn a_frame_reaches_the_station_that_it_names_alone_and_a_broadcast_all_but_its_sender() {
        let link = InMemoryLink::new();
        let mut node = link.node_port();
        // The node is the station 1, and nobody is at 5.
        let mut received = vec![node.start().await.unwrap()];
        let mut devices = Vec::new();
        for number in 2..=4 {
            let mut port = link.device_port(Some(at(number)));
            received.push(port.start().await.unwrap());
            devices.push(port);
        }
        for sender in 1..=4 {
            for to in [Some(1), Some(2), Some(3), Some(4), Some(5), None] {
                match sender {
                    1 => send(&node, to).await,
                    device => send(&devices[usize::from(device) - 2], to).await,
                }
                for (station, from_link) in (1..).zip(&mut received) {
                    let is_named = to.is_none_or(|to| to == station) && station != sender;
                    let expected = is_named.then(|| (mac(sender).to_vec(), to.is_none()));
                    let expected: Vec<_> = expected.into_iter().collect();
                    let case = format!("from {sender} to {to:?} at {station}");
                    assert_eq!(heard(from_link), expected, "{case}");
                }
            }
        }
    }

    #[tokio::test]
    async fn a_device_that_lost_its_place_hears_nothing_and_sends_under_the_address_that_it_had() {
        let link = InMemoryLink::new();
        let mut node = link.node_port();
        let mut at_node = node.start().await.unwrap();
        let (mut old, mut new) = (link.device_port(None), link.device_port(None));
        let at_old = old.start().await.unwrap();
        let mut at_new = new.start().await.unwrap();
        assert!(at_old.is_closed());
        link.move_device(at(7));
        send(&node, Some(7)).await;
        assert_eq!(heard(&mut at_new).len(), 1);

        send(&old, Some(1)).await;
        send(&new, Some(1)).await;
        let expected = [FIRST, 7].map(|number| (mac(number).to_vec(), false));
        assert_eq!(heard(&mut at_node), expected);

        // The end of one leaves the place to the one that took it.
        let mut last = link.device_port(None);
        let mut at_last = last.start().await.unwrap();
        new.stop().await.unwrap();
        assert!(new.send_broadcast(b"a frame").await.is_err());
        assert!(new.closed_on_purpose() && !last.closed_on_purpose());
        send(&node, Some(7)).await;
        assert_eq!(heard(&mut at_last).len(), 1);
    }
}
