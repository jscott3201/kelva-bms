//! The device's connection to its network, which the script can cut and mend.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bacnet_transport::any::AnyTransport;
use bacnet_transport::bip::BipTransport;
use bacnet_transport::bvll::decode_bip_mac;
use bacnet_transport::port::{DataAttribute, GroupDestinations, ReceivedNpdu, TransportPort};
use bacnet_types::data_link::DataLink;
use bacnet_types::error::Error;
use tokio::sync::{mpsc, watch};
use tokio::task::AbortHandle;

/// Frames that wait between the transport and the server, as many as the transports queue.
const QUEUE_FRAMES: usize = 256;

/// A transport that loses every frame, in both directions, while the device is not answering.
///
/// A lost frame is an ordinary loss to both ends: the send succeeds, and the request never arrives.
/// On UDP the link also takes frames from this machine only. The transport binds port 0 on the
/// wildcard address even for a loopback interface, so without this a machine on the same network
/// could reach the device.
pub(crate) struct ScriptedLink {
    transport: AnyTransport,
    answering: Arc<AtomicBool>,
    receiver: Option<AbortHandle>,
}

impl ScriptedLink {
    /// Wraps `transport`, which has not started. The link carries frames while `answering` is true.
    pub(crate) fn new(transport: impl Into<AnyTransport>, answering: Arc<AtomicBool>) -> Self {
        Self {
            transport: transport.into(),
            answering,
            receiver: None,
        }
    }

    fn is_cut(&self) -> bool {
        !self.answering.load(Ordering::Acquire)
    }
}

/// Passes on what the transport receives while the device answers, until either end closes.
async fn receive(
    mut from_transport: mpsc::Receiver<ReceivedNpdu>,
    to_server: mpsc::Sender<ReceivedNpdu>,
    answering: Arc<AtomicBool>,
    link: Option<DataLink>,
) {
    loop {
        let frame = tokio::select! {
            biased;
            () = to_server.closed() => return,
            frame = from_transport.recv() => frame,
        };
        let Some(frame) = frame else { return };
        let passes =
            answering.load(Ordering::Acquire) && sent_from_this_machine(link, &frame.source_mac);
        if passes && to_server.send(frame).await.is_err() {
            return;
        }
    }
}

/// Whether the frame's sender is on this machine: always in memory, and on UDP when the source is
/// a loopback address.
fn sent_from_this_machine(link: Option<DataLink>, source_mac: &[u8]) -> bool {
    link == Some(DataLink::Loopback)
        || decode_bip_mac(source_mac).is_ok_and(|(ip, _)| Ipv4Addr::from(ip).is_loopback())
}

/// Every method answers for the wrapped transport, as the trait asks of a wrapper, except two
/// groups that nothing here calls: what a router asks of its ports, and the registration of the
/// link as a Network Port object. The device is no router and has no such object.
impl TransportPort for ScriptedLink {
    async fn start(&mut self) -> Result<mpsc::Receiver<ReceivedNpdu>, Error> {
        let from_transport = self.transport.start().await?;
        let (to_server, from_link) = mpsc::channel(QUEUE_FRAMES);
        let answering = Arc::clone(&self.answering);
        let link = self.transport.data_link();
        let task = tokio::spawn(receive(from_transport, to_server, answering, link));
        self.receiver = Some(task.abort_handle());
        Ok(from_link)
    }

    async fn stop(&self) -> Result<(), Error> {
        self.receiver.iter().for_each(AbortHandle::abort);
        self.transport.stop().await
    }

    fn abort(&self) {
        self.receiver.iter().for_each(AbortHandle::abort);
        self.transport.abort();
    }

    async fn send_unicast(&self, npdu: &[u8], mac: &[u8]) -> Result<(), Error> {
        if self.is_cut() {
            return Ok(());
        }
        self.transport.send_unicast(npdu, mac).await
    }

    async fn send_unicast_with_data_attributes<'a>(
        &'a self,
        npdu: &'a [u8],
        mac: &'a [u8],
        data_attributes: &'a [DataAttribute],
    ) -> Result<(), Error> {
        if self.is_cut() {
            return Ok(());
        }
        self.transport
            .send_unicast_with_data_attributes(npdu, mac, data_attributes)
            .await
    }

    async fn send_broadcast(&self, npdu: &[u8]) -> Result<(), Error> {
        if self.is_cut() {
            return Ok(());
        }
        self.transport.send_broadcast(npdu).await
    }

    async fn send_broadcast_with_data_attributes<'a>(
        &'a self,
        npdu: &'a [u8],
        data_attributes: &'a [DataAttribute],
    ) -> Result<(), Error> {
        if self.is_cut() {
            return Ok(());
        }
        self.transport
            .send_broadcast_with_data_attributes(npdu, data_attributes)
            .await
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

    fn bip_broadcast_endpoint(&self) -> Option<SocketAddrV4> {
        self.transport.bip_broadcast_endpoint()
    }

    fn supports_local_nonrouter_number_controls(&self) -> bool {
        self.transport.supports_local_nonrouter_number_controls()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_udp_frame_from_another_machine_is_not_taken() {
        let udp = Some(DataLink::Bip);
        assert!(sent_from_this_machine(udp, &[127, 0, 0, 1, 0xBA, 0xC0]));
        for elsewhere in [[192, 168, 1, 20, 0xBA, 0xC0], [0, 0, 0, 0, 0, 0]] {
            assert!(!sent_from_this_machine(udp, &elsewhere), "{elsewhere:?}");
        }
    }

    #[test]
    fn a_udp_frame_with_no_readable_source_is_not_taken() {
        for source in [&[][..], &[127], &[127, 0, 0, 1], &[127, 0, 0, 1, 0, 0, 0]] {
            assert!(!sent_from_this_machine(Some(DataLink::Bip), source));
            assert!(!sent_from_this_machine(None, source));
        }
    }
}
