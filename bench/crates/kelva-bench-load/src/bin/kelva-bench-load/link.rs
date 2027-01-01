//! The link of a device, and of the client that asks the devices: UDP at one address, without a broadcast.

use std::io::ErrorKind;
use std::net::{Ipv4Addr, UdpSocket};

use bacnet_transport::bip::BipTransport;
use bacnet_transport::port::{GroupDestinations, ReceivedNpdu, TransportPort};
use bacnet_types::data_link::DataLink;
use bacnet_types::error::Error;
use tokio::sync::mpsc;

#[cfg(test)]
mod tests;

/// How often a start looks for a free port before it gives up.
const PORTS_TRIED: u8 = 5;

/// A transport that sends no broadcast: the send succeeds, and nothing leaves.
///
/// A server would send one in answer to some requests, and on another address than loopback that reaches every
/// machine around this one.
pub struct Quiet<T>(pub T);

/// Starts `start` on a link at `address` and a free port of it.
///
/// The stack binds an address itself only at a port that it is given. So the port is found first and let go of, and
/// when another program takes it in between, the start tries another one.
///
/// # Errors
///
/// `start` failed for another reason, or every port that was tried was taken.
pub async fn on_a_free_port<S, E: Into<Error>>(
    address: Ipv4Addr,
    mut start: impl AsyncFnMut(Quiet<BipTransport>) -> Result<S, E>,
) -> Result<S, Error> {
    let mut tried = 0;
    loop {
        let free = UdpSocket::bind((address, 0)).and_then(|probe| probe.local_addr());
        let port = free.map_err(Error::Transport)?.port();
        tried += 1;
        match start(link_at(address, port)).await.map_err(Into::into) {
            Err(Error::Transport(error))
                if error.kind() == ErrorKind::AddrInUse && tried < PORTS_TRIED => {}
            started => return started,
        }
    }
}

/// A link at `address` and `port`, which has not started.
fn link_at(address: Ipv4Addr, port: u16) -> Quiet<BipTransport> {
    // The stack wants to know where broadcasts come from, and lets only a loopback address name itself.
    let broadcast = if address.is_loopback() {
        address
    } else {
        Ipv4Addr::BROADCAST
    };
    let mut transport = BipTransport::new(address, port, broadcast);
    // Binds the address itself, and not every address of the machine.
    transport.set_share_port_by_address(true);
    Quiet(transport)
}

/// Every method but the broadcast answers for the wrapped transport. Left out is what a router or a Network Port
/// object would ask, since a device of the load has neither, and so is the question for the network's own number,
/// which is a broadcast.
impl<T: TransportPort> TransportPort for Quiet<T> {
    async fn start(&mut self) -> Result<mpsc::Receiver<ReceivedNpdu>, Error> {
        self.0.start().await
    }

    async fn stop(&self) -> Result<(), Error> {
        self.0.stop().await
    }

    fn abort(&self) {
        self.0.abort();
    }

    fn closed_on_purpose(&self) -> bool {
        self.0.closed_on_purpose()
    }

    async fn send_unicast(&self, npdu: &[u8], mac: &[u8]) -> Result<(), Error> {
        self.0.send_unicast(npdu, mac).await
    }

    async fn send_broadcast(&self, _npdu: &[u8]) -> Result<(), Error> {
        Ok(())
    }

    fn data_link(&self) -> Option<DataLink> {
        self.0.data_link()
    }

    fn bip_transport(&self) -> Option<&BipTransport> {
        self.0.bip_transport()
    }

    fn local_mac(&self) -> &[u8] {
        self.0.local_mac()
    }

    fn local_receive_apdu_capacity(&self) -> u16 {
        self.0.local_receive_apdu_capacity()
    }

    fn egress_apdu_limit(&self) -> u16 {
        self.0.egress_apdu_limit()
    }

    fn is_broadcast_mac(&self, mac: &[u8]) -> bool {
        self.0.is_broadcast_mac(mac)
    }

    fn is_group_destination(&self, mac: &[u8]) -> bool {
        self.0.is_group_destination(mac)
    }

    fn group_destinations(&self) -> GroupDestinations {
        self.0.group_destinations()
    }
}
