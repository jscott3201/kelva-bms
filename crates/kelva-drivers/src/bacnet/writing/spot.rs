//! Places that can be commanded, and what is written there.

use bacnet_encoding::primitives::encode_property_value;
use bacnet_ops::Priority;
use bacnet_services::write_property::WritePropertyRequest;
use bacnet_types::enums::{EngineeringUnits, ObjectType, PropertyIdentifier};
use bacnet_types::primitives::PropertyValue;
use bytes::BytesMut;
use kelva_base::id::PointId;

use crate::bacnet::board::Board;
use crate::bacnet::values::{ObjectAddress, point_value};
use crate::contract::{
    DeviceIdentity, DeviceUnit, NotSent, PointAddress, ReadProblem, Value, WritePlace,
};

/// A place that can be commanded.
pub(super) struct Spot {
    pub(super) place: WritePlace,
    pub(super) address: ObjectAddress,
}

impl Spot {
    /// Where `point` is now.
    pub(super) fn of(board: &Board, point: PointId) -> Result<Self, NotSent> {
        let targets = board.targets_of(&[point]).map_err(NotSent::NotCollected)?;
        let target = targets.first().ok_or(NotSent::NotCollected(point))?;
        let address = target.address;
        is_commandable(address)?;
        let object = address.0.object;
        let object_type = u16::try_from(object.object_type().to_raw());
        let object_type = object_type.map_err(|_| NotSent::NotCommandable)?;
        Ok(Self {
            place: WritePlace {
                device: board.settings.device,
                identity: own_identity(board),
                address: PointAddress::present_value(object_type, object.instance_number()),
            },
            address,
        })
    }

    /// The place that was written once, whatever is collected there now. It has to be on the device that the
    /// driver has.
    pub(super) fn at(board: &Board, place: &WritePlace) -> Result<Self, NotSent> {
        if place.device != board.settings.device || place.identity != own_identity(board) {
            return Err(NotSent::OtherDevice);
        }
        let address = ObjectAddress::checked(place.address).ok_or(NotSent::NotCommandable)?;
        is_commandable(address)?;
        let place = place.clone();
        Ok(Self { place, address })
    }

    /// The place of this name.
    pub(super) fn named(board: &Board, text: &str) -> Result<Self, NotSent> {
        let (identity, address) = WritePlace::parts(text).ok_or(NotSent::NotCommandable)?;
        let device = board.settings.device;
        let place = WritePlace {
            device,
            identity,
            address,
        };
        Self::at(board, &place)
    }

    /// The one request that gives `value` to the slot of `priority`. NULL empties it.
    pub(super) fn request(
        &self,
        value: &PropertyValue,
        priority: Priority,
    ) -> Result<WritePropertyRequest, NotSent> {
        let mut encoded = BytesMut::new();
        let done = encode_property_value(&mut encoded, value);
        done.map_err(|_| NotSent::ValueNotHeld)?;
        Ok(WritePropertyRequest {
            object_identifier: self.address.0.object,
            property_identifier: self.address.0.property,
            property_array_index: self.address.0.index,
            property_value: encoded.to_vec(),
            priority: Some(priority.get()),
        })
    }

    /// Whether a value in `ordered` means the same to the device, which has the point in `found`.
    ///
    /// A number without a unit may mean anything. It fits only if the device says itself that the point has
    /// none.
    pub(super) fn takes_unit(
        &self,
        ordered: Option<DeviceUnit>,
        found: &Result<Option<DeviceUnit>, ReadProblem>,
    ) -> bool {
        let expected = if self.address.unit().is_some() {
            Some(ordered.unwrap_or(NO_UNITS))
        } else {
            ordered
        };
        *found == Ok(expected)
    }
}

const NO_UNITS: DeviceUnit = DeviceUnit::Bacnet(EngineeringUnits::NO_UNITS.to_raw());

/// The name that the device has to give itself.
fn own_identity(board: &Board) -> DeviceIdentity {
    DeviceIdentity::Bacnet(board.settings.identity.instance_number())
}

fn is_commandable(address: ObjectAddress) -> Result<(), NotSent> {
    let wanted = address.0;
    let is_present_value =
        wanted.property == PropertyIdentifier::PRESENT_VALUE && wanted.index.is_none();
    if is_present_value && COMMANDABLE.contains(&wanted.object.object_type()) {
        Ok(())
    } else {
        Err(NotSent::NotCommandable)
    }
}

/// The objects whose present value the node commands. The standard makes the outputs commandable, and the
/// others where they have a priority array.
const COMMANDABLE: [ObjectType; 6] = [
    ObjectType::ANALOG_OUTPUT,
    ObjectType::ANALOG_VALUE,
    ObjectType::BINARY_OUTPUT,
    ObjectType::BINARY_VALUE,
    ObjectType::MULTI_STATE_OUTPUT,
    ObjectType::MULTI_STATE_VALUE,
];

/// `value` as the object at `address` is given it, and the same as it reads when it comes back.
pub(super) fn encoded(
    address: ObjectAddress,
    value: &Value,
) -> Result<(PropertyValue, Value), NotSent> {
    let object_type = address.0.object.object_type();
    let is_one_of = |types: [ObjectType; 2]| types.contains(&object_type);
    let encoded = match *value {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the device holds the nearest number of this size"
        )]
        Value::Number(number)
            if is_one_of([ObjectType::ANALOG_OUTPUT, ObjectType::ANALOG_VALUE]) =>
        {
            let nearest = number as f32;
            if !nearest.is_finite() {
                return Err(NotSent::ValueNotHeld);
            }
            PropertyValue::Real(nearest)
        }
        Value::Boolean(state)
            if is_one_of([ObjectType::BINARY_OUTPUT, ObjectType::BINARY_VALUE]) =>
        {
            PropertyValue::Enumerated(state.into())
        }
        // The states are numbered from 1.
        Value::Multistate(state @ 1..)
            if is_one_of([
                ObjectType::MULTI_STATE_OUTPUT,
                ObjectType::MULTI_STATE_VALUE,
            ]) =>
        {
            PropertyValue::Unsigned(state)
        }
        _ => return Err(NotSent::ValueNotHeld),
    };
    let back = point_value(address, encoded.clone(), 0).map_err(|_| NotSent::ValueNotHeld)?;
    Ok((encoded, back))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::time::UNIX_EPOCH;

    use bacnet_ops::PropertyRef;
    use bacnet_types::primitives::ObjectIdentifier;
    use kelva_base::id::DeviceId;

    use super::*;

    fn address(object_type: ObjectType) -> ObjectAddress {
        let object = ObjectIdentifier::new(object_type, 1).unwrap();
        ObjectAddress(PropertyRef::new(object, PropertyIdentifier::PRESENT_VALUE))
    }

    #[test]
    fn a_value_is_given_as_the_object_takes_it_and_comes_back_as_the_same() {
        let on = Value::Boolean(true);
        let state = Value::Multistate(3);
        for (object_type, value, sent) in [
            (
                ObjectType::ANALOG_OUTPUT,
                Value::Number(21.5),
                PropertyValue::Real(21.5),
            ),
            (
                ObjectType::ANALOG_VALUE,
                Value::Number(0.1),
                PropertyValue::Real(0.1),
            ),
            (
                ObjectType::BINARY_OUTPUT,
                on.clone(),
                PropertyValue::Enumerated(1),
            ),
            (ObjectType::BINARY_VALUE, on, PropertyValue::Enumerated(1)),
            (
                ObjectType::MULTI_STATE_OUTPUT,
                state.clone(),
                PropertyValue::Unsigned(3),
            ),
            (
                ObjectType::MULTI_STATE_VALUE,
                state,
                PropertyValue::Unsigned(3),
            ),
        ] {
            let (encoded, back) = encoded(address(object_type), &value).unwrap();
            assert_eq!(encoded, sent, "{object_type}");
            let expected = match value {
                Value::Number(0.1) => Value::Number(f64::from(0.1_f32)),
                other => other,
            };
            assert_eq!(back, expected, "{object_type}");
        }
    }

    #[test]
    fn a_value_that_the_object_cannot_hold_is_not_given_to_it() {
        let number = Value::Number(1.0);
        for (object_type, value) in [
            (ObjectType::ANALOG_VALUE, Value::Boolean(true)),
            (ObjectType::ANALOG_VALUE, Value::Multistate(1)),
            (ObjectType::ANALOG_VALUE, Value::Number(f64::NAN)),
            // It is finite, and infinite for the device.
            (ObjectType::ANALOG_VALUE, Value::Number(1e300)),
            (ObjectType::BINARY_OUTPUT, number.clone()),
            (ObjectType::MULTI_STATE_VALUE, number.clone()),
            (ObjectType::MULTI_STATE_VALUE, Value::Multistate(0)),
            (ObjectType::ANALOG_INPUT, number),
        ] {
            let refused = encoded(address(object_type), &value);
            assert_eq!(
                refused,
                Err(NotSent::ValueNotHeld),
                "{object_type} {value:?}"
            );
        }
    }

    #[test]
    fn a_number_is_written_only_where_the_device_means_the_same_by_it() {
        let spot = |object_type: ObjectType| Spot {
            place: WritePlace {
                device: DeviceId::mint(UNIX_EPOCH, [1; 10]).unwrap(),
                identity: DeviceIdentity::Bacnet(1001),
                address: PointAddress::present_value(
                    u16::try_from(object_type.to_raw()).unwrap(),
                    1,
                ),
            },
            address: address(object_type),
        };
        let unit = |unit| Some(DeviceUnit::Bacnet(unit));
        let (celsius, fahrenheit, none) = (unit(62), unit(64), unit(95));
        for (object_type, ordered, found, fits) in [
            (ObjectType::ANALOG_VALUE, celsius, Ok(celsius), true),
            (ObjectType::ANALOG_VALUE, celsius, Ok(fahrenheit), false),
            (ObjectType::ANALOG_VALUE, celsius, Ok(none), false),
            (ObjectType::ANALOG_VALUE, None, Ok(fahrenheit), false),
            (ObjectType::ANALOG_VALUE, None, Ok(none), true),
            (ObjectType::ANALOG_OUTPUT, None, Ok(celsius), false),
            (
                ObjectType::ANALOG_VALUE,
                None,
                Err(ReadProblem::LeftOut),
                false,
            ),
            (
                ObjectType::ANALOG_VALUE,
                celsius,
                Err(ReadProblem::LeftOut),
                false,
            ),
            (ObjectType::BINARY_OUTPUT, None, Ok(None), true),
            (ObjectType::BINARY_OUTPUT, celsius, Ok(None), false),
            (ObjectType::MULTI_STATE_VALUE, None, Ok(None), true),
        ] {
            let takes = spot(object_type).takes_unit(ordered, &found);
            assert_eq!(takes, fits, "{object_type} {ordered:?} {found:?}");
        }
    }
}
