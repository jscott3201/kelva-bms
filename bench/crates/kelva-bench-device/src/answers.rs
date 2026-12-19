//! What the script makes the device answer in place of the truth.

use std::collections::BTreeMap;
use std::time::Duration;

use bacnet_encoding::apdu::{Apdu, ComplexAck, RejectPdu, decode_apdu, encode_apdu};
use bacnet_encoding::npdu::{Npdu, decode_npdu, encode_npdu};
use bacnet_encoding::primitives::encode_property_value;
use bacnet_encoding::tags::{encode_closing_tag, encode_opening_tag};
use bacnet_services::rpm::{ReadAccessResult, ReadPropertyMultipleACK, ReadResultElement};
use bacnet_types::enums::{
    ConfirmedServiceChoice, ErrorClass, ErrorCode, PropertyIdentifier, RejectReason,
};
use bacnet_types::error::Error;
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use bytes::{Bytes, BytesMut};

/// What the device answers for one property in place of what it holds, as a faulty device does or
/// one that means harm.
#[derive(Clone, Debug, PartialEq)]
pub enum Instead {
    /// This value. It may be of a type or a content that the point cannot hold: NaN, an overlong
    /// text, an enumeration where a number belongs.
    Value(PropertyValue),
    /// These octets in the place of the encoded value.
    Octets(Vec<u8>),
    /// This error.
    Error(ErrorClass, ErrorCode),
    /// Nothing at all: the answer passes over the property.
    Nothing,
    /// The true result, in the name of an object that nobody asked about.
    OfAnotherObject(ObjectIdentifier),
}

/// Everything the script changed about the device's answers.
#[derive(Clone, Debug, Default)]
pub(crate) struct Answers {
    /// How long the device takes before it looks at a request.
    pub(crate) delay: Duration,
    /// The device does not know ReadPropertyMultiple.
    pub(crate) refuses_multiple: bool,
    pub(crate) instead: BTreeMap<(ObjectIdentifier, PropertyIdentifier), Instead>,
}

impl Answers {
    /// The frame that goes out in place of `npdu`, or `None` when it goes out as it is: the script
    /// changes nothing in it, or it is no answer to a ReadPropertyMultiple.
    ///
    /// # Errors
    ///
    /// The stack's, when a [`Instead::Value`] cannot be encoded.
    pub(crate) fn in_place_of(&self, npdu: &[u8]) -> Result<Option<Vec<u8>>, Error> {
        if self.instead.is_empty() && !self.refuses_multiple {
            return Ok(None);
        }
        let Some((frame, answer)) = read_property_multiple_answer(npdu) else {
            return Ok(None);
        };
        let apdu = if self.refuses_multiple {
            Apdu::Reject(RejectPdu {
                invoke_id: answer.invoke_id,
                reject_reason: RejectReason::UNRECOGNIZED_SERVICE,
            })
        } else {
            let results = ReadPropertyMultipleACK::decode(&answer.service_ack)?;
            let service_ack = self.encode(&results.list_of_read_access_results)?;
            Apdu::ComplexAck(ComplexAck {
                service_ack,
                ..answer
            })
        };
        let (mut payload, mut encoded) = (BytesMut::new(), BytesMut::new());
        encode_apdu(&mut payload, &apdu)?;
        let payload = payload.freeze();
        encode_npdu(&mut encoded, &Npdu { payload, ..frame })?;
        Ok(Some(encoded.to_vec()))
    }

    /// Encodes the results with the script's changes. The stack's own encoder refuses some of what
    /// a script sends, so this one puts the parts together.
    fn encode(&self, results: &[ReadAccessResult]) -> Result<Bytes, Error> {
        let mut buf = BytesMut::new();
        let mut of_others = Vec::new();
        for result in results {
            let object = result.object_identifier;
            ReadAccessResult::encode_header(&mut buf, &object);
            for element in &result.list_of_results {
                match self.instead.get(&(object, element.property_identifier)) {
                    None => encode_element(&mut buf, element),
                    Some(Instead::Value(value)) => {
                        let mut octets = BytesMut::new();
                        encode_property_value(&mut octets, value)?;
                        encode_value(&mut buf, element, &octets);
                    }
                    Some(Instead::Octets(octets)) => encode_value(&mut buf, element, octets),
                    Some(Instead::Error(class, code)) => {
                        encode_reference(&mut buf, element);
                        ReadResultElement::encode_error(&mut buf, *class, *code);
                    }
                    Some(Instead::Nothing) => {}
                    Some(Instead::OfAnotherObject(other)) => of_others.push((other, element)),
                }
            }
            ReadAccessResult::encode_footer(&mut buf);
        }
        for (other, element) in of_others {
            ReadAccessResult::encode_header(&mut buf, other);
            encode_element(&mut buf, element);
            ReadAccessResult::encode_footer(&mut buf);
        }
        Ok(buf.freeze())
    }
}

/// The frame and its whole answer to a ReadPropertyMultiple, if it holds one.
fn read_property_multiple_answer(npdu: &[u8]) -> Option<(Npdu, ComplexAck)> {
    let frame = decode_npdu(Bytes::copy_from_slice(npdu)).ok()?;
    if frame.is_network_message() {
        return None;
    }
    match decode_apdu(frame.payload.clone()).ok()? {
        Apdu::ComplexAck(answer)
            if !answer.segmented
                && answer.service_choice == ConfirmedServiceChoice::READ_PROPERTY_MULTIPLE =>
        {
            Some((frame, answer))
        }
        _ => None,
    }
}

fn encode_reference(buf: &mut BytesMut, element: &ReadResultElement) {
    let index = element.property_array_index;
    ReadResultElement::encode_reference(buf, element.property_identifier, index);
}

fn encode_value(buf: &mut BytesMut, element: &ReadResultElement, octets: &[u8]) {
    encode_reference(buf, element);
    encode_opening_tag(buf, 4);
    buf.extend_from_slice(octets);
    encode_closing_tag(buf, 4);
}

fn encode_element(buf: &mut BytesMut, element: &ReadResultElement) {
    if let Some(octets) = &element.property_value {
        encode_value(buf, element, octets);
    } else if let Some((class, code)) = element.error {
        encode_reference(buf, element);
        ReadResultElement::encode_error(buf, class, code);
    }
}
