//! What a device's answer says, in the contract's terms.
//!
//! The type of a value is the one the device sent, under its tag. Nothing here turns one type into
//! another that looks close: a number where a state belongs is a problem and not a state.

use bacnet_ops::format::{is_binary, is_multistate};
use bacnet_ops::{PropertyError, PropertyRef, Reading};
use bacnet_types::bitstring::status_flags_from_bacnet;
use bacnet_types::enums::{ErrorClass, ErrorCode, ObjectType, PropertyIdentifier};
use bacnet_types::error::RemoteError;
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue, StatusFlags};

use crate::contract::{
    DeviceText, DeviceUnit, Flags, PointAddress, ProtocolError, ReadProblem, Value,
};

/// Where a point is, checked: an object that can exist, and one property of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ObjectAddress(pub(super) PropertyRef);

impl ObjectAddress {
    /// The address in the stack's terms, or `None` when it names no one property of an object.
    pub(super) fn checked(address: PointAddress) -> Option<Self> {
        let PointAddress::Bacnet {
            object_type,
            instance,
            property,
            index,
        } = address;
        let object =
            ObjectIdentifier::new(ObjectType::from_raw(object_type.into()), instance).ok()?;
        let property = PropertyIdentifier::from_raw(property);
        let several = [
            PropertyIdentifier::ALL,
            PropertyIdentifier::REQUIRED,
            PropertyIdentifier::OPTIONAL,
        ];
        // An object has one name. An element of it would pass for the answer to the question which
        // device answers.
        let is_part_of_name = property == PropertyIdentifier::OBJECT_IDENTIFIER && index.is_some();
        let is_one = instance <= ObjectIdentifier::MAX_ADDRESSABLE_INSTANCE
            && property.to_raw() <= LAST_PROPERTY
            && !several.contains(&property)
            && !is_part_of_name;
        is_one.then_some(Self(PropertyRef {
            object,
            property,
            index,
        }))
    }

    fn is_present_value(self) -> bool {
        self.0.property == PropertyIdentifier::PRESENT_VALUE && self.0.index.is_none()
    }

    /// The properties to read for one sample: the value, and with a present value the flags and, for
    /// an object that names one for it, the unit. The flags and the unit speak of nothing else.
    pub(super) fn wanted(self) -> impl Iterator<Item = PropertyRef> {
        let beside = |property| PropertyRef::new(self.0.object, property);
        let flags = self
            .is_present_value()
            .then(|| beside(PropertyIdentifier::STATUS_FLAGS));
        [Some(self.0), flags, self.unit()].into_iter().flatten()
    }

    /// The property that names the unit of the value, where the standard says which one that is.
    pub(super) fn unit(self) -> Option<PropertyRef> {
        let object = self.0.object;
        let property = match object.object_type() {
            ObjectType::LOOP => PropertyIdentifier::OUTPUT_UNITS,
            other if UNIT_TYPES.contains(&other) => PropertyIdentifier::UNITS,
            _ => return None,
        };
        self.is_present_value()
            .then(|| PropertyRef::new(object, property))
    }
}

/// The largest number that a property can have.
const LAST_PROPERTY: u32 = (1 << 22) - 1;

/// The object types of the standard whose present value is in the unit that their Units names.
const UNIT_TYPES: [ObjectType; 8] = [
    ObjectType::ANALOG_INPUT,
    ObjectType::ANALOG_OUTPUT,
    ObjectType::ANALOG_VALUE,
    ObjectType::LARGE_ANALOG_VALUE,
    ObjectType::INTEGER_VALUE,
    ObjectType::POSITIVE_INTEGER_VALUE,
    ObjectType::ACCUMULATOR,
    ObjectType::PULSE_CONVERTER,
];

/// The largest whole number up to which every one has its own `f64`.
const LAST_EXACT: u64 = 1 << f64::MANTISSA_DIGITS;

/// The reading of `wanted` among `readings`, if the answer holds one.
pub(super) fn reading_of(wanted: PropertyRef, readings: &[Reading]) -> Option<&Reading> {
    readings.iter().find(|reading| {
        reading.object == wanted.object
            && reading.property == wanted.property
            && reading.index == wanted.index
    })
}

/// The value that a device gave for a point, or what is wrong with it. `reading` is `None` when the
/// answer does not mention the point.
pub(super) fn value_of(
    address: ObjectAddress,
    reading: Option<&Reading>,
    longest_text: usize,
) -> Result<Value, ReadProblem> {
    let reading = reading.ok_or(ReadProblem::LeftOut)?;
    let value = reading.value.as_ref().map_err(problem_of)?;
    let decoded = value.decode().map_err(|_| ReadProblem::Undecodable)?;
    point_value(address, decoded, longest_text)
}

/// `value` as the value of the point at this address, or that it cannot be one.
pub(super) fn point_value(
    ObjectAddress(address): ObjectAddress,
    value: PropertyValue,
    longest_text: usize,
) -> Result<Value, ReadProblem> {
    let object_type = address.object.object_type();
    let is_state = holds_state(address.property);
    let wrong = |found| Err(ReadProblem::WrongType { found });
    if is_state && is_binary(object_type) {
        return match value {
            PropertyValue::Enumerated(0) => Ok(Value::Boolean(false)),
            PropertyValue::Enumerated(1) => Ok(Value::Boolean(true)),
            PropertyValue::Enumerated(_) => wrong("a state other than active and inactive"),
            other => wrong(type_name(&other)),
        };
    }
    if is_state && is_multistate(object_type) {
        return match value {
            PropertyValue::Unsigned(state) => Ok(Value::Multistate(state)),
            other => wrong(type_name(&other)),
        };
    }
    if is_state && is_analog(object_type) {
        return match value {
            PropertyValue::Real(number) => Ok(Value::Number(number.into())),
            other => wrong(type_name(&other)),
        };
    }
    match value {
        PropertyValue::Real(number) => Ok(Value::Number(number.into())),
        PropertyValue::Double(number) => Ok(Value::Number(number)),
        PropertyValue::Signed(number) => Ok(Value::Number(number.into())),
        #[expect(
            clippy::cast_precision_loss,
            reason = "a number that loses any is refused"
        )]
        PropertyValue::Unsigned(number) if number <= LAST_EXACT => Ok(Value::Number(number as f64)),
        PropertyValue::Unsigned(_) => wrong("a whole number too large to keep exactly"),
        PropertyValue::Boolean(state) => Ok(Value::Boolean(state)),
        PropertyValue::Enumerated(state) => Ok(Value::Multistate(state.into())),
        PropertyValue::CharacterString(text) => {
            Ok(Value::Text(DeviceText::new(&text, longest_text)))
        }
        other => wrong(type_name(&other)),
    }
}

/// Whether the property of an input, output or value object has the type of its present value.
fn holds_state(property: PropertyIdentifier) -> bool {
    [
        PropertyIdentifier::PRESENT_VALUE,
        PropertyIdentifier::RELINQUISH_DEFAULT,
        PropertyIdentifier::FEEDBACK_VALUE,
    ]
    .contains(&property)
}

fn is_analog(object_type: ObjectType) -> bool {
    [
        ObjectType::ANALOG_INPUT,
        ObjectType::ANALOG_OUTPUT,
        ObjectType::ANALOG_VALUE,
    ]
    .contains(&object_type)
}

const fn type_name(value: &PropertyValue) -> &'static str {
    match value {
        PropertyValue::Null => "no value but a null",
        PropertyValue::Boolean(_) => "a boolean",
        PropertyValue::Unsigned(_) => "an unsigned whole number",
        PropertyValue::Signed(_) => "a signed whole number",
        PropertyValue::Real(_) => "a real number",
        PropertyValue::Double(_) => "a double-precision number",
        PropertyValue::OctetString(_) => "octets",
        PropertyValue::CharacterString(_) => "text",
        PropertyValue::BitString { .. } => "a bit string",
        PropertyValue::Enumerated(_) => "an enumeration",
        PropertyValue::Date(_) => "a date",
        PropertyValue::Time(_) => "a time of day",
        PropertyValue::ObjectIdentifier(_) => "the name of an object",
        PropertyValue::List(_) => "several values or none",
        _ => "a value of a type of its own",
    }
}

/// Why a property has no value, in the contract's terms. The stack's free text stays out of it.
pub(super) fn problem_of(error: &PropertyError) -> ReadProblem {
    match error {
        PropertyError::Remote(error) => {
            ReadProblem::Refused(ProtocolError::Bacnet((*error).into()))
        }
        PropertyError::NoValue => ReadProblem::LeftOut,
        _ => ReadProblem::Undecodable,
    }
}

/// The octets to keep as evidence: those of a text, and those that do not decode.
pub(super) fn raw_text_of(reading: &Reading) -> Option<&[u8]> {
    let value = reading.value.as_ref().ok()?;
    match value.decode() {
        Err(_) | Ok(PropertyValue::CharacterString(_)) => Some(&value.raw),
        Ok(_) => None,
    }
}

/// The flags that the device sent with the value: the four bits of Status_Flags, or `None` when the
/// answer holds anything else.
pub(super) fn flags_of(address: ObjectAddress, readings: &[Reading]) -> Option<Flags> {
    let wanted = PropertyRef::new(address.0.object, PropertyIdentifier::STATUS_FLAGS);
    let sent = address
        .is_present_value()
        .then(|| reading_of(wanted, readings))??;
    match sent.value.as_ref().ok()?.decode().ok()? {
        PropertyValue::BitString {
            unused_bits: 4,
            data,
        } if data.len() == 1 => {
            let flags = status_flags_from_bacnet(&data);
            Some(Flags {
                in_alarm: flags.contains(StatusFlags::IN_ALARM),
                fault: flags.contains(StatusFlags::FAULT),
                overridden: flags.contains(StatusFlags::OVERRIDDEN),
                out_of_service: flags.contains(StatusFlags::OUT_OF_SERVICE),
            })
        }
        _ => None,
    }
}

/// The unit that the device gives for `value`, or what is wrong with it. `Ok(None)` for a value that
/// is not a number and so has none. A number has one, also where the driver does not ask for it.
pub(super) fn unit_of(
    address: ObjectAddress,
    value: &Result<Value, ReadProblem>,
    readings: &[Reading],
) -> Result<Option<DeviceUnit>, ReadProblem> {
    let Some(wanted) = address.unit() else {
        let is_number = matches!(value, Ok(Value::Number(_)));
        return if is_number {
            Err(ReadProblem::NotAsked)
        } else {
            Ok(None)
        };
    };
    let sent = reading_of(wanted, readings).ok_or(ReadProblem::LeftOut)?;
    let unit = sent.value.as_ref().map_err(problem_of)?;
    match unit.decode().map_err(|_| ReadProblem::Undecodable)? {
        PropertyValue::Enumerated(unit) => Ok(Some(DeviceUnit::Bacnet(unit))),
        other => Err(ReadProblem::WrongType {
            found: type_name(&other),
        }),
    }
}

/// The name of the Device object under the instance that stands for whatever device is asked.
pub(super) fn any_device() -> Option<PropertyRef> {
    let any = ObjectIdentifier::new(ObjectType::DEVICE, ObjectIdentifier::WILDCARD_INSTANCE);
    Some(PropertyRef::new(
        any.ok()?,
        PropertyIdentifier::OBJECT_IDENTIFIER,
    ))
}

/// The instance of the device that the answer to `wanted` names, if it names one that can be.
pub(super) fn instance_of(wanted: PropertyRef, readings: &[Reading]) -> Option<u32> {
    let value = reading_of(wanted, readings)?.value.as_ref().ok()?;
    match value.decode().ok()? {
        PropertyValue::ObjectIdentifier(named)
            if named.object_type() == ObjectType::DEVICE
                && named.instance_number() <= ObjectIdentifier::MAX_ADDRESSABLE_INSTANCE =>
        {
            Some(named.instance_number())
        }
        _ => None,
    }
}

/// What the answer to "are you the device `identity`" says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Identity {
    /// It is the device.
    Confirmed,
    /// It is another one: it gives another name, or does not know the one asked for.
    Another {
        /// The instance that it gives.
        instance: Option<u32>,
    },
    /// The answer holds no name.
    Unclear,
    /// It did not say: it turned the question down.
    Withheld(RemoteError),
}

/// Whether a device says that it does not have the object it was asked for. Said of the Device object,
/// it makes the device another one.
pub(super) fn is_unknown_object(error: RemoteError) -> bool {
    let unknown = (ErrorClass::OBJECT, ErrorCode::UNKNOWN_OBJECT);
    matches!(error, RemoteError::Error { class, code } if (class, code) == unknown)
}

/// Reads the device's own name for its Device object out of an answer.
pub(super) fn identity_of(identity: ObjectIdentifier, readings: &[Reading]) -> Identity {
    let wanted = PropertyRef::new(identity, PropertyIdentifier::OBJECT_IDENTIFIER);
    let Some(reading) = reading_of(wanted, readings) else {
        return Identity::Unclear;
    };
    match &reading.value {
        Ok(value) => match value.decode() {
            Ok(PropertyValue::ObjectIdentifier(named)) if named == identity => Identity::Confirmed,
            Ok(PropertyValue::ObjectIdentifier(_)) => Identity::Another {
                instance: instance_of(wanted, readings),
            },
            _ => Identity::Unclear,
        },
        Err(PropertyError::Remote(error)) if is_unknown_object(*error) => {
            Identity::Another { instance: None }
        }
        Err(PropertyError::Remote(error)) => Identity::Withheld(*error),
        Err(_) => Identity::Unclear,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use bacnet_encoding::primitives::encode_property_value;
    use bacnet_ops::format::{Floats, StateTexts, ValueFormat};
    use bacnet_types::primitives::Date;
    use bytes::BytesMut;

    use super::*;

    fn address(object_type: ObjectType) -> ObjectAddress {
        let number = u16::try_from(object_type.to_raw()).unwrap();
        ObjectAddress::checked(PointAddress::present_value(number, 1)).unwrap()
    }

    fn read(object_type: ObjectType, value: PropertyValue) -> Result<Value, ReadProblem> {
        point_value(address(object_type), value, 16)
    }

    #[test]
    fn each_object_type_gives_the_kind_of_value_it_holds() {
        let text = DeviceText::new("Occupied", 16);
        for (object_type, sent, value) in [
            (
                ObjectType::ANALOG_INPUT,
                PropertyValue::Real(21.5),
                Value::Number(21.5),
            ),
            (
                ObjectType::LARGE_ANALOG_VALUE,
                PropertyValue::Double(0.1),
                Value::Number(0.1),
            ),
            (
                ObjectType::INTEGER_VALUE,
                PropertyValue::Signed(-7),
                Value::Number(-7.0),
            ),
            (
                ObjectType::ACCUMULATOR,
                PropertyValue::Unsigned(7),
                Value::Number(7.0),
            ),
            (
                ObjectType::BINARY_OUTPUT,
                PropertyValue::Enumerated(1),
                Value::Boolean(true),
            ),
            (
                ObjectType::BINARY_INPUT,
                PropertyValue::Enumerated(0),
                Value::Boolean(false),
            ),
            (
                ObjectType::MULTI_STATE_VALUE,
                PropertyValue::Unsigned(300),
                Value::Multistate(300),
            ),
            (
                ObjectType::CHARACTERSTRING_VALUE,
                PropertyValue::CharacterString("Occupied\0".into()),
                Value::Text(text),
            ),
        ] {
            assert_eq!(read(object_type, sent), Ok(value), "{object_type:?}");
        }
    }

    /// Status_Flags of `object` as a device sends them, the first of the four bits highest.
    fn status_flags_of(object: ObjectIdentifier, bits: u8) -> Reading {
        let flags = PropertyValue::BitString {
            unused_bits: 4,
            data: vec![bits],
        };
        let mut raw = BytesMut::new();
        encode_property_value(&mut raw, &flags).unwrap();
        let texts = StateTexts::default();
        let format = ValueFormat::new(object.object_type(), &texts, Floats::Exact);
        let property = PropertyIdentifier::STATUS_FLAGS;
        let value = bacnet_ops::Value::new(&format, property, None, raw.to_vec(), None);
        Reading {
            object,
            property,
            index: None,
            value: Ok(value),
        }
    }

    #[test]
    fn the_flags_of_another_object_are_never_taken_for_those_of_the_point() {
        let point = address(ObjectType::ANALOG_VALUE);
        let own = point.0.object;
        let next = ObjectIdentifier::new(own.object_type(), own.instance_number() + 1).unwrap();
        let input = ObjectIdentifier::new(ObjectType::ANALOG_INPUT, own.instance_number()).unwrap();
        let fault = Flags {
            fault: true,
            ..Flags::default()
        };
        assert_eq!(flags_of(point, &[status_flags_of(own, 0x40)]), Some(fault));
        // Another instance, or another type with the same instance, alone or before the point's own.
        for other in [next, input] {
            assert_eq!(flags_of(point, &[status_flags_of(other, 0x40)]), None);
            let both = [status_flags_of(other, 0x40), status_flags_of(own, 0)];
            assert_eq!(flags_of(point, &both), Some(Flags::default()));
        }
    }

    #[test]
    fn a_number_that_is_not_one_is_handed_on_as_it_is() {
        let Ok(Value::Number(number)) =
            read(ObjectType::ANALOG_INPUT, PropertyValue::Real(f32::NAN))
        else {
            panic!("not a number");
        };
        assert!(number.is_nan());
        let infinite = read(ObjectType::ANALOG_INPUT, PropertyValue::Real(f32::INFINITY));
        assert_eq!(infinite, Ok(Value::Number(f64::INFINITY)));
    }

    #[test]
    fn a_value_of_the_wrong_type_is_a_problem_and_never_a_value_that_looks_close() {
        let date = PropertyValue::Date(Date {
            year: 126,
            month: 12,
            day: 19,
            day_of_week: 6,
        });
        for (object_type, sent) in [
            (ObjectType::ANALOG_INPUT, PropertyValue::Null),
            (ObjectType::ANALOG_INPUT, PropertyValue::Unsigned(21)),
            (ObjectType::ANALOG_INPUT, PropertyValue::Enumerated(1)),
            (
                ObjectType::ANALOG_INPUT,
                PropertyValue::CharacterString("21.5".into()),
            ),
            (ObjectType::ANALOG_INPUT, PropertyValue::List(vec![])),
            (ObjectType::BINARY_INPUT, PropertyValue::Enumerated(2)),
            (ObjectType::BINARY_INPUT, PropertyValue::Boolean(true)),
            (ObjectType::BINARY_INPUT, PropertyValue::Real(1.0)),
            (ObjectType::MULTI_STATE_INPUT, PropertyValue::Enumerated(1)),
            (ObjectType::MULTI_STATE_INPUT, PropertyValue::Signed(1)),
            (ObjectType::DATE_VALUE, date),
            (
                ObjectType::ACCUMULATOR,
                PropertyValue::Unsigned(LAST_EXACT + 1),
            ),
            (
                ObjectType::OCTETSTRING_VALUE,
                PropertyValue::OctetString(vec![1]),
            ),
        ] {
            let found = read(object_type, sent.clone());
            assert!(
                matches!(found, Err(ReadProblem::WrongType { .. })),
                "{object_type:?} {sent:?}: {found:?}"
            );
        }
    }

    #[test]
    fn only_an_address_of_one_property_of_an_object_that_can_exist_is_taken() {
        let of = |object_type, instance, property| PointAddress::Bacnet {
            object_type,
            instance,
            property,
            index: None,
        };
        for (address, valid) in [
            (of(0, 0, 85), true),
            (of(1023, 4_194_302, 4_194_303), true),
            (of(1024, 1, 85), false),
            (of(0, 4_194_303, 85), false),
            (of(0, u32::MAX, 85), false),
            (of(0, 1, 4_194_304), false),
            (of(0, 1, 8), false),
            (of(0, 1, 80), false),
            (of(0, 1, 105), false),
        ] {
            assert_eq!(
                ObjectAddress::checked(address).is_some(),
                valid,
                "{address:?}"
            );
        }
    }

    #[test]
    fn a_unit_that_was_asked_for_and_is_not_in_the_answer_is_a_problem() {
        let unit = |object_type, value| unit_of(address(object_type), &Ok(value), &[]);
        let number = Value::Number(21.5);
        for object_type in [ObjectType::ANALOG_INPUT, ObjectType::LOOP] {
            let unit = unit(object_type, number.clone());
            assert_eq!(unit, Err(ReadProblem::LeftOut), "{object_type:?}");
        }
        assert_eq!(
            unit(ObjectType::BINARY_INPUT, Value::Boolean(true)),
            Ok(None)
        );
    }

    #[test]
    fn a_number_whose_unit_nobody_asked_for_says_so_and_anything_else_has_none() {
        let of = |object_type, property, index| PointAddress::Bacnet {
            object_type,
            instance: 1,
            property,
            index,
        };
        for address in [
            // An average, an object type of a vendor, the relinquish default, a slot of the priority
            // array, and the setpoint of a loop, which is in another unit than its output.
            of(18, 85, None),
            of(300, 85, None),
            of(1, 104, None),
            of(1, 87, Some(8)),
            of(12, 108, None),
        ] {
            let checked = ObjectAddress::checked(address).unwrap();
            let unit = |value| unit_of(checked, &value, &[]);
            let number = unit(Ok(Value::Number(21.5)));
            assert_eq!(number, Err(ReadProblem::NotAsked), "{address:?}");
            assert_eq!(unit(Ok(Value::Multistate(2))), Ok(None), "{address:?}");
            assert_eq!(unit(Err(ReadProblem::LeftOut)), Ok(None), "{address:?}");
        }
    }

    #[test]
    fn flags_and_unit_are_asked_only_where_they_speak_of_the_value() {
        let wanted = |address: PointAddress| ObjectAddress::checked(address).unwrap().wanted();
        assert_eq!(wanted(PointAddress::present_value(0, 1)).count(), 3);
        assert_eq!(wanted(PointAddress::present_value(3, 1)).count(), 2);
        assert_eq!(wanted(PointAddress::present_value(12, 1)).count(), 3);
        let other = |property, index| PointAddress::Bacnet {
            object_type: 1,
            instance: 1,
            property,
            index,
        };
        // Relinquish default, and slot 8 of the priority array.
        assert_eq!(wanted(other(104, None)).count(), 1);
        assert_eq!(wanted(other(87, Some(8))).count(), 1);
    }
}
