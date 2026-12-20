//! The link under the stack's client, with a sign of when it hears nothing any more, and a gate for what
//! goes out.

use std::net::SocketAddrV4;
use std::sync::Arc;

use bacnet_npdu::NpduLimits;
use bacnet_transport::bip::BipTransport;
use bacnet_transport::bip6::Bip6Transport;
use bacnet_transport::port::{
    Bip6Port, BipPort, DataAttribute, GroupDestinations, ReceivedNpdu, TransportPort,
};
use bacnet_types::data_link::DataLink;
use bacnet_types::error::Error;
use bacnet_types::sc_port::ScPortStatus;
use tokio::sync::{Notify, mpsc, watch};
use tokio::task::AbortHandle;

use super::gate::{Frame, Gate};

/// Frames that wait between the transport and the client, as many as the transports queue.
const QUEUE_FRAMES: usize = 256;

/// A transport that tells when its receive side has ended.
///
/// The stack's UDP port stops to receive when a read from its socket fails, and goes on to send. The
/// client says nothing of it: every request from then on looks like one that a device left
/// unanswered. The one sign is the end of the channel that carries the received frames, so the frames
/// pass through here.
///
/// What the client sends passes the [`Gate`], so that nothing goes out that could change a device unless an
/// order has opened it. Nothing else is changed: every other method answers for the transport itself.
pub(super) struct Listening<T> {
    transport: T,
    gate: Arc<Gate>,
    ended: Arc<Notify>,
    relay: Option<AbortHandle>,
}

impl<T> Listening<T> {
    /// Wraps `transport`, which has not started. The second value is notified once when nothing
    /// more can come through: the transport ended its side, or the client dropped its own.
    pub(super) fn new(transport: T, gate: Arc<Gate>) -> (Self, Arc<Notify>) {
        let ended = Arc::new(Notify::new());
        let listening = Self {
            transport,
            gate,
            ended: Arc::clone(&ended),
            relay: None,
        };
        (listening, ended)
    }
}

/// Tells of the end, however the task that holds it ends.
struct End(Arc<Notify>);

impl Drop for End {
    fn drop(&mut self) {
        self.0.notify_one();
    }
}

impl<T: TransportPort> Listening<T> {
    /// Tells the gate that the link took a frame.
    fn took(&self, frame: Frame) {
        if frame == Frame::Writes {
            self.gate.taken();
        }
    }
}

/// Passes frames on until either side ends.
async fn relay(
    mut from_transport: mpsc::Receiver<ReceivedNpdu>,
    to_client: mpsc::Sender<ReceivedNpdu>,
    _end: End,
) {
    loop {
        let frame = tokio::select! {
            biased;
            () = to_client.closed() => return,
            frame = from_transport.recv() => frame,
        };
        let Some(frame) = frame else { return };
        if to_client.send(frame).await.is_err() {
            return;
        }
    }
}

impl<T: TransportPort> TransportPort for Listening<T> {
    async fn start(&mut self) -> Result<mpsc::Receiver<ReceivedNpdu>, Error> {
        let from_transport = self.transport.start().await?;
        let (to_client, from_link) = mpsc::channel(QUEUE_FRAMES);
        let end = End(Arc::clone(&self.ended));
        let task = tokio::spawn(relay(from_transport, to_client, end));
        self.relay = Some(task.abort_handle());
        Ok(from_link)
    }

    async fn stop(&self) -> Result<(), Error> {
        self.relay.iter().for_each(AbortHandle::abort);
        self.transport.stop().await
    }

    fn abort(&self) {
        self.relay.iter().for_each(AbortHandle::abort);
        self.transport.abort();
    }

    async fn send_unicast(&self, npdu: &[u8], mac: &[u8]) -> Result<(), Error> {
        let frame = self.gate.pass(npdu)?;
        self.transport.send_unicast(npdu, mac).await?;
        self.took(frame);
        Ok(())
    }

    async fn send_unicast_with_data_attributes<'a>(
        &'a self,
        npdu: &'a [u8],
        mac: &'a [u8],
        data_attributes: &'a [DataAttribute],
    ) -> Result<(), Error> {
        let frame = self.gate.pass(npdu)?;
        self.transport
            .send_unicast_with_data_attributes(npdu, mac, data_attributes)
            .await?;
        self.took(frame);
        Ok(())
    }

    async fn send_broadcast(&self, npdu: &[u8]) -> Result<(), Error> {
        let frame = self.gate.pass(npdu)?;
        self.transport.send_broadcast(npdu).await?;
        self.took(frame);
        Ok(())
    }

    async fn send_broadcast_with_data_attributes<'a>(
        &'a self,
        npdu: &'a [u8],
        data_attributes: &'a [DataAttribute],
    ) -> Result<(), Error> {
        let frame = self.gate.pass(npdu)?;
        self.transport
            .send_broadcast_with_data_attributes(npdu, data_attributes)
            .await?;
        self.took(frame);
        Ok(())
    }

    fn data_link(&self) -> Option<DataLink> {
        self.transport.data_link()
    }

    fn attached_networks(&self) -> &[u16] {
        self.transport.attached_networks()
    }

    fn attached_data_links(&self) -> &[DataLink] {
        self.transport.attached_data_links()
    }

    fn bip_transport(&self) -> Option<&BipTransport> {
        self.transport.bip_transport()
    }

    fn bip6_transport(&self) -> Option<&Bip6Transport> {
        self.transport.bip6_transport()
    }

    fn bip_broadcast_endpoint(&self) -> Option<SocketAddrV4> {
        self.transport.bip_broadcast_endpoint()
    }

    fn supports_local_nonrouter_number_controls(&self) -> bool {
        self.transport.supports_local_nonrouter_number_controls()
    }

    fn bip_port(&self) -> Option<BipPort> {
        self.transport.bip_port()
    }

    fn bip6_port(&self) -> Option<Bip6Port> {
        self.transport.bip6_port()
    }

    fn sc_port_status(&self) -> Option<Arc<dyn ScPortStatus>> {
        self.transport.sc_port_status()
    }

    fn retain_network_port_lease(&mut self, lease: Arc<()>) -> Result<(), Error> {
        self.transport.retain_network_port_lease(lease)
    }

    fn prepare_for_routing(&mut self) {
        self.transport.prepare_for_routing();
    }

    fn local_mac(&self) -> &[u8] {
        self.transport.local_mac()
    }

    fn local_receive_apdu_capacity(&self) -> u16 {
        self.transport.local_receive_apdu_capacity()
    }

    fn egress_apdu_limit(&self) -> u16 {
        self.transport.egress_apdu_limit()
    }

    fn max_npdu(&self) -> NpduLimits {
        self.transport.max_npdu()
    }

    fn max_npdu_changes(&self) -> Option<watch::Receiver<NpduLimits>> {
        self.transport.max_npdu_changes()
    }

    fn link_returns(&self) -> Option<watch::Receiver<u64>> {
        self.transport.link_returns()
    }

    fn is_broadcast_mac(&self, mac: &[u8]) -> bool {
        self.transport.is_broadcast_mac(mac)
    }

    fn is_group_destination(&self, mac: &[u8]) -> bool {
        self.transport.is_group_destination(mac)
    }

    fn group_destinations(&self) -> GroupDestinations {
        self.transport.group_destinations()
    }

    fn local_broadcast_destinations(&self) -> GroupDestinations {
        self.transport.local_broadcast_destinations()
    }
}
