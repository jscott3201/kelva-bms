//! The last look at what goes out.
//!
//! Between the decision to write and the moment at which the request leaves, the stack may hold it back
//! behind another one, and anything may happen meanwhile: that other request may find that the device was
//! exchanged, or the time for the write may run out. So the decision is made again here, where the frame
//! is handed to the link. And here it is known for certain whether one was.

use std::io;
use std::sync::{Mutex, MutexGuard, PoisonError};

use bacnet_encoding::apdu::{Apdu, decode_apdu};
use bacnet_encoding::npdu::decode_npdu;
use bacnet_npdu::NetworkMessageType;
use bacnet_types::enums::{ConfirmedServiceChoice, UnconfirmedServiceChoice};
use bacnet_types::error::Error;
use bytes::Bytes;

use crate::contract::NotSent;

/// Lets a frame out only if it can change nothing on a device, or if an order has opened the gate for it.
///
/// **One opening lets out one frame.** The next one that could change something is stopped, whoever sends
/// it, so no write goes out twice and none goes out without an order.
#[derive(Default)]
pub(super) struct Gate(Mutex<State>);

/// The last question before a frame goes out, or why it may not.
pub(super) type Question = Box<dyn FnOnce() -> Result<(), NotSent> + Send>;

#[derive(Default)]
enum State {
    #[default]
    Closed,
    Open(Question),
    /// The one frame went out, or the link was at least asked to send it.
    Passed,
    /// A frame came, and the answer to the last question was no.
    Stopped(NotSent),
}

/// What became of one opening of the gate.
#[derive(Debug, PartialEq)]
pub(super) enum Passage {
    /// No frame came.
    Unused,
    /// One frame was handed to the link.
    Passed,
    /// One came and was stopped, for this reason.
    Stopped(NotSent),
}

impl Gate {
    /// Lets one frame out that can change something, if `question` still allows it when the frame comes.
    pub(super) fn open(&self, question: Question) {
        *self.state() = State::Open(question);
    }

    /// Closes the gate. Nothing that can change anything goes out from now on.
    pub(super) fn close(&self) -> Passage {
        match std::mem::take(&mut *self.state()) {
            State::Closed | State::Open(_) => Passage::Unused,
            State::Passed => Passage::Passed,
            State::Stopped(why) => Passage::Stopped(why),
        }
    }

    /// Looks at a frame that is about to be handed to the link.
    ///
    /// # Errors
    ///
    /// When it may not go out.
    pub(super) fn pass(&self, npdu: &[u8]) -> Result<(), Error> {
        if changes_nothing(npdu) {
            return Ok(());
        }
        let mut state = self.state();
        *state = match std::mem::take(&mut *state) {
            State::Open(question) => match question() {
                Ok(()) => {
                    *state = State::Passed;
                    return Ok(());
                }
                Err(why) => State::Stopped(why),
            },
            other => other,
        };
        Err(Error::Transport(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "no order allows this request",
        )))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // A question that panics leaves the gate closed.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether `npdu` is one of the few frames that change nothing on any device. One that cannot be read is
/// not.
fn changes_nothing(npdu: &[u8]) -> bool {
    let Ok(frame) = decode_npdu(Bytes::copy_from_slice(npdu)) else {
        return false;
    };
    if let Some(message) = frame.message_type {
        // Others change how a router works.
        return [
            NetworkMessageType::WHO_IS_ROUTER_TO_NETWORK,
            NetworkMessageType::WHAT_IS_NETWORK_NUMBER,
            NetworkMessageType::REJECT_MESSAGE_TO_NETWORK,
        ]
        .contains(&message);
    }
    match decode_apdu(frame.payload) {
        Ok(Apdu::ConfirmedRequest(request)) => [
            ConfirmedServiceChoice::READ_PROPERTY,
            ConfirmedServiceChoice::READ_PROPERTY_MULTIPLE,
        ]
        .contains(&request.service_choice),
        Ok(Apdu::UnconfirmedRequest(request)) => {
            request.service_choice == UnconfirmedServiceChoice::WHO_IS
        }
        // Parts and ends of answers that the device gives.
        Ok(_) => true,
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use bacnet_encoding::apdu::{AbortPdu, ConfirmedRequest, UnconfirmedRequest, encode_apdu};
    use bacnet_encoding::npdu::{Npdu, encode_npdu};
    use std::sync::Arc;

    use bacnet_transport::port::TransportPort;
    use bacnet_types::enums::AbortReason;
    use bytes::BytesMut;
    use kelva_bench_device::InMemoryLink;

    use super::*;
    use crate::bacnet::listening::Listening;

    fn frame(apdu: &Apdu) -> Vec<u8> {
        let (mut payload, mut frame) = (BytesMut::new(), BytesMut::new());
        encode_apdu(&mut payload, apdu).unwrap();
        let payload = payload.freeze();
        let npdu = Npdu {
            payload,
            ..Npdu::default()
        };
        encode_npdu(&mut frame, &npdu).unwrap();
        frame.to_vec()
    }

    fn confirmed(service_choice: ConfirmedServiceChoice) -> Vec<u8> {
        frame(&Apdu::ConfirmedRequest(ConfirmedRequest {
            segmented: false,
            more_follows: false,
            segmented_response_accepted: true,
            max_segments: None,
            max_apdu_length: 1476,
            invoke_id: 1,
            sequence_number: None,
            proposed_window_size: None,
            service_choice,
            service_request: Bytes::new(),
        }))
    }

    fn unconfirmed(service_choice: UnconfirmedServiceChoice) -> Vec<u8> {
        frame(&Apdu::UnconfirmedRequest(UnconfirmedRequest {
            service_choice,
            service_request: Bytes::new(),
        }))
    }

    #[test]
    fn only_reads_and_who_is_pass_a_closed_gate() {
        let gate = Gate::default();
        let aborted = frame(&Apdu::Abort(AbortPdu {
            sent_by_server: false,
            invoke_id: 1,
            abort_reason: AbortReason::OTHER,
        }));
        for harmless in [
            confirmed(ConfirmedServiceChoice::READ_PROPERTY),
            confirmed(ConfirmedServiceChoice::READ_PROPERTY_MULTIPLE),
            unconfirmed(UnconfirmedServiceChoice::WHO_IS),
            aborted,
        ] {
            assert!(gate.pass(&harmless).is_ok());
        }
        for service in 0..=u8::MAX {
            let service = ConfirmedServiceChoice::from_raw(service);
            let reads = [
                ConfirmedServiceChoice::READ_PROPERTY,
                ConfirmedServiceChoice::READ_PROPERTY_MULTIPLE,
            ];
            let passes = gate.pass(&confirmed(service)).is_ok();
            assert_eq!(passes, reads.contains(&service), "{service}");
        }
        for service in 0..=u8::MAX {
            let service = UnconfirmedServiceChoice::from_raw(service);
            let passes = gate.pass(&unconfirmed(service)).is_ok();
            let who_is = service == UnconfirmedServiceChoice::WHO_IS;
            assert_eq!(passes, who_is, "{service}");
        }
        for message in 0..=u8::MAX {
            let message = NetworkMessageType::from_raw(message);
            let npdu = Npdu {
                message_type: Some(message),
                vendor_id: message.is_proprietary().then_some(999),
                ..Npdu::default()
            };
            let mut frame = BytesMut::new();
            encode_npdu(&mut frame, &npdu).unwrap();
            let questions = [
                NetworkMessageType::WHO_IS_ROUTER_TO_NETWORK,
                NetworkMessageType::WHAT_IS_NETWORK_NUMBER,
                NetworkMessageType::REJECT_MESSAGE_TO_NETWORK,
            ];
            let passes = gate.pass(&frame).is_ok();
            assert_eq!(passes, questions.contains(&message), "{message}");
        }
        for unreadable in [&[][..], &[1], &[0xFF; 8], &[1, 0]] {
            assert!(gate.pass(unreadable).is_err(), "{unreadable:?}");
        }
        assert_eq!(gate.close(), Passage::Unused);
    }

    #[tokio::test]
    async fn no_way_out_of_the_link_goes_around_the_gate() {
        let link = InMemoryLink::new();
        let gate = Arc::new(Gate::default());
        let (mut port, _ended) = Listening::new(link.node_port(), Arc::clone(&gate));
        let _received = port.start().await.unwrap();
        let write = confirmed(ConfirmedServiceChoice::WRITE_PROPERTY);
        let to = InMemoryLink::DEVICE_MAC;
        assert!(port.send_unicast(&write, &to).await.is_err());
        assert!(port.send_broadcast(&write).await.is_err());
        let sent = port.send_unicast_with_data_attributes(&write, &to, &[]);
        assert!(sent.await.is_err());
        let sent = port.send_broadcast_with_data_attributes(&write, &[]);
        assert!(sent.await.is_err());
        assert!(link.sent_by_node().is_empty());

        gate.open(Box::new(|| Ok(())));
        assert!(port.send_unicast(&write, &to).await.is_ok());
        assert_eq!(link.sent_by_node(), [write]);
    }

    #[test]
    fn one_opening_lets_out_one_write_and_tells_whether_it_did() {
        let write = confirmed(ConfirmedServiceChoice::WRITE_PROPERTY);
        let read = confirmed(ConfirmedServiceChoice::READ_PROPERTY);
        let gate = Gate::default();
        gate.open(Box::new(|| Ok(())));
        assert!(gate.pass(&read).is_ok());
        assert!(gate.pass(&write).is_ok());
        assert!(gate.pass(&write).is_err());
        assert!(gate.pass(&read).is_ok());
        assert_eq!(gate.close(), Passage::Passed);
        assert!(gate.pass(&write).is_err());

        gate.open(Box::new(|| Ok(())));
        assert_eq!(gate.close(), Passage::Unused);
        assert!(gate.pass(&write).is_err());

        gate.open(Box::new(|| Err(NotSent::TooLate)));
        assert!(gate.pass(&read).is_ok());
        assert!(gate.pass(&write).is_err());
        assert!(gate.pass(&write).is_err());
        assert_eq!(gate.close(), Passage::Stopped(NotSent::TooLate));
    }
}
