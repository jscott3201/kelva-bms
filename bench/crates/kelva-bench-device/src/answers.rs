//! What the script makes the device answer in place of the truth.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use bacnet_encoding::apdu::{
    AbortPdu, Apdu, ComplexAck, ErrorPdu, RejectPdu, decode_apdu, encode_apdu,
};
use bacnet_encoding::npdu::{Npdu, decode_npdu, encode_npdu};
use bacnet_encoding::primitives::encode_property_value;
use bacnet_encoding::tags::{encode_closing_tag, encode_opening_tag};
use bacnet_services::read_property::{ReadPropertyACK, ReadPropertyRequest};
use bacnet_services::rpm::{
    ReadAccessResult, ReadPropertyMultipleACK, ReadPropertyMultipleRequest, ReadResultElement,
};
use bacnet_types::enums::{
    AbortReason, ConfirmedServiceChoice, ErrorClass, ErrorCode, PropertyIdentifier, RejectReason,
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

/// What is wrong with an answer in segments, so that nobody can put it together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flaw {
    /// The first segment has the number of the second.
    FirstNumber,
    /// After the first segment an error comes in the place of the next.
    ErrorInside,
}

/// Everything the script changed about the device's answers.
#[derive(Clone, Debug, Default)]
pub(crate) struct Answers {
    /// How long the device takes before it looks at a request.
    pub(crate) delay: Duration,
    /// The device does not know ReadPropertyMultiple.
    pub(crate) refuses_multiple: bool,
    /// How many properties one answer can hold.
    pub(crate) most_properties: Option<usize>,
    /// The list of its objects is too long for one answer.
    pub(crate) withholds_whole_list: bool,
    pub(crate) instead: BTreeMap<(ObjectIdentifier, PropertyIdentifier), Instead>,
    /// A read that names one of these gets no answer.
    pub(crate) ignored: BTreeSet<ObjectIdentifier>,
    /// A read that names more objects than this gets no answer.
    pub(crate) most_objects: Option<usize>,
    /// How an answer to a ReadPropertyMultiple is divided.
    pub(crate) segments: Option<Segments>,
    /// How the whole list of its objects is divided, as the answer to a ReadProperty.
    pub(crate) list_segments: Option<Segments>,
}

/// An answer in pieces.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Segments {
    pub(crate) count: u8,
    /// The time between one piece and the next.
    pub(crate) pause: Duration,
    pub(crate) flaw: Option<Flaw>,
}

/// The frames that go out for one answer.
pub(crate) struct Pieces {
    pub(crate) frames: Vec<Vec<u8>>,
    /// The time between one frame and the next.
    pub(crate) pause: Duration,
}

impl Answers {
    /// The frame that goes out in place of `npdu`, or `None` when it goes out as it is: the script
    /// changes nothing in it, or it is no answer to a ReadPropertyMultiple nor the whole list of objects.
    ///
    /// # Errors
    ///
    /// The stack's, when a [`Instead::Value`] cannot be encoded.
    pub(crate) fn in_place_of(&self, npdu: &[u8]) -> Result<Option<Vec<u8>>, Error> {
        if self.withholds_whole_list
            && let Some((frame, answer)) = whole_list_in(npdu)
        {
            return encoded(&frame, &too_long(answer.invoke_id)).map(Some);
        }
        let is_true = self.most_properties.is_none() && self.instead.is_empty();
        if is_true && !self.refuses_multiple {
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
            let results = results.list_of_read_access_results;
            let properties = results.iter().map(|one| one.list_of_results.len()).sum();
            if self
                .most_properties
                .is_some_and(|most: usize| most < properties)
            {
                return encoded(&frame, &too_long(answer.invoke_id)).map(Some);
            }
            let service_ack = self.encode(&results)?;
            Apdu::ComplexAck(ComplexAck {
                service_ack,
                ..answer
            })
        };
        encoded(&frame, &apdu).map(Some)
    }

    /// Whether the device loses this frame from the node as if it had never come.
    pub(crate) fn loses(&self, npdu: &[u8]) -> bool {
        let sends_pieces = self.segments.is_some() || self.list_segments.is_some();
        if self.ignored.is_empty() && self.most_objects.is_none() && !sends_pieces {
            return false;
        }
        match apdu_in(npdu) {
            Some((_, Apdu::ConfirmedRequest(request))) => {
                let objects = objects_in(request.service_choice, &request.service_request);
                self.most_objects.is_some_and(|most| objects.len() > most)
                    || !self.ignored.is_disjoint(&objects)
            }
            // The server behind the link does not know that its answers go out in pieces.
            Some((_, Apdu::SegmentAck(_))) => sends_pieces,
            _ => false,
        }
    }

    /// The pieces that go out in place of `npdu`, or `None` when it goes out whole.
    ///
    /// # Errors
    ///
    /// The stack's, when a piece cannot be encoded.
    pub(crate) fn pieces_of(&self, npdu: &[u8]) -> Result<Option<Pieces>, Error> {
        let divided = |segments: Option<Segments>,
                       answer: fn(&[u8]) -> Option<(Npdu, ComplexAck)>| {
            segments.and_then(|segments| Some((segments, answer(npdu)?)))
        };
        let Some((Segments { count, pause, flaw }, (frame, answer))) =
            divided(self.segments, read_property_multiple_answer)
                .or_else(|| divided(self.list_segments, whole_list_in))
        else {
            return Ok(None);
        };
        let whole = answer.service_ack.clone();
        let length = whole.len().div_ceil(usize::from(count)).max(1);
        let last = whole.chunks(length).count() - 1;
        let frames = whole.chunks(length).enumerate().map(|(number, octets)| {
            if flaw == Some(Flaw::ErrorInside) && number == 1 {
                return encoded(&frame, &broken_off(&answer));
            }
            let skipped = usize::from(flaw == Some(Flaw::FirstNumber) && number == 0);
            let piece = Apdu::ComplexAck(ComplexAck {
                segmented: true,
                more_follows: number < last,
                sequence_number: u8::try_from(number + skipped).ok(),
                proposed_window_size: Some(1),
                service_ack: Bytes::copy_from_slice(octets),
                ..answer.clone()
            });
            encoded(&frame, &piece)
        });
        let frames = frames.collect::<Result<_, _>>()?;
        Ok(Some(Pieces { frames, pause }))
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

/// An error in the middle of `answer`.
fn broken_off(answer: &ComplexAck) -> Apdu {
    Apdu::Error(ErrorPdu {
        invoke_id: answer.invoke_id,
        service_choice: answer.service_choice,
        error_class: ErrorClass::DEVICE,
        error_code: ErrorCode::OPERATIONAL_PROBLEM,
        error_data: Bytes::new(),
    })
}

/// What a device says when its answer does not fit into one message.
const fn too_long(invoke_id: u8) -> Apdu {
    Apdu::Abort(AbortPdu {
        sent_by_server: true,
        invoke_id,
        abort_reason: AbortReason::SEGMENTATION_NOT_SUPPORTED,
    })
}

/// `apdu` in the place of what `frame` holds.
fn encoded(frame: &Npdu, apdu: &Apdu) -> Result<Vec<u8>, Error> {
    let (mut payload, mut encoded) = (BytesMut::new(), BytesMut::new());
    encode_apdu(&mut payload, apdu)?;
    let payload = payload.freeze();
    let frame = frame.clone();
    encode_npdu(&mut encoded, &Npdu { payload, ..frame })?;
    Ok(encoded.to_vec())
}

/// The frame and what it holds for the application, if it is for that.
fn apdu_in(npdu: &[u8]) -> Option<(Npdu, Apdu)> {
    let frame = decode_npdu(Bytes::copy_from_slice(npdu)).ok()?;
    if frame.is_network_message() {
        return None;
    }
    let apdu = decode_apdu(frame.payload.clone()).ok()?;
    Some((frame, apdu))
}

/// The objects that a request to read names. Any other request names none here.
fn objects_in(service: ConfirmedServiceChoice, request: &[u8]) -> BTreeSet<ObjectIdentifier> {
    match service {
        ConfirmedServiceChoice::READ_PROPERTY => ReadPropertyRequest::decode(request)
            .map(|read| BTreeSet::from([read.object_identifier]))
            .unwrap_or_default(),
        ConfirmedServiceChoice::READ_PROPERTY_MULTIPLE => {
            let Ok(read) = ReadPropertyMultipleRequest::decode(request) else {
                return BTreeSet::new();
            };
            let wanted = read.list_of_read_access_specs.iter();
            wanted.map(|one| one.object_identifier).collect()
        }
        _ => BTreeSet::new(),
    }
}

/// The frame and its whole answer to a ReadProperty, if that is the whole list of objects.
fn whole_list_in(npdu: &[u8]) -> Option<(Npdu, ComplexAck)> {
    let (frame, apdu) = apdu_in(npdu)?;
    let Apdu::ComplexAck(answer) = apdu else {
        return None;
    };
    if answer.segmented || answer.service_choice != ConfirmedServiceChoice::READ_PROPERTY {
        return None;
    }
    let read = ReadPropertyACK::decode(&answer.service_ack).ok()?;
    let is_whole_list = read.property_identifier == PropertyIdentifier::OBJECT_LIST
        && read.property_array_index.is_none();
    is_whole_list.then_some((frame, answer))
}

/// The frame and its whole answer to a ReadPropertyMultiple, if it holds one.
fn read_property_multiple_answer(npdu: &[u8]) -> Option<(Npdu, ComplexAck)> {
    let (frame, apdu) = apdu_in(npdu)?;
    match apdu {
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
