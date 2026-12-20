//! An in-memory link that both ends can leave and take up again.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use bacnet_transport::loopback::LoopbackTransport;
use bacnet_transport::port::{ReceivedNpdu, TransportPort};
use bacnet_types::data_link::DataLink;
use bacnet_types::error::Error;
use bytes::Bytes;
use tokio::sync::mpsc;

/// The data link addresses of the two ends. They have the length of BACnet/IP ones: the stack takes
/// an address of one octet for an MS/TP station and refuses it on any other link.
const NODE_MAC: [u8; 6] = [192, 0, 2, 1, 0xBA, 0xC0];
const DEVICE_MAC: [u8; 6] = [192, 0, 2, 2, 0xBA, 0xC0];

/// Frames that wait for the node, as many as the transports queue.
const QUEUE_FRAMES: usize = 256;

/// An in-memory link between the node and one device, for tests on Tokio's paused clock.
///
/// Unlike the ends that [`SimulatedDevice::start_in_memory`] gives, either end can let go and a new
/// one takes its place under the same address. So a test restarts the device, puts another device
/// in its place, or lets the node open its link again after a failure. [`Self::cut_off_node`] makes
/// the node's own socket fail, which is not the same as a device that does not answer.
///
/// It keeps every frame that the node sent.
///
/// [`SimulatedDevice::start_in_memory`]: crate::SimulatedDevice::start_in_memory
#[derive(Clone, Default)]
pub struct InMemoryLink(Arc<Ends>);

#[derive(Default)]
struct Ends {
    /// The link's side of the device that was attached last.
    device: Mutex<Option<Arc<LoopbackTransport>>>,
    /// Where the frames for the node go, while it has a port open.
    node: Mutex<Option<mpsc::Sender<ReceivedNpdu>>>,
    /// The way to a port of the node that hears nothing any more. It is kept so that the port does
    /// not learn of it.
    silenced: Mutex<Option<mpsc::Sender<ReceivedNpdu>>>,
    sent_by_node: Mutex<Vec<Bytes>>,
    node_cut_off: AtomicBool,
}

impl InMemoryLink {
    /// The data link address of whatever device is on the link, also before there is one.
    pub const DEVICE_MAC: [u8; 6] = DEVICE_MAC;

    /// A link with nothing at either end.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A port for the node, ready for a BACnet client to start on. It takes the place of the port
    /// before it when it starts.
    #[must_use]
    pub fn node_port(&self) -> NodePort {
        NodePort(self.clone())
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
    /// a read from its socket fails.
    pub fn end_receiving(&self) {
        lock(&self.0.node).take();
    }

    /// Lets the node's open port hear nothing any more, without a sign of it, until the node opens
    /// another.
    pub fn silence_receiving(&self) {
        *lock(&self.0.silenced) = lock(&self.0.node).take();
    }

    /// Hands the node a frame that seems to come from the device's address. Anyone on a real network
    /// can send one.
    pub fn hand_to_node(&self, npdu: Bytes) {
        self.hand_to_node_from(DEVICE_MAC, npdu);
    }

    /// Hands the node a frame that comes from the station at `mac`.
    pub fn hand_to_node_from(&self, mac: [u8; 6], npdu: Bytes) {
        let frame = ReceivedNpdu::unverified(npdu, mac.into(), false, vec![], None);
        if let Some(node) = &*lock(&self.0.node) {
            let _ = node.try_send(frame);
        }
    }

    /// Every frame that the node sent so far, in order, also the ones that no device took.
    #[must_use]
    pub fn sent_by_node(&self) -> Vec<Bytes> {
        lock(&self.0.sent_by_node).clone()
    }

    /// The device's end, for a device that starts now. The device before it no longer hears the
    /// node.
    pub(crate) async fn attach_device(&self) -> Result<LoopbackTransport, Error> {
        let (mut link, device) = LoopbackTransport::pair(&NODE_MAC[..], &DEVICE_MAC[..]);
        let mut from_device = link.start().await?;
        *lock(&self.0.device) = Some(Arc::new(link));
        let ends = Arc::clone(&self.0);
        // It ends with the device, which holds the other side of the channel.
        tokio::spawn(async move {
            while let Some(frame) = from_device.recv().await {
                let node = lock(&ends.node).clone();
                if let Some(node) = node {
                    // A frame that finds the queue full is lost, as on the real links.
                    let _ = node.try_send(frame);
                }
            }
        });
        Ok(device)
    }

    /// The device that hears what the node sends now, unless the node's socket fails.
    fn send(&self, npdu: &[u8]) -> Result<Option<Arc<LoopbackTransport>>, Error> {
        if self.0.node_cut_off.load(Ordering::Relaxed) {
            return Err(cut_off());
        }
        lock(&self.0.sent_by_node).push(Bytes::copy_from_slice(npdu));
        Ok(lock(&self.0.device).clone())
    }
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
pub struct NodePort(InMemoryLink);

impl TransportPort for NodePort {
    async fn start(&mut self) -> Result<mpsc::Receiver<ReceivedNpdu>, Error> {
        if self.0.0.node_cut_off.load(Ordering::Relaxed) {
            return Err(cut_off());
        }
        let (to_node, from_link) = mpsc::channel(QUEUE_FRAMES);
        *lock(&self.0.0.node) = Some(to_node);
        Ok(from_link)
    }

    async fn stop(&self) -> Result<(), Error> {
        Ok(())
    }

    async fn send_unicast(&self, npdu: &[u8], mac: &[u8]) -> Result<(), Error> {
        match self.0.send(npdu)? {
            // A device that stopped does not take the frame, and the node does not learn of it.
            Some(device) if mac == DEVICE_MAC => {
                let _ = device.send_unicast(npdu, mac).await;
            }
            _ => {}
        }
        Ok(())
    }

    async fn send_broadcast(&self, npdu: &[u8]) -> Result<(), Error> {
        if let Some(device) = self.0.send(npdu)? {
            let _ = device.send_broadcast(npdu).await;
        }
        Ok(())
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
