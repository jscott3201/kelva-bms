//! What the program prints about the points: at the start, and for `show`.

use std::fmt::Write as _;
use std::net::SocketAddrV4;

use bacnet_types::primitives::PropertyValue;
use kelva_bench_device::{ACTIVE, DeviceError, INACTIVE, Point, SimulatedDevice};

/// One point as the device holds it now.
#[derive(Debug, PartialEq)]
pub struct Row {
    /// Which point.
    pub point: Point,
    /// Its present value.
    pub value: PropertyValue,
    /// Its 16 priority slots, priority 1 first, for a point that is commanded. `None` for an input.
    pub slots: Option<Vec<PropertyValue>>,
}

/// Every point of the device, in the order of its object list, as the device holds it now.
///
/// # Errors
///
/// The first read the device refused, or [`DeviceError::Stopped`] when it no longer runs.
pub async fn rows(device: &SimulatedDevice) -> Result<Vec<Row>, DeviceError> {
    let mut rows = Vec::with_capacity(Point::ALL.len());
    for point in Point::ALL {
        let value = device.value(point).await?;
        let slots = match commanded(point) {
            true => Some(device.priority_array(point).await?),
            false => None,
        };
        rows.push(Row {
            point,
            value,
            slots,
        });
    }
    Ok(rows)
}

/// What the program prints once the device runs: where it is, then its points.
pub fn started(address: SocketAddrV4, instance: u32, rows: &[Row], held: bool) -> String {
    format!(
        "The simulated device runs.\naddress   {address}\ninstance  {instance}\n{}",
        table(rows, held)
    )
}

/// Every point in one line: its object as the node's configuration file names it, its name, its
/// value, and the slots in use of a commanded point. `held` says whether the fan status is held off.
pub fn table(rows: &[Row], held: bool) -> String {
    let mut table = String::from("points:\n");
    for row in rows {
        let object = format!(
            "{} {}",
            object_type(row.point),
            row.point.object().instance_number()
        );
        let name = row.point.name();
        let value = value(&row.value);
        let mut line = format!("  {object:<16} {name:<32} {value:<22}");
        match (&row.slots, row.point) {
            (Some(slots), _) => {
                let _ = write!(line, " slots in use: {}", in_use(slots));
            }
            (None, Point::SupplyFanStatus) if held => line.push_str(" held off"),
            (None, Point::SupplyFanStatus) => line.push_str(" follows the fan command"),
            (None, _) => {}
        }
        table.push_str(line.trim_end());
        table.push('\n');
    }
    table
}

/// Whether a point is commanded through its priority slots.
fn commanded(point: Point) -> bool {
    matches!(
        point,
        Point::SupplyFanCommand | Point::SupplyAirTemperatureSetpoint
    )
}

/// The type of a point's object, as `object_type` in the node's configuration file spells it.
fn object_type(point: Point) -> &'static str {
    match point {
        Point::SupplyFanCommand => "binary-output",
        Point::SupplyFanStatus | Point::Freezestat => "binary-input",
        Point::SupplyAirTemperature => "analog-input",
        Point::SupplyAirTemperatureSetpoint => "analog-value",
    }
}

/// A present value in words. Every analog point of the device is in degrees Celsius.
fn value(value: &PropertyValue) -> String {
    match value {
        value if *value == ACTIVE => "active".to_owned(),
        value if *value == INACTIVE => "inactive".to_owned(),
        PropertyValue::Null => "empty".to_owned(),
        PropertyValue::Real(number) => format!("{number:.1} degrees Celsius"),
        other => format!("{other:?}"),
    }
}

/// The slots that hold a value, as `8 active, 16 active`, or `none`.
fn in_use(slots: &[PropertyValue]) -> String {
    let used: Vec<String> = slots
        .iter()
        .zip(1..)
        .filter(|(slot, _)| **slot != PropertyValue::Null)
        .map(|(slot, priority)| match slot {
            PropertyValue::Real(number) => format!("{priority} {number:.1}"),
            slot if *slot == ACTIVE => format!("{priority} active"),
            slot if *slot == INACTIVE => format!("{priority} inactive"),
            other => format!("{priority} {other:?}"),
        })
        .collect();
    match used.is_empty() {
        true => "none".to_owned(),
        false => used.join(", "),
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    fn empty() -> Vec<PropertyValue> {
        vec![PropertyValue::Null; 16]
    }

    fn at_start() -> Vec<Row> {
        let row = |point, value, slots| Row {
            point,
            value,
            slots,
        };
        vec![
            row(Point::SupplyFanCommand, INACTIVE, Some(empty())),
            row(Point::SupplyFanStatus, INACTIVE, None),
            row(Point::SupplyAirTemperature, PropertyValue::Real(13.0), None),
            row(
                Point::SupplyAirTemperatureSetpoint,
                PropertyValue::Real(13.0),
                Some(empty()),
            ),
            row(Point::Freezestat, INACTIVE, None),
        ]
    }

    /// The text that the guide shows, byte for byte.
    #[test]
    fn the_start_names_the_address_the_instance_and_every_point() {
        let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 47809);
        let text = started(address, 1001, &at_start(), false);
        let expected = "\
The simulated device runs.
address   127.0.0.1:47809
instance  1001
points:
  binary-output 1  Supply fan command               inactive               slots in use: none
  binary-input 1   Supply fan status                inactive               follows the fan command
  analog-input 1   Supply air temperature           13.0 degrees Celsius
  analog-value 1   Supply air temperature setpoint  13.0 degrees Celsius   slots in use: none
  binary-input 2   Freezestat                       inactive
";
        assert_eq!(text, expected);
    }

    #[test]
    fn a_held_status_and_the_slots_in_use_are_shown() {
        let mut rows = at_start();
        let mut slots = empty();
        slots[7] = ACTIVE;
        slots[15] = INACTIVE;
        rows[0] = Row {
            point: Point::SupplyFanCommand,
            value: ACTIVE,
            slots: Some(slots),
        };
        let mut setpoint = empty();
        setpoint[7] = PropertyValue::Real(21.5);
        rows[3].slots = Some(setpoint);
        let text = table(&rows, true);
        assert!(
            text.contains("active                 slots in use: 8 active, 16 inactive\n"),
            "{text}"
        );
        assert!(text.contains("inactive               held off\n"), "{text}");
        assert!(text.contains("slots in use: 8 21.5\n"), "{text}");
    }

    #[test]
    fn a_value_of_another_type_is_shown_as_it_is() {
        assert_eq!(value(&PropertyValue::Unsigned(7)), "Unsigned(7)");
        assert_eq!(value(&PropertyValue::Null), "empty");
    }
}
