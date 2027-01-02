//! The last look at what goes out.
//!
//! Between the decision to write and the moment at which the request leaves, the stack may hold it back
//! behind another one, and anything may happen meanwhile: that other request may find that the device was
//! exchanged, or the time for the write may run out. So the decision is made again here, where the frame
//! is handed to the link. And here it is known for certain whether one was, and whether the link took it.
//!
//! The gate does not compare where the frame goes. It does not need to: the link has one device, and the
//! handle through which every order goes is made from the configured address and never follows what a station
//! announces of itself. Who answers at that address is what the question of the order is about.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use bacnet_encoding::apdu::{Apdu, decode_apdu};
use bacnet_encoding::npdu::decode_npdu;
use bacnet_npdu::NetworkMessageType;
use bacnet_services::write_property::WritePropertyRequest;
use bacnet_types::enums::{ConfirmedServiceChoice, UnconfirmedServiceChoice};
use bacnet_types::error::Error;
use bytes::Bytes;

use crate::contract::NotSent;

/// Lets a frame out only if it can change nothing on a device, or if an order has opened the gate for it.
///
/// **One opening lets out one frame, and only the one that the order is for**: this value, for this place, at
/// this level. Any other that could change something is stopped, whoever sends it. So no write goes out
/// twice, none goes out without an order, and none is another than was ordered.
#[derive(Default)]
pub(super) struct Gate {
    state: Mutex<State>,
    /// Whether the frame of the last opening was handed to the link. It can be read without the lock.
    handed: AtomicBool,
}

/// The last question before a frame goes out, or why it may not.
pub(super) type Question = Box<dyn FnOnce() -> Result<(), NotSent> + Send>;

#[derive(Default)]
enum State {
    #[default]
    Closed,
    Open(WritePropertyRequest, Question),
    /// The link was asked to send the one frame. It has not said yet that it did.
    Handed,
    /// The link took it.
    Taken,
    /// The frame came, and the answer to the last question was no.
    Stopped(NotSent),
}

/// What became of one opening of the gate.
#[derive(Debug, PartialEq)]
pub(super) enum Passage {
    /// The frame did not come.
    Unused,
    /// It was handed to the link, which took it or did not say so.
    Handed { taken: bool },
    /// It came and was stopped, for this reason.
    Stopped(NotSent),
}

/// What a frame is that may go out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Frame {
    /// It can change nothing.
    Reads,
    /// It is the one that the gate was opened for.
    Writes,
}

/// The gate while it is open for one order. It closes when this is dropped, however that comes about.
pub(super) struct Opening<'a>(&'a Gate);

impl Opening<'_> {
    /// Closes the gate, and tells what became of the opening.
    pub(super) fn close(self) -> Passage {
        self.0.close()
    }
}

impl Drop for Opening<'_> {
    fn drop(&mut self) {
        self.0.close();
    }
}

impl Gate {
    /// Lets `request` out once, if `question` still allows it when it comes.
    pub(super) fn open(&self, request: WritePropertyRequest, question: Question) -> Opening<'_> {
        let mut state = self.state();
        // Not when the gate closes: whoever asks later still has to hear that the frame may be out.
        self.handed.store(false, Ordering::Release);
        *state = State::Open(request, question);
        drop(state);
        Opening(self)
    }

    /// Closes the gate. Nothing that can change anything goes out from now on.
    fn close(&self) -> Passage {
        match std::mem::take(&mut *self.state()) {
            State::Closed | State::Open(..) => Passage::Unused,
            State::Handed => Passage::Handed { taken: false },
            State::Taken => Passage::Handed { taken: true },
            State::Stopped(why) => Passage::Stopped(why),
        }
    }

    /// Looks at a frame that is about to be handed to the link.
    ///
    /// # Errors
    ///
    /// When it may not go out.
    pub(super) fn pass(&self, npdu: &[u8]) -> Result<Frame, Error> {
        let frame = Seen::of(npdu);
        if matches!(frame, Seen::Harmless) {
            return Ok(Frame::Reads);
        }
        let mut state = self.state();
        *state = match std::mem::take(&mut *state) {
            State::Open(request, question) if frame == Seen::Write(request.clone()) => {
                match question() {
                    Ok(()) => {
                        *state = State::Handed;
                        self.handed.store(true, Ordering::Release);
                        return Ok(Frame::Writes);
                    }
                    Err(why) => State::Stopped(why),
                }
            }
            other => other,
        };
        Err(Error::Transport(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "no order allows this request",
        )))
    }

    /// Whether the frame that the gate was opened for last was handed to the link, so that it may be on its way
    /// whatever the link said. This waits for nothing.
    pub(super) fn has_handed(&self) -> bool {
        self.handed.load(Ordering::Acquire)
    }

    /// The link took the frame that the gate was opened for.
    pub(super) fn taken(&self) {
        let mut state = self.state();
        if matches!(*state, State::Handed) {
            *state = State::Taken;
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // A question that panics leaves the gate closed.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the gate makes of a frame.
#[derive(PartialEq)]
enum Seen {
    /// One of the few that change nothing on any device.
    Harmless,
    /// A write of one property.
    Write(WritePropertyRequest),
    /// Anything else, also what cannot be read.
    Other,
}

impl Seen {
    fn of(npdu: &[u8]) -> Self {
        let Ok(frame) = decode_npdu(Bytes::copy_from_slice(npdu)) else {
            return Self::Other;
        };
        if let Some(message) = frame.message_type {
            // Others change how a router works.
            let questions = [
                NetworkMessageType::WHO_IS_ROUTER_TO_NETWORK,
                NetworkMessageType::WHAT_IS_NETWORK_NUMBER,
                NetworkMessageType::REJECT_MESSAGE_TO_NETWORK,
            ];
            return Self::harmless_if(questions.contains(&message));
        }
        match decode_apdu(frame.payload) {
            Ok(Apdu::ConfirmedRequest(request)) => match request.service_choice {
                ConfirmedServiceChoice::READ_PROPERTY
                | ConfirmedServiceChoice::READ_PROPERTY_MULTIPLE => Self::Harmless,
                ConfirmedServiceChoice::WRITE_PROPERTY => {
                    let write = WritePropertyRequest::decode(&request.service_request);
                    write.map_or(Self::Other, Self::Write)
                }
                _ => Self::Other,
            },
            Ok(Apdu::UnconfirmedRequest(request)) => {
                Self::harmless_if(request.service_choice == UnconfirmedServiceChoice::WHO_IS)
            }
            // Parts and ends of answers that the device gives.
            Ok(_) => Self::Harmless,
            Err(_) => Self::Other,
        }
    }

    const fn harmless_if(is_harmless: bool) -> Self {
        if is_harmless {
            Self::Harmless
        } else {
            Self::Other
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use bacnet_encoding::apdu::{AbortPdu, ConfirmedRequest, UnconfirmedRequest, encode_apdu};
    use bacnet_encoding::npdu::{Npdu, encode_npdu};
    use std::sync::Arc;

    use bacnet_transport::port::TransportPort;
    use bacnet_types::enums::{AbortReason, ObjectType, PropertyIdentifier};
    use bacnet_types::primitives::ObjectIdentifier;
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

    /// A write of 21.0 to the present value of an analog value at priority 8.
    fn order() -> WritePropertyRequest {
        WritePropertyRequest {
            object_identifier: ObjectIdentifier::new(ObjectType::ANALOG_VALUE, 1).unwrap(),
            property_identifier: PropertyIdentifier::PRESENT_VALUE,
            property_array_index: None,
            property_value: vec![0x44, 0x41, 0xA8, 0x00, 0x00],
            priority: Some(8),
        }
    }

    fn frame_of(order: &WritePropertyRequest) -> Vec<u8> {
        let mut request = BytesMut::new();
        order.encode(&mut request).unwrap();
        let mut sent = confirmed(ConfirmedServiceChoice::WRITE_PROPERTY);
        sent.extend_from_slice(&request);
        sent
    }

    #[tokio::test]
    async fn no_way_out_of_the_link_goes_around_the_gate() {
        let link = InMemoryLink::new();
        let gate = Arc::new(Gate::default());
        let mut port = Listening::new(link.node_port(), Arc::clone(&gate));
        let _received = port.start().await.unwrap();
        let write = frame_of(&order());
        let to = InMemoryLink::DEVICE_MAC;
        assert!(port.send_unicast(&write, &to).await.is_err());
        assert!(port.send_broadcast(&write).await.is_err());
        let sent = port.send_unicast_with_data_attributes(&write, &to, &[]);
        assert!(sent.await.is_err());
        let sent = port.send_broadcast_with_data_attributes(&write, &[]);
        assert!(sent.await.is_err());
        assert!(link.sent_by_node().is_empty());

        let opening = gate.open(order(), Box::new(|| Ok(())));
        assert!(port.send_unicast(&write, &to).await.is_ok());
        assert_eq!(opening.close(), Passage::Handed { taken: true });
        assert_eq!(link.sent_by_node(), std::slice::from_ref(&write));

        // The link fails while it is asked.
        link.cut_off_node();
        let opening = gate.open(order(), Box::new(|| Ok(())));
        assert!(!gate.has_handed());
        assert!(port.send_unicast(&write, &to).await.is_err());
        assert!(gate.has_handed());
        assert_eq!(opening.close(), Passage::Handed { taken: false });
    }

    #[test]
    fn one_opening_lets_out_one_write_and_tells_whether_it_did() {
        let write = frame_of(&order());
        let read = confirmed(ConfirmedServiceChoice::READ_PROPERTY);
        let gate = Gate::default();
        let opening = gate.open(order(), Box::new(|| Ok(())));
        assert_eq!(gate.pass(&read).unwrap(), Frame::Reads);
        assert_eq!(gate.pass(&write).unwrap(), Frame::Writes);
        assert!(gate.pass(&write).is_err());
        assert_eq!(gate.pass(&read).unwrap(), Frame::Reads);
        assert_eq!(opening.close(), Passage::Handed { taken: false });
        assert!(gate.pass(&write).is_err());
        // Whoever asks after the gate closed still hears it, until the gate opens for the next.
        assert!(gate.has_handed());

        let opening = gate.open(order(), Box::new(|| Ok(())));
        assert!(!gate.has_handed());
        assert_eq!(opening.close(), Passage::Unused);
        assert!(gate.pass(&write).is_err());

        let opening = gate.open(order(), Box::new(|| Err(NotSent::TooLate)));
        assert!(gate.pass(&read).is_ok());
        assert!(gate.pass(&write).is_err());
        assert!(gate.pass(&write).is_err());
        assert!(!gate.has_handed());
        assert_eq!(opening.close(), Passage::Stopped(NotSent::TooLate));
    }

    #[test]
    fn the_gate_is_open_for_the_request_that_was_ordered_and_for_no_other() {
        let gate = Gate::default();
        let opening = gate.open(order(), Box::new(|| Ok(())));
        let others: [&dyn Fn(&mut WritePropertyRequest); 6] = [
            &|one| one.priority = Some(1),
            &|one| one.priority = None,
            &|one| one.property_value = vec![0],
            &|one| one.property_array_index = Some(1),
            &|one| one.property_identifier = PropertyIdentifier::RELINQUISH_DEFAULT,
            &|one| {
                let other = ObjectIdentifier::new(ObjectType::ANALOG_VALUE, 2);
                one.object_identifier = other.unwrap();
            },
        ];
        for change in others {
            let mut other = order();
            change(&mut other);
            assert!(gate.pass(&frame_of(&other)).is_err(), "{other:?}");
        }
        let unreadable = confirmed(ConfirmedServiceChoice::WRITE_PROPERTY);
        assert!(gate.pass(&unreadable).is_err());
        // None of them used it up.
        assert!(gate.pass(&frame_of(&order())).is_ok());
        assert_eq!(opening.close(), Passage::Handed { taken: false });
    }

    #[test]
    fn a_gate_closes_also_when_the_order_ends_in_a_panic() {
        let gate = Gate::default();
        let order_fails = std::panic::AssertUnwindSafe(|| {
            let _opening = gate.open(order(), Box::new(|| Ok(())));
            panic!("a defect");
        });
        assert!(std::panic::catch_unwind(order_fails).is_err());
        assert!(gate.pass(&frame_of(&order())).is_err());
    }
}
