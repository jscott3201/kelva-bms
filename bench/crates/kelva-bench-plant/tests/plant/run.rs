//! A plant that runs with its loops, one step at a time, with the overrides that a test gives to each.

use kelva_bench_plant::{
    ActuatorOverrides, AdvanceError, Control, DayType, Loops, Openings, Overrides, Params, Plant,
    Points, STEP_MS, SensorOverrides, Start, StepInput, Tuning, Value, noise,
};

use crate::made_up::HOUR_MS;
use crate::sensors::{by_number, true_values};

pub const SEED: u64 = 7;

/// The defaults from midnight on.
#[derive(Clone)]
pub struct Run {
    pub plant: Plant,
    pub loops: Loops,
}

impl Run {
    pub fn of(day_type: DayType) -> Self {
        Self::starting_at(day_type, 0)
    }

    /// The same building at another time of day, where nothing has run yet.
    pub fn starting_at(day_type: DayType, time_of_day_ms: u64) -> Self {
        let tuning = Tuning::default();
        let start = Start {
            time_of_day_ms,
            ..day_type.start(tuning.water)
        };
        let plant = Plant::new(Params::default(), day_type.day(), start).unwrap();
        let loops = Loops::new(tuning, SEED, &plant).unwrap();
        Self { plant, loops }
    }

    /// The same, `hour` hours after midnight without an override, which may be a part of one.
    pub fn at(day_type: DayType, hour: f64) -> Self {
        let mut run = Self::of(day_type);
        run.until((hour * HOUR_MS as f64) as u64);
        run
    }

    /// Goes on without an override.
    pub fn until(&mut self, until_ms: u64) {
        let Self { plant, loops } = self;
        plant
            .advance_to(until_ms, |moment| loops.input(moment))
            .unwrap();
    }

    /// The next step with these overrides, and the row at its end.
    pub fn step(&mut self, overrides: Overrides) -> Points {
        self.step_with(|input| input.overrides = overrides).unwrap();
        self.row()
    }

    /// The next step with what `change` makes of the input that the loops give. It may be refused.
    pub fn step_with(&mut self, change: impl Fn(&mut StepInput)) -> Result<(), AdvanceError> {
        let Self { plant, loops } = self;
        let until_ms = (plant.moment().step + 1) * STEP_MS;
        plant.advance_to(until_ms, |moment| {
            let mut input = loops.input(moment);
            change(&mut input);
            input
        })
    }

    pub fn row(&self) -> Points {
        self.loops.points(self.plant.moment())
    }

    /// What the loops go by now, in the order of the numbers of the 19 sensors.
    pub fn readings(&self) -> Vec<f64> {
        by_number(&self.loops.readings(self.plant.moment()))
    }

    /// What each of the 19 sensors reads now without an override.
    pub fn own_readings(&self) -> Vec<f64> {
        let all = self.sums().into_iter().enumerate();
        all.map(|(sensor, sum)| reading_of(sensor, sum)).collect()
    }

    /// What is true of each of the 19 now with its own noise, which for an airflow may be below 0.
    pub fn sums(&self) -> Vec<f64> {
        let moment = self.plant.moment();
        let of = true_values(moment.state, &Tuning::default().noise);
        let sum = |(signal, (value, size))| value + size * noise(SEED, signal, moment.step);
        (0..).zip(of).map(sum).collect()
    }

    pub fn control(&self) -> &Control {
        self.loops.control()
    }
}

/// What sensor number `sensor` reads when everything on it adds up to `sum`: an airflow reads 0 at least.
pub fn reading_of(sensor: usize, sum: f64) -> f64 {
    if let 9..14 = sensor {
        sum.max(0.0)
    } else {
        sum
    }
}

/// The value of a point of the air handler, or of a box.
#[track_caller]
pub fn value(row: &Points, of: Option<usize>, name: &str) -> Option<Value> {
    let mut found = row.iter().filter(|it| it.0 == of && it.1.name == name);
    found.next().unwrap().2
}

/// The same of a point that is a number.
#[track_caller]
pub fn real(row: &Points, of: Option<usize>, name: &str) -> f64 {
    match value(row, of, name) {
        Some(Value::Real(value)) => value,
        other => panic!("{name}: {other:?}"),
    }
}

/// The names of the points whose values differ between two rows, each with the number of its box.
pub fn differ(one: &Points, other: &Points) -> Vec<(Option<usize>, &'static str)> {
    let both = one.iter().zip(other.iter());
    both.filter(|(one, other)| one.2 != other.2)
        .map(|(it, _)| (it.0, it.1.name))
        .collect()
}

/// The box and the name of the point of sensor number `sensor`, of 19.
pub fn point_of(sensor: usize) -> (Option<usize>, &'static str) {
    match sensor {
        0 => (None, "Outside_Air_Temperature_Sensor"),
        1 => (None, "Return_Air_Temperature_Sensor"),
        2 => (None, "Mixed_Air_Temperature_Sensor"),
        3 => (None, "Supply_Air_Temperature_Sensor"),
        4..9 => (Some(sensor - 4), "Zone_Air_Temperature_Sensor"),
        9..14 => (Some(sensor - 9), "Supply_Air_Flow_Sensor"),
        _ => (
            Some(sensor - 14),
            "Supply_Air_Temperature_Sensor__Variable_Air_Volume_Box",
        ),
    }
}

/// The place of sensor number `sensor` among the overrides.
pub fn place_of_sensor(all: &mut Overrides, sensor: usize) -> &mut SensorOverrides {
    match sensor {
        0 => &mut all.outdoor_air,
        1 => &mut all.return_air,
        2 => &mut all.mixed_air,
        3 => &mut all.supply_air,
        4..9 => &mut all.zones[sensor - 4].temperature,
        9..14 => &mut all.zones[sensor - 9].airflow,
        _ => &mut all.zones[sensor - 14].discharge_air,
    }
}

/// The overrides of a step in which sensor number `sensor` has these and nothing else has any.
pub fn on_sensor(sensor: usize, its: SensorOverrides) -> Overrides {
    let mut all = Overrides::default();
    *place_of_sensor(&mut all, sensor) = its;
    all
}

/// The 13 in one order: outdoor air damper, heating and cooling valve, box dampers, reheat valves.
pub fn of_13(openings: &Openings) -> [f64; 13] {
    let mut all = [0.0; 13];
    all[0] = openings.outdoor_damper;
    all[1] = openings.heating_valve;
    all[2] = openings.cooling_valve;
    all[3..8].copy_from_slice(&openings.box_dampers);
    all[8..].copy_from_slice(&openings.reheat_valves);
    all
}

/// The place of actuator number `actuator` among something for each of the 13.
pub fn place_of<T>(all: &mut Openings<T>, actuator: usize) -> &mut T {
    match actuator {
        0 => &mut all.outdoor_damper,
        1 => &mut all.heating_valve,
        2 => &mut all.cooling_valve,
        3..8 => &mut all.box_dampers[actuator - 3],
        _ => &mut all.reheat_valves[actuator - 8],
    }
}

/// The point of the command of actuator number `actuator`. That of a box damper is none.
pub fn command_of(actuator: usize) -> Option<(Option<usize>, &'static str)> {
    match actuator {
        0 => Some((None, "Damper_Position_Command__Outside_Damper")),
        1 => Some((None, "Valve_Position_Command__Heating_Valve")),
        2 => Some((None, "Valve_Position_Command__Cooling_Valve")),
        3..8 => None,
        _ => Some((Some(actuator - 8), "Valve_Position_Command__Reheat_Valve")),
    }
}

/// The overrides of a step in which actuator number `actuator` has these and nothing else has any.
pub fn on_actuator(actuator: usize, its: ActuatorOverrides) -> Overrides {
    let mut all = Overrides::default();
    *place_of(&mut all.actuators, actuator) = its;
    all
}
