//! Points in more units than degrees Celsius, each with the code that the device gives for it.

use super::*;

/// The analog inputs from 101 on, which the device has only as far as a test says what it answers for them.
pub(super) fn input(number: u8) -> ObjectIdentifier {
    ObjectIdentifier::new(ObjectType::ANALOG_INPUT, 100 + u32::from(number)).unwrap()
}

/// A point that takes any number in the unit `name`, and the address of its input.
pub(super) fn point_in(number: u8, name: &str, scale: Scale) -> (Accepts, PointAddress) {
    let unit = Unit::from_code(name).unwrap();
    let accepts = Accepts::Number {
        unit: Some(PointUnit { unit, scale }),
        unit_is_stated: false,
        range: None,
    };
    let object = input(number);
    let object_type = u16::try_from(object.object_type().to_raw()).unwrap();
    let address = PointAddress::present_value(object_type, object.instance_number());
    (accepts, address)
}

/// Has the device give `value` in the unit `code` for the input `number`.
pub(super) fn answer(device: &SimulatedDevice, number: u8, value: f32, code: u32) {
    for (property, value) in [
        (
            PropertyIdentifier::PRESENT_VALUE,
            PropertyValue::Real(value),
        ),
        (PropertyIdentifier::UNITS, PropertyValue::Enumerated(code)),
    ] {
        device.answer_with(input(number), property, Instead::Value(value));
    }
}

impl Node {
    /// What the point `number` holds, or why it is bad.
    pub(super) fn number(&self, number: u8) -> Result<f64, String> {
        match self.latest.read(id(number)).unwrap().state() {
            PointState::Ok {
                value: Value::Number(number),
                ..
            } => Ok(*number),
            PointState::Bad {
                cause: BadCause::Unreadable(why),
                ..
            } => Err(why.as_str().to_owned()),
            other => panic!("{number}: {other:?}"),
        }
    }
}

/// 55.4 is no number that 32 bits hold. What the device sends for it is, and that one is in the table: not rounded, and
/// not in another unit.
#[tokio::test(start_paused = true)]
async fn a_point_holds_the_very_number_that_its_device_gave_in_the_unit_of_the_point_and_no_other()
{
    use Scale::{Absolute, Difference};
    let given = [
        ("DEG_F", Absolute, 64, 55.4, true),
        ("PA", Absolute, 53, 249.1, true),
        ("PERCENT", Absolute, 98, 42.7, true),
        // Relative humidity is a percentage too.
        ("PERCENT", Absolute, 29, 43.1, true),
        ("UNITLESS", Absolute, 95, 0.47, true),
        // A setpoint adjustment, by the unit of a difference and by the plain one.
        ("DEG_F", Difference, 120, -1.8, true),
        ("DEG_C", Difference, 121, 1.1, true),
        ("DEG_C", Difference, 62, 1.1, true),
        // The unit of a difference at a point that is none.
        ("DEG_F", Absolute, 120, 55.4, false),
        ("K", Absolute, 121, 286.2, false),
        // These would convert, and the intake converts nothing.
        ("DEG_F", Absolute, 62, 13.0, false),
        ("PA", Absolute, 54, 0.3, false),
        ("PERCENT", Absolute, 95, 0.4, false),
        ("UNITLESS", Absolute, 29, 43.1, false),
    ];
    let points = (1..)
        .zip(given)
        .map(|(number, (name, scale, ..))| point_in(number, name, scale));
    let node = Node::collecting(InMemoryLink::new(), points.collect());
    let device = node.start_device(DeviceOptions::default()).await;
    for (number, (_, _, code, value, _)) in (1..).zip(given) {
        answer(&device, number, value, code);
    }
    node.pass(6 * SECOND).await;
    for (number, (name, scale, code, value, is_taken)) in (1..).zip(given) {
        let at = format!("{value} under {code} at {name}, {scale:?}");
        match node.number(number) {
            Ok(found) => assert!(is_taken && found == f64::from(value), "{at}: {found}"),
            Err(why) => assert!(
                !is_taken && why.contains("not the point's unit"),
                "{at}: {why}"
            ),
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_device_that_changes_its_unit_while_it_runs_is_judged_anew_with_each_reading() {
    let points = vec![point_in(1, "PERCENT", Scale::Absolute)];
    let node = Node::collecting(InMemoryLink::new(), points);
    let device = node.start_device(DeviceOptions::default()).await;
    for (value, code, last) in [
        (40.5, 98, None),
        // Another code of the same unit.
        (41.5, 29, None),
        // Set up anew, without a unit: the last good value stays beside the cause.
        (0.5, 95, Some(41.5)),
        (0.75, 95, Some(41.5)),
        (43.5, 98, None),
    ] {
        answer(&device, 1, value, code);
        node.pass(6 * SECOND).await;
        let Some(last_good) = last else {
            assert_eq!(node.number(1), Ok(f64::from(value)), "{code}");
            continue;
        };
        let why = node.number(1).unwrap_err();
        assert!(why.contains("not the point's unit"), "{code}: {why}");
        let reading = node.latest.read(id(1)).unwrap();
        let PointState::Bad { last, .. } = reading.state() else {
            panic!("{reading:?}");
        };
        assert_eq!(last.unwrap().value, &Value::Number(last_good));
    }
}
