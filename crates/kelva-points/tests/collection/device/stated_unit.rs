//! Points whose unit a person has stated, on a device that says nothing of it, or something else.

use super::units::{answer, input, point_in};
use super::*;

/// The same point in degrees Celsius, with the statement or without it.
fn celsius_at(number: u8, is_stated: bool) -> (Accepts, PointAddress) {
    let (mut accepts, address) = point_in(number, "DEG_C", Scale::Absolute);
    let Accepts::Number { unit_is_stated, .. } = &mut accepts else {
        panic!("{accepts:?}");
    };
    *unit_is_stated = is_stated;
    (accepts, address)
}

/// Has the device answer this for the unit of the input `number`, and 13 for its value.
fn say_of_the_unit(device: &SimulatedDevice, number: u8, instead: Instead) {
    answer(device, number, 13.0, 95);
    device.answer_with(input(number), PropertyIdentifier::UNITS, instead);
}

impl Node {
    fn is_marked(&self, number: u8) -> bool {
        let reading = self.latest.read(id(number)).unwrap();
        reading.unit_stated_not_read()
    }
}

/// A device can reject or abort the read of one unit only when it is read one property at a time, because it does not know
/// ReadPropertyMultiple. By the code, that is a refusal like any other, and the point is bad. The simulated device answers no
/// single read so, and both are with the samples that are made up.
#[tokio::test(start_paused = true)]
async fn only_a_device_that_says_nothing_of_the_unit_leaves_it_to_the_statement() {
    let unit = |code| Instead::Value(PropertyValue::Enumerated(code));
    let unknown = ErrorCode::UNKNOWN_PROPERTY;
    // What the device answers for the unit, what becomes of a number without a statement, and with one.
    let answers = [
        (unit(62), Ok(false), Ok(false)),
        (unit(95), Err("no-units"), Ok(true)),
        (
            Instead::Error(ErrorClass::PROPERTY, unknown),
            Err("unknown-property"),
            Ok(true),
        ),
        // The code of the error decides, whatever class comes with it.
        (
            Instead::Error(ErrorClass::OBJECT, unknown),
            Err("unknown-property"),
            Ok(true),
        ),
        (unit(64), Err("°F"), Err("°F")),
        (unit(121), Err("not the point's"), Err("not the point's")),
        (unit(65_000), Err("65000"), Err("65000")),
        (
            Instead::Error(ErrorClass::PROPERTY, ErrorCode::READ_ACCESS_DENIED),
            Err("read-access-denied"),
            Err("read-access-denied"),
        ),
        (Instead::Nothing, Err("left it out"), Err("left it out")),
        // An enumeration of no octets, and a number where the unit belongs.
        (
            Instead::Octets(vec![0x90]),
            Err("does not decode"),
            Err("does not decode"),
        ),
        (
            Instead::Value(PropertyValue::Real(95.0)),
            Err("a real number"),
            Err("a real number"),
        ),
        (
            Instead::OfAnotherObject(input(99)),
            Err("left it out"),
            Err("left it out"),
        ),
    ];
    let numbers = || (1..).step_by(2);
    let points = numbers().take(answers.len());
    let points = points.flat_map(|at| [celsius_at(at, false), celsius_at(at + 1, true)]);
    let node = Node::collecting(InMemoryLink::new(), points.collect());
    let device = node.start_device(DeviceOptions::default()).await;
    for (at, (instead, ..)) in numbers().zip(&answers) {
        say_of_the_unit(&device, at, instead.clone());
        say_of_the_unit(&device, at + 1, instead.clone());
    }
    node.pass(6 * SECOND).await;
    for (at, (instead, unstated, stated)) in numbers().zip(answers) {
        for (number, expected) in [(at, unstated), (at + 1, stated)] {
            match (node.number(number), expected) {
                (Ok(found), Ok(is_marked)) => {
                    assert_eq!(found, 13.0);
                    assert_eq!(node.is_marked(number), is_marked, "{instead:?}");
                }
                (Err(why), Err(word)) => {
                    assert!(why.contains(word), "{instead:?}: {why}");
                    assert!(!node.is_marked(number), "{instead:?}");
                }
                other => panic!("{instead:?} at {number}: {other:?}"),
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_mark_is_of_the_last_value_while_the_device_is_lost_and_of_the_new_one_when_it_is_back()
{
    let node = Node::collecting(InMemoryLink::new(), vec![celsius_at(1, true)]);
    let device = node.start_device(DeviceOptions::default()).await;
    answer(&device, 1, 13.5, 95);
    node.pass(6 * SECOND).await;
    assert_eq!((node.number(1), node.is_marked(1)), (Ok(13.5), true));

    // While it is away somebody sets it up, and it says the unit from then on.
    device.stop_answering();
    answer(&device, 1, 14.5, 62);
    let mut seen = Vec::new();
    node.watch_for(60 * SECOND, |node| {
        let reading = node.latest.read(id(1)).unwrap();
        let (PointState::Stale { last: Some(last) }
        | PointState::Down {
            last: Some(last), ..
        }) = reading.state()
        else {
            return;
        };
        assert_eq!(last.value, &Value::Number(13.5));
        assert!(reading.unit_stated_not_read());
        seen.push(reading.quality());
    })
    .await;
    seen.dedup();
    assert_eq!(seen, [Quality::Stale, Quality::Down]);
    device.resume_answering();
    node.pass(120 * SECOND).await;
    assert_eq!((node.number(1), node.is_marked(1)), (Ok(14.5), false));
}
