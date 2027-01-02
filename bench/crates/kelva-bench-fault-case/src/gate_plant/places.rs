//! What a fault can be put on: each name that a case has for it, and where it is among the overrides of the plant.
//!
//! The names of the points stand here a second time, because the plant's own table does not say which point takes a fault. A
//! test holds the two together, in both directions. Their units come from that table.

use kelva_bench_plant::{
    AIR_HANDLER_POINTS, ActuatorOverrides, BOX_POINTS, Overrides, SensorOverrides, ZoneOverrides,
};

use crate::Unit;

/// Finds something among the overrides, by the number of the box. The air handler does not look at the number. `None` is a
/// box that the plant does not have.
pub type At<T> = fn(&mut Overrides, usize) -> Option<&mut T>;

/// What a name stands for.
#[derive(Clone, Copy, Debug)]
pub enum Place {
    /// One of the 19 sensors.
    Sensor(At<SensorOverrides>),
    /// The status of the fan.
    FanStatus,
    /// The command of the fan.
    FanCommand,
    /// The command of an actuator, which is a point.
    Command(At<ActuatorOverrides>),
    /// An actuator, which is none.
    Actuator(At<ActuatorOverrides>),
    /// The fan itself.
    Fan,
    /// The water of the heating coil and of the reheat coils.
    HotWater,
    /// The water of the cooling coil.
    ChilledWater,
}

use Place::{Actuator, ChilledWater, Command, Fan, FanCommand, FanStatus, HotWater, Sensor};

/// Those of the air handler.
pub const OF_THE_AIR_HANDLER: &[(&str, Place)] = &[
    (
        "Supply_Air_Temperature_Sensor",
        Sensor(|all, _| Some(&mut all.supply_air)),
    ),
    (
        "Mixed_Air_Temperature_Sensor",
        Sensor(|all, _| Some(&mut all.mixed_air)),
    ),
    (
        "Return_Air_Temperature_Sensor",
        Sensor(|all, _| Some(&mut all.return_air)),
    ),
    (
        "Outside_Air_Temperature_Sensor",
        Sensor(|all, _| Some(&mut all.outdoor_air)),
    ),
    ("Fan_On_Off_Status__Supply_Fan", FanStatus),
    ("Start_Stop_Command__Supply_Fan", FanCommand),
    (
        "Valve_Position_Command__Heating_Valve",
        Command(|all, _| Some(&mut all.actuators.heating_valve)),
    ),
    (
        "Valve_Position_Command__Cooling_Valve",
        Command(|all, _| Some(&mut all.actuators.cooling_valve)),
    ),
    (
        "Damper_Position_Command__Outside_Damper",
        Command(|all, _| Some(&mut all.actuators.outdoor_damper)),
    ),
    (
        "Heating_Valve",
        Actuator(|all, _| Some(&mut all.actuators.heating_valve)),
    ),
    (
        "Cooling_Valve",
        Actuator(|all, _| Some(&mut all.actuators.cooling_valve)),
    ),
    (
        "Outside_Damper",
        Actuator(|all, _| Some(&mut all.actuators.outdoor_damper)),
    ),
    ("Supply_Fan", Fan),
    ("Supply_Hot_Water", HotWater),
    ("Supply_Chilled_Water", ChilledWater),
];

/// Those of a box and its zone.
pub const OF_A_BOX: &[(&str, Place)] = &[
    (
        "Zone_Air_Temperature_Sensor",
        Sensor(|all, i| zone(all, i).map(|it| &mut it.temperature)),
    ),
    (
        "Supply_Air_Flow_Sensor",
        Sensor(|all, i| zone(all, i).map(|it| &mut it.airflow)),
    ),
    (
        "Supply_Air_Temperature_Sensor__Variable_Air_Volume_Box",
        Sensor(|all, i| zone(all, i).map(|it| &mut it.discharge_air)),
    ),
    (
        "Valve_Position_Command__Reheat_Valve",
        Command(|all, i| all.actuators.reheat_valves.get_mut(i)),
    ),
    (
        "Reheat_Valve",
        Actuator(|all, i| all.actuators.reheat_valves.get_mut(i)),
    ),
    (
        "Damper",
        Actuator(|all, i| all.actuators.box_dampers.get_mut(i)),
    ),
];

fn zone(all: &mut Overrides, number: usize) -> Option<&mut ZoneOverrides> {
    all.zones.get_mut(number)
}

/// Those of the air handler, or of a box.
fn places(of: Option<usize>) -> &'static [(&'static str, Place)] {
    if of.is_some() {
        OF_A_BOX
    } else {
        OF_THE_AIR_HANDLER
    }
}

/// What `name` stands for on the air handler, or on a box, with the name as it is kept here.
pub fn place(of: Option<usize>, name: &str) -> Option<(&'static str, Place)> {
    places(of).iter().find(|(its, _)| *its == name).copied()
}

/// Every name that a fault can be on there.
pub fn names(of: Option<usize>) -> Vec<&'static str> {
    places(of).iter().map(|(name, _)| *name).collect()
}

/// The unit that the plant's table has for the point `name`. What is no point has none.
pub fn unit_of(of: Option<usize>, name: &str) -> Option<Unit> {
    let all = if of.is_some() {
        &BOX_POINTS[..]
    } else {
        &AIR_HANDLER_POINTS[..]
    };
    let point = all.iter().find(|point| point.name == name)?;
    Unit::new(point.unit)
}
