//! The names of the module beside the plant's own table and the library's dictionaries.

use kelva_bench_plant::{AIR_HANDLER_POINTS, BOX_POINTS, Openings};

use super::{Run, file, refusal, taken};
use crate::gate_plant::places::{OF_A_BOX, OF_THE_AIR_HANDLER, Place, unit_of};
use crate::gate_plant::prepare;
use crate::units::{Points, Unit};
use crate::{Kind, Quantity};

/// The points of the plant that take no fault: the setpoints, what the loops put out, a state, an actual position, which is
/// at fault as its actuator, and the occupancy, which comes from the hours.
const TAKE_NONE: [(&str, &[&str]); 2] = [
    (
        "ahu1",
        &[
            "Supply_Air_Temperature_Setpoint",
            "Operating_Mode_Status",
            "Occupancy_Command",
        ],
    ),
    (
        "vav1",
        &[
            "Heating_Zone_Air_Temperature_Setpoint",
            "Cooling_Zone_Air_Temperature_Setpoint",
            "Heating_Demand_Sensor",
            "Cooling_Demand_Sensor",
            "Supply_Air_Flow_Setpoint",
            "Damper_Position_Sensor__Damper",
        ],
    ),
];

/// The names that are Brick classes and no points.
const NO_POINTS: [&[&str]; 2] = [
    &[
        "Heating_Valve",
        "Cooling_Valve",
        "Outside_Damper",
        "Supply_Fan",
        "Supply_Hot_Water",
        "Supply_Chilled_Water",
    ],
    &["Reheat_Valve", "Damper"],
];

#[test]
fn each_point_of_the_plant_takes_a_fault_or_is_known_to_take_none_and_no_other_is_named() {
    let tables = [
        (&AIR_HANDLER_POINTS[..], OF_THE_AIR_HANDLER),
        (&BOX_POINTS[..], OF_A_BOX),
    ];
    for (((points, places), (_, take_none)), no_points) in
        tables.into_iter().zip(TAKE_NONE).zip(NO_POINTS)
    {
        let mut named: Vec<_> = places.iter().map(|(name, _)| *name).collect();
        named.extend(take_none);
        named.sort_unstable();
        let mut all: Vec<_> = points.iter().map(|point| point.name).collect();
        all.extend(no_points);
        all.sort_unstable();
        assert_eq!(named, all);
    }
}

/// Item `of`, by its id in a case.
fn id(of: Option<usize>) -> String {
    of.map_or("ahu1".to_owned(), |number| format!("vav{}", number + 1))
}

/// Each name of each item, with what it stands for.
fn every_place() -> impl Iterator<Item = (Option<usize>, &'static str, Place)> {
    let of_an_item = |of: Option<usize>| {
        let all = if of.is_some() {
            OF_A_BOX
        } else {
            OF_THE_AIR_HANDLER
        };
        all.iter().map(move |(name, place)| (of, *name, *place))
    };
    [None, Some(0), Some(1), Some(2), Some(3), Some(4)]
        .into_iter()
        .flat_map(of_an_item)
}

fn of_13(all: &Openings) -> Vec<f64> {
    let mut each = vec![all.heating_valve, all.cooling_valve, all.outdoor_damper];
    each.extend(all.box_dampers.iter().chain(&all.reheat_valves));
    each
}

/// At night every actuator is shut and every command 0, so what a fault changes stands out.
#[test]
fn each_name_reaches_its_own_point_or_actuator_and_no_other() {
    let mut positions = Vec::new();
    for (of, name, place) in every_place() {
        let what = match place {
            Place::Sensor(_) => ("dropout", "no_answer"),
            Place::Command(_) => ("overridden", "50 %"),
            Place::Actuator(_) => ("stuck", "50 %"),
            // What these change is in the test of the kinds, and there is one of each.
            _ => continue,
        };
        let text = file(
            10,
            20,
            &format!("{} {} {name} {} | 0 null", id(of), what.0, what.1),
        );
        let (mut run, mut healthy) = (Run::of(&text), Run::of(&file(10, 20, "")));
        run.until(0);
        healthy.until(0);
        let (row, own) = (run.row(), healthy.row());
        let changed = row
            .iter()
            .zip(own.iter())
            .filter(|(now, own)| now.2 != own.2);
        let changed: Vec<_> = changed.map(|(now, _)| (now.0, now.1.name)).collect();
        if let Place::Actuator(_) = place {
            let found = of_13(&run.it.plant.state().positions);
            let stuck: Vec<_> = (0..13).filter(|i| found[*i] == 0.5).collect();
            assert_eq!(stuck.len(), 1, "{of:?} {name}: {found:?}");
            assert!(found.iter().all(|it| [0.0, 0.5].contains(it)), "{found:?}");
            positions.push((stuck[0], of, name));
        } else {
            // Water goes through a valve that is held open, so the air behind it changes too.
            let its = |it: &&(_, &str)| *it == &(of, name) || !it.1.contains("Air_Temperature");
            let is_sensor = matches!(place, Place::Sensor(_));
            let changed: Vec<_> = changed.iter().filter(|it| is_sensor || its(it)).collect();
            assert_eq!(changed, [&(of, name)]);
        }
    }
    positions.sort_unstable();
    let mut expected = vec![
        (0, None, "Heating_Valve"),
        (1, None, "Cooling_Valve"),
        (2, None, "Outside_Damper"),
    ];
    expected.extend((0..5).map(|i| (3 + i, Some(i), "Damper")));
    expected.extend((0..5).map(|i| (8 + i, Some(i), "Reheat_Valve")));
    assert_eq!(positions, expected);
}

/// The reader asks for the unit of the library's dictionary, and the module for that of the plant's table.
#[test]
fn the_unit_that_the_reader_asks_for_is_the_one_that_the_module_takes_and_it_takes_no_other() {
    let library = Points::of_the_library().unwrap();
    let mut tried = 0;
    for (of, name, place) in every_place() {
        let kinds: &[(Kind, &str)] = match place {
            Place::Sensor(_) => &[(Kind::Bias, "1"), (Kind::Drift, "1"), (Kind::Noise, "1")],
            Place::Command(_) => &[(Kind::Overridden, "1")],
            Place::FanCommand => &[(Kind::Overridden, "true")],
            Place::FanStatus => &[(Kind::WrongState, "true")],
            _ => continue,
        };
        let class = of.map_or(
            "brick:Air_Handling_Unit",
            |_| "brick:Variable_Air_Volume_Box",
        );
        for &(kind, value) in kinds {
            let units = |of_the_point: &[Unit]| kind.size().unwrap().0.on(of_the_point);
            let asked_for = units(&library.units_of(name, &[class]));
            assert_eq!(asked_for, units(unit_of(of, name).as_slice()), "{name}");
            let [unit] = asked_for[..] else {
                panic!("one unit for {name}: {asked_for:?}");
            };
            let row = format!("{} {} {name} {value} {unit} | 10 null", id(of), kind.word());
            let mut case = taken(&file(0, 40, &row));
            assert!(prepare(&case).is_ok(), "{row}");
            // The reader lets no other through, so it is put in behind it.
            let size = case.faults[0].size.unwrap();
            for other in [
                Unit::new("kW").unwrap(),
                Unit::new("°C").unwrap(),
                Unit::ONE,
            ] {
                case.faults[0].size = Some(Quantity {
                    unit: other,
                    ..size
                });
                let refusal = prepare(&case).unwrap_err();
                assert_eq!(refusal.name.word(), "cannot-apply", "{row} in {other}");
                assert!(refusal.reason.contains(other.as_str()), "{refusal}");
            }
            tried += 1;
        }
    }
    // 19 sensors with three kinds each, the status of the fan, and the commands of the fan and of 8 valves and dampers.
    assert_eq!(tried, 19 * 3 + 1 + 9);
}

#[test]
fn a_point_that_takes_no_fault_is_refused_as_a_command_and_as_a_sensor() {
    for ((item, names), places) in TAKE_NONE.into_iter().zip([OF_THE_AIR_HANDLER, OF_A_BOX]) {
        for name in names {
            let refusal = refusal(&file(0, 40, &format!("{item} frozen {name} | 10 null")));
            assert_eq!(refusal.name.word(), "cannot-apply", "{name}");
            let told = format!("{name} of {item} is a point that takes no fault.");
            assert!(refusal.reason.starts_with(&told), "{refusal}");
            assert!(places.iter().all(|(its, _)| refusal.reason.contains(its)));
        }
    }
}
