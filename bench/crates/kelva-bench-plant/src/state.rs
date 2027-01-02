//! What can be read from the plant.

use crate::{Openings, ZONES};

/// Everything that can be read from the plant at one moment: the end of its last inner step, or the start.
///
/// Each value is what the balances of that moment give, and no reading of a sensor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// The temperature of the outdoor air, °C.
    pub outdoor_air: f64,
    /// The temperature of the return air, °C: the mean of the zones, weighted by what each damper lets through.
    pub return_air: f64,
    /// The temperature of the mixed air, °C, which enters the heating coil.
    pub mixed_air: f64,
    /// The heating coil. Its leaving air enters the cooling coil.
    pub heating: Coil,
    /// The cooling coil. Its leaving air enters the fan.
    pub cooling: Coil,
    /// The temperature of the supply air behind the fan, °C, which enters each box.
    pub supply_air: f64,
    /// The airflow of the air handler, L/s: the sum of the five boxes.
    pub airflow: f64,
    /// The state of the fan, from 0 (it stands) to 1 (it runs at full speed). A fan that is switched off only comes
    /// nearer to 0, so "is there any airflow" is no question to ask of it. Ask [`State::fan_status`]. Only one that an
    /// override stops is at 0 at once ([`crate::FanOverrides::stopped`]).
    pub fan: f64,
    /// The heat that the fan gives to the air, kW.
    pub fan_heat: f64,
    /// Where the 13 actuators are, which is not where they are commanded to. One that is stuck or that has a floor is
    /// where that holds it.
    pub positions: Openings,
    /// The zones, each with its box.
    pub zones: [Zone; ZONES],
}

impl State {
    /// Whether the fan runs, as its contact tells: from half of its state on. An override may make the status read
    /// otherwise ([`crate::FanOverrides::status`]), and then [`crate::Readings::fan_status`] does.
    pub fn fan_status(&self) -> bool {
        self.fan >= 0.5
    }
}

/// One zone and its VAV box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    /// The temperature of the zone, °C.
    pub temperature: f64,
    /// The airflow of the box, L/s.
    pub airflow: f64,
    /// The heat that people, light and equipment give to the zone, kW.
    pub gains: f64,
    /// The reheat coil of the box. Its leaving air is the discharge air, which enters the zone.
    pub reheat: Coil,
}

/// What a coil does to the air.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coil {
    /// The temperature of the air that leaves the coil, °C. It is always between the entering air and the water.
    pub leaving_air: f64,
    /// The heat that the coil gives to the air, kW. Below 0 it takes heat out.
    pub heat: f64,
    /// Which limit holds the coil back.
    pub limit: Limit,
}

/// What holds a coil back from the rise of temperature that its valve and its water ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    /// Nothing does.
    None,
    /// The coil gives, or takes, all the heat that it can.
    Capacity,
    /// The leaving air would be past the water, or the coil would still move the air away from the water. The leaving
    /// air is as warm as the water then, or as the entering air.
    Water,
}
