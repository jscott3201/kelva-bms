//! The link under the stack's client, with a gate for what goes out.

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
use tokio::sync::{mpsc, watch};

use super::gate::{Frame, Gate};

/// A transport whose way out is behind the [`Gate`], so that nothing goes out that could change a device
/// unless an order has opened it.
///
/// Nothing else is changed: every other method answers for the transport itself. One that the stack adds
/// with an answer of its own has to be passed on here too, and no compiler error tells of one that is not.
pub(super) struct Listening<T> {
    transport: T,
    gate: Arc<Gate>,
}

impl<T> Listening<T> {
    /// Wraps `transport`, which has not started.
    pub(super) const fn new(transport: T, gate: Arc<Gate>) -> Self {
        Self { transport, gate }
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

impl<T: TransportPort> TransportPort for Listening<T> {
    async fn start(&mut self) -> Result<mpsc::Receiver<ReceivedNpdu>, Error> {
        self.transport.start().await
    }

    async fn stop(&self) -> Result<(), Error> {
        self.transport.stop().await
    }

    fn abort(&self) {
        self.transport.abort();
    }

    fn closed_on_purpose(&self) -> bool {
        self.transport.closed_on_purpose()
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use kelva_bench_device::InMemoryLink;

    use super::*;

    #[tokio::test]
    async fn a_link_that_is_given_up_is_let_go_of() {
        let link = InMemoryLink::new();
        let mut port = Listening::new(link.node_port(), Arc::default());
        let mut received = port.start().await.unwrap();
        port.abort();
        assert!(port.closed_on_purpose());
        assert!(received.recv().await.is_none());
    }
}
