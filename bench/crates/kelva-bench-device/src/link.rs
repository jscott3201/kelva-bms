//! The device's connection to its network, which the script can cut and mend.

use std::borrow::Cow;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bacnet_transport::any::AnyTransport;
use bacnet_transport::bip::BipTransport;
use bacnet_transport::bvll::decode_bip_mac;
use bacnet_transport::port::{DataAttribute, GroupDestinations, ReceivedNpdu, TransportPort};
use bacnet_types::data_link::DataLink;
use bacnet_types::error::Error;
use tokio::sync::{mpsc, watch};
use tokio::task::AbortHandle;
use tokio::time::sleep;

use crate::answers::{Answers, Pieces};

/// Frames that wait between the transport and the server, as many as the transports queue.
const QUEUE_FRAMES: usize = 256;

/// What the script lets through the device's link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Traffic {
    /// Every frame, both ways.
    Both,
    /// What the device receives. What it sends is lost.
    Inbound,
    /// Nothing.
    Neither,
}

/// A transport that loses the frames that the script does not let through, and changes the answers
/// that the script wants changed.
///
/// A lost frame is an ordinary loss to both ends: the send succeeds, and the frame never arrives.
/// On UDP the link also takes frames from a loopback source only, so from this machine. It is a
/// guard behind the others: the device binds 127.0.0.1 itself, and the stack drops a unicast that
/// was not sent to the device's own address. Should either of them ever let a frame from another
/// machine through, the link still drops it.
pub(crate) struct ScriptedLink {
    transport: AnyTransport,
    traffic: watch::Receiver<Traffic>,
    answers: watch::Receiver<Answers>,
    receiver: Option<AbortHandle>,
    /// Whether it was closed on purpose since it last started. The frames pass through a queue of its own,
    /// which closes before the transport has an answer to that.
    closed: AtomicBool,
}

impl ScriptedLink {
    /// Wraps `transport`, which has not started. The link carries what `traffic` holds and changes
    /// what `answers` holds, frame by frame.
    pub(crate) fn new(
        transport: impl Into<AnyTransport>,
        traffic: watch::Receiver<Traffic>,
        answers: watch::Receiver<Answers>,
    ) -> Self {
        Self {
            transport: transport.into(),
            traffic,
            answers,
            receiver: None,
            closed: AtomicBool::new(false),
        }
    }

    /// Ends its own part: nothing that the transport still receives comes through.
    fn close(&self) {
        // Whoever reads the queue asks why it closed as soon as it does.
        self.closed.store(true, Ordering::Release);
        self.receiver.iter().for_each(AbortHandle::abort);
    }

    fn loses_what_is_sent(&self) -> bool {
        *self.traffic.borrow() != Traffic::Both
    }

    /// The frames that go out for `npdu`.
    fn frames_for(&self, npdu: &[u8]) -> Result<Pieces, Error> {
        let answers = self.answers.borrow();
        let npdu = answers
            .in_place_of(npdu)?
            .map_or(Cow::Borrowed(npdu), Cow::Owned);
        let whole = |npdu: Cow<'_, [u8]>| Pieces {
            frames: vec![npdu.into_owned()],
            pause: Duration::ZERO,
        };
        let pieces = answers.pieces_of(&npdu)?;
        Ok(pieces.unwrap_or_else(|| whole(npdu)))
    }

    /// Sends what goes out for `npdu`. A device that falls silent between two pieces sends no more.
    async fn send(
        &self,
        npdu: &[u8],
        mac: &[u8],
        data_attributes: &[DataAttribute],
    ) -> Result<(), Error> {
        let Pieces { frames, pause } = self.frames_for(npdu)?;
        for (number, frame) in frames.iter().enumerate() {
            if number > 0 {
                sleep(pause).await;
            }
            if self.loses_what_is_sent() {
                return Ok(());
            }
            self.transport
                .send_unicast_with_data_attributes(frame, mac, data_attributes)
                .await?;
        }
        Ok(())
    }
}

/// Passes on what the transport receives, unless the script or its sender rules it out, until
/// either end closes. Each frame waits for as long as the script says, one after the other.
async fn receive(
    mut from_transport: mpsc::Receiver<ReceivedNpdu>,
    to_server: mpsc::Sender<ReceivedNpdu>,
    traffic: watch::Receiver<Traffic>,
    answers: watch::Receiver<Answers>,
    link: Option<DataLink>,
) {
    loop {
        let frame = tokio::select! {
            biased;
            () = to_server.closed() => return,
            frame = from_transport.recv() => frame,
        };
        let Some(frame) = frame else { return };
        let is_lost = *traffic.borrow() == Traffic::Neither || answers.borrow().loses(&frame.npdu);
        let passes = !is_lost && sent_from_this_machine(link, &frame.source_mac);
        let delay = answers.borrow().delay;
        if passes && !delay.is_zero() {
            sleep(delay).await;
        }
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
/// groups that the device has no use for: what a router asks of its ports, and what a Network Port
/// object asks of its link. It is no router and has no such object.
impl TransportPort for ScriptedLink {
    async fn start(&mut self) -> Result<mpsc::Receiver<ReceivedNpdu>, Error> {
        let from_transport = self.transport.start().await?;
        let (to_server, from_link) = mpsc::channel(QUEUE_FRAMES);
        let (traffic, answers) = (self.traffic.clone(), self.answers.clone());
        let link = self.transport.data_link();
        let task = tokio::spawn(receive(from_transport, to_server, traffic, answers, link));
        self.receiver = Some(task.abort_handle());
        self.closed.store(false, Ordering::Release);
        Ok(from_link)
    }

    async fn stop(&self) -> Result<(), Error> {
        self.close();
        self.transport.stop().await
    }

    fn abort(&self) {
        self.close();
        self.transport.abort();
    }

    fn closed_on_purpose(&self) -> bool {
        self.closed.load(Ordering::Acquire) || self.transport.closed_on_purpose()
    }

    async fn send_unicast(&self, npdu: &[u8], mac: &[u8]) -> Result<(), Error> {
        self.send(npdu, mac, &[]).await
    }

    async fn send_unicast_with_data_attributes<'a>(
        &'a self,
        npdu: &'a [u8],
        mac: &'a [u8],
        data_attributes: &'a [DataAttribute],
    ) -> Result<(), Error> {
        self.send(npdu, mac, data_attributes).await
    }

    async fn send_broadcast(&self, npdu: &[u8]) -> Result<(), Error> {
        if self.loses_what_is_sent() {
            return Ok(());
        }
        self.transport.send_broadcast(npdu).await
    }

    async fn send_broadcast_with_data_attributes<'a>(
        &'a self,
        npdu: &'a [u8],
        data_attributes: &'a [DataAttribute],
    ) -> Result<(), Error> {
        if self.loses_what_is_sent() {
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
    use bacnet_transport::loopback::LoopbackTransport;

    use super::*;

    /// The senders whose frames reach the server when one frame from each of `senders` comes in.
    async fn senders_heard(link: DataLink, senders: &[&[u8]]) -> Vec<Vec<u8>> {
        let (from_network, from_transport) = mpsc::channel(QUEUE_FRAMES);
        let (to_server, mut from_link) = mpsc::channel(QUEUE_FRAMES);
        let (_script, traffic) = watch::channel(Traffic::Both);
        let (_script, answers) = watch::channel(Answers::default());
        for sender in senders {
            let source = (*sender).into();
            let frame = ReceivedNpdu::unverified(Default::default(), source, false, vec![], None);
            assert!(from_network.send(frame).await.is_ok());
        }
        drop(from_network);
        receive(from_transport, to_server, traffic, answers, Some(link)).await;
        let mut heard = Vec::new();
        while let Some(frame) = from_link.recv().await {
            heard.push(frame.source_mac.to_vec());
        }
        heard
    }

    #[tokio::test]
    async fn a_udp_frame_from_another_machine_never_reaches_the_server() {
        let here = [127, 0, 0, 1, 0xBA, 0xC0];
        let elsewhere = [192, 168, 1, 20, 0xBA, 0xC0];
        let nowhere = [0; 6];
        let heard = senders_heard(DataLink::Bip, &[&elsewhere, &here, &nowhere]).await;
        assert_eq!(heard, [here]);
    }

    #[tokio::test]
    async fn every_frame_of_the_in_memory_link_reaches_the_server() {
        let heard = senders_heard(DataLink::Loopback, &[&[1], &[7]]).await;
        assert_eq!(heard, [[1], [7]]);
    }

    #[tokio::test]
    async fn only_a_link_that_was_stopped_says_that_it_was_closed_on_purpose() {
        for (end, on_purpose) in [("stop", true), ("abort", true), ("the other side", false)] {
            let (transport, other_side) = LoopbackTransport::pair(vec![1], vec![2]);
            let (_script, traffic) = watch::channel(Traffic::Both);
            let (_script, answers) = watch::channel(Answers::default());
            let mut link = ScriptedLink::new(transport, traffic, answers);
            let mut from_link = link.start().await.unwrap();
            assert!(!link.closed_on_purpose(), "{end}");
            match end {
                "stop" => link.stop().await.unwrap(),
                "abort" => link.abort(),
                _ => drop(other_side),
            }
            assert!(from_link.recv().await.is_none(), "{end}");
            assert_eq!(link.closed_on_purpose(), on_purpose, "{end}");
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
