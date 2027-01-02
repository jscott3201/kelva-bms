//! The point table: its names and units, where each value comes from, and which step a row belongs to.

use std::collections::BTreeMap;

use kelva_bench_plant::{
    AIR_HANDLER_POINTS, ActuatorOverrides, BOX_POINTS, DayType, Openings, Overrides, Point, Value,
};
use serde_json::Value as Json;

use crate::made_up::HOUR_MS;
use crate::run::{Run, of_13, on_actuator, place_of, real, value};

/// The names that no dictionary of the pinned library has. This one is that of `docs/design/fault-gates.json`.
const OUR_OWN: [(&str, &str); 1] = [("Heating_Demand_Sensor", "%")];

/// Every point of a dictionary and of those that it imports: its unit and its kind, by its name.
fn dictionary(family: &str) -> BTreeMap<String, (String, String)> {
    let bytes = open_control_library::dictionary(family).unwrap();
    let read: Json = serde_json::from_slice(bytes).unwrap();
    let text = |it: &Json| it.as_str().unwrap().to_owned();
    let mut points = BTreeMap::new();
    for import in read["imports"].as_array().unwrap() {
        let file = text(import);
        let imported = file.strip_prefix("points/").unwrap();
        points.extend(dictionary(imported.strip_suffix(".points.json").unwrap()));
    }
    for point in read["points"].as_array().unwrap() {
        let of = (text(&point["unit"]), text(&point["kind"]));
        points.insert(text(&point["name"]), of);
    }
    points
}

/// The family of a dictionary, the rows that go by it, and their values.
type Table<'a> = (&'a str, &'a [Point], &'a [Option<Value>]);

#[test]
fn names_units_and_kinds_are_those_of_the_dictionaries_of_the_library_but_for_a_list_of_our_own() {
    let row = Run::of(DayType::Winter).row();
    assert_eq!(row.iter().count(), 62);
    let tables: [Table<'_>; 2] = [
        ("ahu", &AIR_HANDLER_POINTS, &row.air_handler),
        ("vav", &BOX_POINTS, &row.boxes[0]),
    ];
    let mut our_own = Vec::new();
    for (family, points, values) in tables {
        let mut dictionary = dictionary(family);
        for (point, value) in points.iter().zip(values) {
            let kind = match value.unwrap() {
                Value::Real(_) => "real",
                Value::Bool(_) => "bool",
                Value::Int(_) => "int",
            };
            // Taken out, so that a name that stands twice in a table is found.
            match dictionary.remove(point.name) {
                Some((unit, of_kind)) => {
                    assert_eq!((point.unit, kind), (&*unit, &*of_kind), "{}", point.name);
                    assert!(!point.name_is_ours, "{}", point.name);
                }
                None => {
                    assert!(point.name_is_ours, "{} is in no dictionary", point.name);
                    our_own.push((point.name, point.unit));
                }
            }
        }
    }
    assert_eq!(our_own, OUR_OWN);
}

/// A winter morning with each command held elsewhere, so that no two values of a row are the same but the setpoints of
/// the five zones.
#[test]
fn each_point_serves_its_own_value_in_its_own_unit() {
    let mut run = Run::at(DayType::Winter, 6.0);
    let (mut overrides, mut commands) = (Overrides::default(), Openings::CLOSED);
    for actuator in 0..13 {
        let command = (actuator + 1) as f64 / 32.0;
        let held = ActuatorOverrides::default().held(command).unwrap();
        *place_of(&mut overrides.actuators, actuator) = held;
        *place_of(&mut commands, actuator) = command;
    }
    let row = run.step(overrides);
    let (state, control) = (*run.plant.state(), *run.control());
    let readings = run.loops.readings(run.plant.moment());
    let (real, on) = (Value::Real, Value::Bool);
    let of_the_air_handler = [
        ("Start_Stop_Command__Supply_Fan", on(true)),
        ("Fan_On_Off_Status__Supply_Fan", on(true)),
        ("Valve_Position_Command__Heating_Valve", real(6.25)),
        ("Valve_Position_Command__Cooling_Valve", real(9.375)),
        ("Damper_Position_Command__Outside_Damper", real(3.125)),
        ("Supply_Air_Temperature_Sensor", real(readings.supply_air)),
        ("Mixed_Air_Temperature_Sensor", real(readings.mixed_air)),
        ("Return_Air_Temperature_Sensor", real(readings.return_air)),
        ("Outside_Air_Temperature_Sensor", real(readings.outdoor_air)),
        (
            "Supply_Air_Temperature_Setpoint",
            real(control.supply_air_setpoint),
        ),
        ("Operating_Mode_Status", Value::Int(5)),
        ("Occupancy_Command", on(false)),
    ];
    for (name, expected) in of_the_air_handler {
        assert_eq!(value(&row, None, name), Some(expected), "{name}");
    }
    for (i, (zone, reads)) in control.zones.iter().zip(&readings.zones).enumerate() {
        for (name, expected) in [
            ("Zone_Air_Temperature_Sensor", reads.temperature),
            ("Heating_Zone_Air_Temperature_Setpoint", 21.0),
            ("Cooling_Zone_Air_Temperature_Setpoint", 24.0),
            ("Heating_Demand_Sensor", 100.0 * zone.heating.output),
            ("Cooling_Demand_Sensor", 100.0 * zone.cooling.output),
            ("Supply_Air_Flow_Sensor", reads.airflow),
            ("Supply_Air_Flow_Setpoint", zone.airflow_setpoint),
            (
                "Damper_Position_Sensor__Damper",
                100.0 * state.positions.box_dampers[i],
            ),
            (
                "Valve_Position_Command__Reheat_Valve",
                100.0 * commands.reheat_valves[i],
            ),
            (
                "Supply_Air_Temperature_Sensor__Variable_Air_Volume_Box",
                reads.discharge_air,
            ),
        ] {
            assert_eq!(
                value(&row, Some(i), name),
                Some(real(expected)),
                "{name} {i}"
            );
        }
        // The heating loop has an output, so it is told from the cooling loop, which has none in winter.
        assert!(zone.heating.output > 0.1 && zone.cooling.output == 0.0);
    }
}

/// At midnight, and on a plant that is made in the middle of the occupied hours.
#[test]
fn before_the_first_step_every_loop_is_at_rest_and_the_state_is_5() {
    let winter = DayType::Winter;
    for (hour, occupied, setpoints) in [(0, false, [10.0, 30.0]), (12, true, [21.0, 24.0])] {
        let mut run = Run::starting_at(winter, hour * HOUR_MS);
        let row = run.row();
        assert_eq!(
            value(&row, None, "Start_Stop_Command__Supply_Fan"),
            Some(Value::Bool(false))
        );
        assert_eq!(
            value(&row, None, "Occupancy_Command"),
            Some(Value::Bool(occupied))
        );
        assert_eq!(
            value(&row, None, "Operating_Mode_Status"),
            Some(Value::Int(5))
        );
        assert_eq!(run.readings(), run.own_readings());
        for (of, point, value) in row.iter() {
            let shut = point.unit == "%" || point.name == "Supply_Air_Flow_Setpoint";
            assert!(
                !shut || value == Some(Value::Real(0.0)),
                "{of:?} {}",
                point.name
            );
        }
        let of = ["Heating", "Cooling"].map(|it| format!("{it}_Zone_Air_Temperature_Setpoint"));
        assert_eq!(of.map(|name| real(&row, Some(4), &name)), setpoints);
        // A row is read and not made: the run goes on as one whose row nobody read.
        let mut unread = Run::starting_at(winter, hour * HOUR_MS);
        assert_eq!(
            run.step(Overrides::default()),
            unread.step(Overrides::default())
        );
    }
}

/// Everything of a row that belongs to the step that was made: the fan's command, the occupancy, and the setpoints.
fn of_the_step(run: &Run) -> (bool, bool, [f64; 2]) {
    let row = run.row();
    let on = |name| value(&row, None, name) == Some(Value::Bool(true));
    let setpoints = ["Heating", "Cooling"].map(|it| {
        real(
            &row,
            Some(0),
            &format!("{it}_Zone_Air_Temperature_Setpoint"),
        )
    });
    (
        on("Start_Stop_Command__Supply_Fan"),
        on("Occupancy_Command"),
        setpoints,
    )
}

/// The step that ends at 07:00 is one of the morning start, and the one that ends at 18:00 is occupied, with zone 4 being
/// cooled. The row at its end says so, whole, and only the next row has the new period.
#[test]
fn a_row_at_the_change_of_a_period_has_the_period_of_its_commands() {
    let (day, night) = ([21.0, 24.0], [10.0, 30.0]);
    for (hour, before, after) in [
        (3, (false, false, night), (true, false, day)),
        (7, (true, false, day), (true, true, day)),
        (18, (true, true, day), (false, false, night)),
    ] {
        let mut run = Run::at(DayType::Summer, hour as f64);
        assert_eq!(run.plant.moment().time_of_day_ms, hour * HOUR_MS);
        assert_eq!(of_the_step(&run), before);
        let (row, commands) = (run.row(), *run.control());
        // The state, the outputs and the setpoint of the airflow go with the commands of the same step.
        let state = value(&row, None, "Operating_Mode_Status");
        assert_eq!(state == Some(Value::Int(5)), hour == 3, "{state:?}");
        assert_eq!(
            real(&row, Some(4), "Cooling_Demand_Sensor"),
            100.0 * commands.zones[4].cooling.output
        );
        assert_eq!(
            real(&row, Some(4), "Supply_Air_Flow_Setpoint"),
            commands.zones[4].airflow_setpoint
        );
        let demand = real(&row, Some(4), "Cooling_Demand_Sensor");
        run.step(Overrides::default());
        assert_eq!(of_the_step(&run), after);
        if hour == 18 {
            let after = real(&run.row(), Some(4), "Cooling_Demand_Sensor");
            assert!(demand > 1.0 && after == 0.0, "{demand} {after}");
        }
    }
}

#[test]
fn a_position_that_is_a_point_is_the_actual_one_and_not_the_command() {
    let mut run = Run::at(DayType::Shoulder, 9.0);
    let stuck = ActuatorOverrides::default().stuck(0.07).unwrap();
    let row = run.step(on_actuator(5, stuck));
    assert_eq!(
        real(&row, Some(2), "Damper_Position_Sensor__Damper"),
        100.0 * 0.07
    );
    assert!(of_13(&run.control().commands)[5] > 0.2);
}
