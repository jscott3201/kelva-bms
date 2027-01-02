//! The point table: what the plant serves, by the names and in the units of the library's point dictionaries.
//!
//! There are 62 points: [`AIR_HANDLER_POINTS`] once, and [`BOX_POINTS`] for each of the five boxes with its zone. A name
//! and a unit stand in these tables and nowhere else. A test holds them against the dictionaries at the pinned commit of
//! the library, because the crate itself has no dependency.
//!
//! Commands, setpoints, outputs of loops, the occupancy and the operating state are those of the step that was made
//! last. Readings and positions are those at its end. So no row has the commands of one period and the occupancy of the
//! next. Before the first step every loop is at rest.

use crate::input::each_zone;
use crate::operating_state::operating_state;
use crate::{
    Control, Moment, Openings, Overrides, Period, Readings, SensorOverrides, State, ZONES,
};

/// The value of a point, of one of the kinds that the dictionaries have.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    /// A number in the unit of the point.
    Real(f64),
    /// On or off, or occupied or not.
    Bool(bool),
    /// The operating state, from 1 to 5.
    Int(u8),
}

/// A row of a table: what is known of a point without its value.
#[derive(Clone, Copy, Debug)]
pub struct Point {
    /// The name that the dictionary of its equipment has for it.
    pub name: &'static str,
    /// The unit that the dictionary has for it: `°C`, `L/s`, `%` from 0 to 100, `bool`, or `1` for a number without one.
    pub unit: &'static str,
    /// Whether the name is our own, because no dictionary at the pinned commit has the point.
    pub name_is_ours: bool,
    /// The value, and for a point of a box the number of the box.
    read: fn(&Served<'_>, usize) -> Option<Value>,
}

/// The 12 points of the air handler.
pub static AIR_HANDLER_POINTS: [Point; 12] = [
    Point::new("Start_Stop_Command__Supply_Fan", "bool", |it, _| on(it.fan)),
    Point::new("Fan_On_Off_Status__Supply_Fan", "bool", |it, _| {
        on(it.readings.fan_status)
    }),
    Point::new("Valve_Position_Command__Heating_Valve", "%", |it, _| {
        percent(it.commands.heating_valve)
    }),
    Point::new("Valve_Position_Command__Cooling_Valve", "%", |it, _| {
        percent(it.commands.cooling_valve)
    }),
    Point::new("Damper_Position_Command__Outside_Damper", "%", |it, _| {
        percent(it.commands.outdoor_damper)
    }),
    Point::new("Supply_Air_Temperature_Sensor", "°C", |it, _| {
        read(it.readings.supply_air, &it.on.supply_air)
    }),
    Point::new("Mixed_Air_Temperature_Sensor", "°C", |it, _| {
        read(it.readings.mixed_air, &it.on.mixed_air)
    }),
    Point::new("Return_Air_Temperature_Sensor", "°C", |it, _| {
        read(it.readings.return_air, &it.on.return_air)
    }),
    Point::new("Outside_Air_Temperature_Sensor", "°C", |it, _| {
        read(it.readings.outdoor_air, &it.on.outdoor_air)
    }),
    Point::new("Supply_Air_Temperature_Setpoint", "°C", |it, _| {
        real(it.control.supply_air_setpoint)
    }),
    Point::new("Operating_Mode_Status", "1", |it, _| {
        Some(Value::Int(it.operating_state()))
    }),
    Point::new("Occupancy_Command", "bool", |it, _| {
        on(it.control.period == Period::Occupied)
    }),
];

/// The 10 points of a box and its zone.
pub static BOX_POINTS: [Point; 10] = [
    Point::new("Zone_Air_Temperature_Sensor", "°C", |it, i| {
        read(
            it.readings.zones[i].temperature,
            &it.on.zones[i].temperature,
        )
    }),
    Point::new("Heating_Zone_Air_Temperature_Setpoint", "°C", |it, _| {
        real(it.control.setpoints.heating)
    }),
    Point::new("Cooling_Zone_Air_Temperature_Setpoint", "°C", |it, _| {
        real(it.control.setpoints.cooling)
    }),
    Point {
        name_is_ours: true,
        ..Point::new("Heating_Demand_Sensor", "%", |it, i| {
            percent(it.control.zones[i].heating.output)
        })
    },
    Point::new("Cooling_Demand_Sensor", "%", |it, i| {
        percent(it.control.zones[i].cooling.output)
    }),
    Point::new("Supply_Air_Flow_Sensor", "L/s", |it, i| {
        read(it.readings.zones[i].airflow, &it.on.zones[i].airflow)
    }),
    Point::new("Supply_Air_Flow_Setpoint", "L/s", |it, i| {
        real(it.control.zones[i].airflow_setpoint)
    }),
    Point::new("Damper_Position_Sensor__Damper", "%", |it, i| {
        percent(it.state.positions.box_dampers[i])
    }),
    Point::new("Valve_Position_Command__Reheat_Valve", "%", |it, i| {
        percent(it.commands.reheat_valves[i])
    }),
    Point::new(
        "Supply_Air_Temperature_Sensor__Variable_Air_Volume_Box",
        "°C",
        |it, i| {
            read(
                it.readings.zones[i].discharge_air,
                &it.on.zones[i].discharge_air,
            )
        },
    ),
];

impl Point {
    const fn new(
        name: &'static str,
        unit: &'static str,
        read: fn(&Served<'_>, usize) -> Option<Value>,
    ) -> Self {
        Self {
            name,
            unit,
            name_is_ours: false,
            read,
        }
    }
}

fn real(value: f64) -> Option<Value> {
    Some(Value::Real(value))
}

fn on(value: bool) -> Option<Value> {
    Some(Value::Bool(value))
}

/// What is from 0 to 1 in the plant.
fn percent(part: f64) -> Option<Value> {
    real(100.0 * part)
}

/// What a sensor reads. While it has dropped out there is no value, and nothing stands in its place.
fn read(reading: f64, on: &SensorOverrides) -> Option<Value> {
    if on.gives_nothing() {
        None
    } else {
        real(reading)
    }
}

/// Where the values of a row come from.
struct Served<'a> {
    /// The command of the fan, a held one included.
    fan: bool,
    /// The commands of the actuators, held ones included.
    commands: Openings,
    on: &'a Overrides,
    state: &'a State,
    control: &'a Control,
    readings: &'a Readings,
}

impl Served<'_> {
    fn operating_state(&self) -> u8 {
        let proven = self.fan && self.readings.fan_status;
        operating_state(proven, &self.commands, self.control.least_outdoor_air)
    }
}

/// One value for each of the 62 points, all of one moment. None is a sensor that has dropped out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Points {
    /// Those of the air handler, in the order of [`AIR_HANDLER_POINTS`].
    pub air_handler: [Option<Value>; AIR_HANDLER_POINTS.len()],
    /// Those of each box and its zone, in the order of [`BOX_POINTS`].
    pub boxes: [[Option<Value>; BOX_POINTS.len()]; ZONES],
}

impl Points {
    /// The row at `moment`. `control` is where the loops stood after the step before it, and `readings` what they go by
    /// now.
    pub(crate) fn of(moment: Moment<'_>, control: &Control, readings: &Readings) -> Self {
        let served = Served {
            fan: moment.given.served_fan(),
            commands: moment.given.served_commands(),
            on: &moment.given.overrides,
            state: moment.state,
            control,
            readings,
        };
        Self {
            air_handler: AIR_HANDLER_POINTS
                .each_ref()
                .map(|point| (point.read)(&served, 0)),
            boxes: each_zone(|i| BOX_POINTS.each_ref().map(|point| (point.read)(&served, i))),
        }
    }

    /// Every point with its value, and the number of its box from 0 on: first those of the air handler, which have none,
    /// and then those of each box.
    pub fn iter(&self) -> impl Iterator<Item = (Option<usize>, &'static Point, Option<Value>)> {
        let of_the_air_handler = AIR_HANDLER_POINTS.iter().zip(self.air_handler);
        let of_the_boxes = self.boxes.iter().enumerate().flat_map(|(i, values)| {
            let of_a_box = BOX_POINTS.iter().zip(*values);
            of_a_box.map(move |(point, value)| (Some(i), point, value))
        });
        of_the_air_handler
            .map(|(point, value)| (None, point, value))
            .chain(of_the_boxes)
    }
}
