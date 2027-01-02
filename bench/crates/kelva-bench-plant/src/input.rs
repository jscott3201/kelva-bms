//! What the plant is given: where it starts, and the commands and the water of each inner step.

use crate::refusal::{OutOfRange, opening, temperature};
use crate::{ActuatorOverrides, Overrides, Params, ZONES, lagged};

/// How far each damper and each valve is open, from 0 (closed) to 1 (fully open).
///
/// The same 13 are the commands of a step ([`StepInput::commands`]) and the actual positions
/// ([`crate::State::positions`]). With another type than a number it is that for each of them, such as their overrides
/// ([`Overrides::actuators`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Openings<T = f64> {
    /// The outdoor air damper: the part of the mixed air that comes from outdoors.
    pub outdoor_damper: T,
    /// The valve of the heating coil.
    pub heating_valve: T,
    /// The valve of the cooling coil.
    pub cooling_valve: T,
    /// The damper of each box.
    pub box_dampers: [T; ZONES],
    /// The reheat valve of each box.
    pub reheat_valves: [T; ZONES],
}

impl<T> Openings<T> {
    /// What `of` makes of each actuator's number in `numbers` and of what it has here.
    fn each(&self, numbers: &Openings, of: impl Fn(&T, f64) -> f64) -> Openings {
        Openings {
            outdoor_damper: of(&self.outdoor_damper, numbers.outdoor_damper),
            heating_valve: of(&self.heating_valve, numbers.heating_valve),
            cooling_valve: of(&self.cooling_valve, numbers.cooling_valve),
            box_dampers: each_zone(|i| of(&self.box_dampers[i], numbers.box_dampers[i])),
            reheat_valves: each_zone(|i| of(&self.reheat_valves[i], numbers.reheat_valves[i])),
        }
    }
}

impl Openings<ActuatorOverrides> {
    /// The commands that are served, when `given` are those that were given.
    pub(crate) fn served(&self, given: &Openings) -> Openings {
        self.each(given, ActuatorOverrides::served)
    }

    /// Where the actuators are, without a floor, when their lags bring them to `lagged`.
    pub(crate) fn underneath(&self, lagged: &Openings) -> Openings {
        self.each(lagged, ActuatorOverrides::underneath)
    }

    /// Where the actuators are, when they are at `underneath` without a floor.
    pub(crate) fn positions(&self, underneath: &Openings) -> Openings {
        self.each(underneath, ActuatorOverrides::position)
    }
}

impl Openings {
    /// Every damper and every valve closed.
    pub const CLOSED: Self = Self {
        outdoor_damper: 0.0,
        heating_valve: 0.0,
        cooling_valve: 0.0,
        box_dampers: [0.0; ZONES],
        reheat_valves: [0.0; ZONES],
    };

    /// Where the 13 actuators are at the end of an inner step that they began here, each with its lag.
    pub(crate) fn moved_toward(&self, commands: &Self, params: &Params) -> Self {
        let dampers = (self.box_dampers, commands.box_dampers);
        let valves = (self.reheat_valves, commands.reheat_valves);
        Self {
            outdoor_damper: lagged(
                self.outdoor_damper,
                commands.outdoor_damper,
                params.outdoor_damper_s,
            ),
            heating_valve: lagged(self.heating_valve, commands.heating_valve, params.valve_s),
            cooling_valve: lagged(self.cooling_valve, commands.cooling_valve, params.valve_s),
            box_dampers: each_zone(|i| lagged(dampers.0[i], dampers.1[i], params.box_damper_s)),
            reheat_valves: each_zone(|i| lagged(valves.0[i], valves.1[i], params.valve_s)),
        }
    }

    /// Refuses an opening that is no number or outside 0 to 1, the first in the order of the fields.
    pub(crate) fn check(&self) -> Result<(), OutOfRange> {
        opening("outdoor air damper", None, self.outdoor_damper)?;
        opening("heating valve", None, self.heating_valve)?;
        opening("cooling valve", None, self.cooling_valve)?;
        for (i, &damper) in self.box_dampers.iter().enumerate() {
            opening("box damper", Some(i), damper)?;
        }
        for (i, &valve) in self.reheat_valves.iter().enumerate() {
            opening("reheat valve", Some(i), valve)?;
        }
        Ok(())
    }
}

/// The temperatures of the water, °C, each from -273.15 to 1,000. The heating coil and the five reheat coils share
/// the hot water.
///
/// Nothing says that the hot water is the warmer one: a coil moves the air toward its water, whichever way that is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Water {
    /// The water of the heating coil and of the reheat coils.
    pub hot: f64,
    /// The water of the cooling coil.
    pub chilled: f64,
}

impl Water {
    /// Refuses water that the plant does not take, the hot one first. Every step makes this check of the water that it is
    /// given, and of the water that the coils get with its overrides. So who has the water of many steps can ask it for
    /// each of them before the first one runs.
    ///
    /// # Errors
    ///
    /// When a temperature is no number, below -273.15 °C or above 1,000 °C.
    pub fn check(&self) -> Result<(), OutOfRange> {
        temperature("hot water", None, self.hot)?;
        temperature("chilled water", None, self.chilled)
    }
}

/// What the plant is given for one inner step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepInput {
    /// Whether the fan is commanded on.
    pub fan: bool,
    /// Where the 13 actuators are commanded to.
    pub commands: Openings,
    /// The water that is given. The coils have it unless an override gives them another.
    pub water: Water,
    /// The faults of this step. They go before the fields above, which are checked all the same, as if there were no
    /// override: a wrong number under one still refuses the step ([`crate::Plant::advance_to`]).
    pub overrides: Overrides,
}

impl StepInput {
    /// What a step is given when nothing but the commands and the water is asked of it: it has no override.
    pub fn new(fan: bool, commands: Openings, water: Water) -> Self {
        Self {
            fan,
            commands,
            water,
            overrides: Overrides::default(),
        }
    }

    /// The command of the fan as it is served: a held one when it is held.
    pub(crate) fn served_fan(&self) -> bool {
        self.overrides.fan.held.unwrap_or(self.fan)
    }

    /// The commands of the actuators as they are served: a held one where it is held.
    pub(crate) fn served_commands(&self) -> Openings {
        self.overrides.actuators.served(&self.commands)
    }

    /// The water that the coils have in the step.
    pub(crate) fn water_of_the_coils(&self) -> Water {
        Water {
            hot: self.overrides.hot_water.of(self.water.hot),
            chilled: self.overrides.chilled_water.of(self.water.chilled),
        }
    }
}

/// Where the plant stands when it is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Start {
    /// The time of day, in whole milliseconds since midnight, below [`crate::DAY_MS`].
    pub time_of_day_ms: u64,
    /// The state of the fan, from 0 to 1.
    pub fan: f64,
    /// Where the 13 actuators are.
    pub positions: Openings,
    /// The water that the coils have had for long: each coil starts with the rise of temperature that its valve and
    /// this water give in the end.
    pub water: Water,
    /// The temperature of each zone, °C, from -273.15 to 1,000.
    pub zone_temperatures: [f64; ZONES],
}

impl Start {
    /// Everything but the time of day.
    pub(crate) fn check(&self) -> Result<(), OutOfRange> {
        opening("state of the fan", None, self.fan)?;
        self.positions.check()?;
        self.water.check()?;
        for (i, &zone) in self.zone_temperatures.iter().enumerate() {
            temperature("zone", Some(i), zone)?;
        }
        Ok(())
    }
}

/// One value for each zone. `value` gets the number of the zone, which is a place in every array of [`ZONES`] values,
/// so an index with it does not panic.
pub(crate) fn each_zone<T>(value: impl FnMut(usize) -> T) -> [T; ZONES] {
    core::array::from_fn(value)
}
