//! The points of the simulated controller.

use bacnet_objects::analog::{AnalogInputObject, AnalogValueObject};
use bacnet_objects::binary::{BinaryInputObject, BinaryOutputObject};
use bacnet_objects::traits::BACnetObject;
use bacnet_types::enums::{EngineeringUnits, ObjectType};
use bacnet_types::error::Error;
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};

/// The present value of a binary point that is on: a fan commanded or running, a tripped
/// freezestat.
pub const ACTIVE: PropertyValue = PropertyValue::Enumerated(1);

/// The present value of a binary point that is off.
pub const INACTIVE: PropertyValue = PropertyValue::Enumerated(0);

/// What the supply air temperature reads, and what its setpoint falls back to, at start.
pub(crate) const SUPPLY_AIR_CELSIUS: f32 = 13.0;

/// One point of the simulated controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Point {
    /// Binary output 1, commandable: starts the supply fan. Inactive until something writes it.
    SupplyFanCommand,
    /// Binary input 1: the proof that the supply fan runs. Follows the command, unless the script
    /// holds it off.
    SupplyFanStatus,
    /// Analog input 1, in degrees Celsius.
    SupplyAirTemperature,
    /// Analog value 1, commandable, in degrees Celsius.
    SupplyAirTemperatureSetpoint,
    /// Binary input 2: active when the coil is about to freeze.
    Freezestat,
}

impl From<Point> for ObjectIdentifier {
    fn from(point: Point) -> Self {
        point.object()
    }
}

impl Point {
    /// Every point, in the order of the device's object list.
    pub const ALL: [Self; 5] = [
        Self::SupplyFanCommand,
        Self::SupplyFanStatus,
        Self::SupplyAirTemperature,
        Self::SupplyAirTemperatureSetpoint,
        Self::Freezestat,
    ];

    /// The BACnet object that holds the point.
    #[expect(
        clippy::expect_used,
        reason = "the types and instances are constants here, and every one is in range"
    )]
    pub fn object(self) -> ObjectIdentifier {
        let (object_type, instance) = match self {
            Self::SupplyFanCommand => (ObjectType::BINARY_OUTPUT, 1),
            Self::SupplyFanStatus => (ObjectType::BINARY_INPUT, 1),
            Self::SupplyAirTemperature => (ObjectType::ANALOG_INPUT, 1),
            Self::SupplyAirTemperatureSetpoint => (ObjectType::ANALOG_VALUE, 1),
            Self::Freezestat => (ObjectType::BINARY_INPUT, 2),
        };
        ObjectIdentifier::new(object_type, instance).expect("1 and 2 are valid object instances")
    }

    /// The name the device gives the point's object: its Object_Name.
    pub fn name(self) -> &'static str {
        match self {
            Self::SupplyFanCommand => "Supply fan command",
            Self::SupplyFanStatus => "Supply fan status",
            Self::SupplyAirTemperature => "Supply air temperature",
            Self::SupplyAirTemperatureSetpoint => "Supply air temperature setpoint",
            Self::Freezestat => "Freezestat",
        }
    }

    /// The point's object as the device holds it at start.
    pub(crate) fn initial_object(self) -> Result<Box<dyn BACnetObject>, Error> {
        let (instance, name) = (self.object().instance_number(), self.name());
        let celsius = EngineeringUnits::DEGREES_CELSIUS;
        Ok(match self {
            Self::SupplyFanCommand => Box::new(BinaryOutputObject::new(instance, name)?),
            Self::SupplyFanStatus | Self::Freezestat => open_contact(instance, name)?,
            Self::SupplyAirTemperature => {
                let mut input = AnalogInputObject::new(instance, name, celsius)?;
                input.set_present_value(SUPPLY_AIR_CELSIUS);
                Box::new(input)
            }
            Self::SupplyAirTemperatureSetpoint => {
                let mut setpoint = AnalogValueObject::new(instance, name, celsius)?;
                setpoint.set_relinquish_default(SUPPLY_AIR_CELSIUS)?;
                Box::new(setpoint)
            }
        })
    }
}

/// A binary input whose contact is open. The object keeps the contact's state apart from its
/// present value, and reads it again when a client has taken it out of service and puts it back.
fn open_contact(instance: u32, name: &str) -> Result<Box<dyn BACnetObject>, Error> {
    let mut input = BinaryInputObject::new(instance, name)?;
    input.set_physical_input(false);
    Ok(Box::new(input))
}
