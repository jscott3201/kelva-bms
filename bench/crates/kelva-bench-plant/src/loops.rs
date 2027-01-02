//! The loops as one: from what can be read at the beginning of an inner step to what that step is given.

use crate::air_loop::{Scale, economizer, supply_air_setpoint};
use crate::input::each_zone;
use crate::pi::LoopState;
use crate::{
    Moment, Openings, Period, Plant, Points, Readings, Setpoints, StepInput, Tuning, TuningError,
    ZONES, ZoneControl,
};

/// The controllers of the air handler and the five boxes. They act on readings and never on a true value.
///
/// They go into the closure of [`Plant::advance_to`], so they run once for each inner step, at its beginning. What
/// they keep from one step to the next is all in [`Control`].
///
/// A step that is asked for twice, as after a refused command, gives the same again: no integral moves twice.
///
/// ```
/// use kelva_bench_plant::{DAY_MS, DayType, Loops, Params, Plant, Tuning};
///
/// let (tuning, winter) = (Tuning::default(), DayType::Winter);
/// let mut plant = Plant::new(Params::default(), winter.day(), winter.start(tuning.water))?;
/// let mut loops = Loops::new(tuning, 7, &plant)?;
/// plant.advance_to(DAY_MS / 2, |moment| loops.input(moment))?;
/// assert!(loops.control().fan);
/// assert!((20.5..=24.5).contains(&plant.state().zones[0].temperature));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Loops {
    tuning: Tuning,
    seed: u64,
    /// The design airflow of each box, L/s.
    design_airflows: [f64; ZONES],
    /// The number of the step that was asked for last.
    asked: Option<u64>,
    /// Where the loops stood before it.
    before: Control,
    control: Control,
}

/// What the loops give for an inner step, and all that they keep for the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Control {
    /// The period that the step begins in.
    pub period: Period,
    /// What the loops went by: for each sensor the last number that it gave. So they go on with it while the sensor has
    /// dropped out, and a frozen one repeats it.
    pub readings: Readings,
    /// Whether the fan is commanded on. An override may hold another command: this is what the loops ask for.
    pub fan: bool,
    /// The commands of the 13 actuators, as the loops ask for them.
    pub commands: Openings,
    /// The setpoints of the zones that stand now. At night no loop acts on them.
    pub setpoints: Setpoints,
    /// The setpoint of the supply air, °C. It follows the outdoor air with the fan off too, and stays where it is while
    /// the outdoor air reads as no number.
    pub supply_air_setpoint: f64,
    /// The least opening of the outdoor air damper that stands now, from 0 to 1. It is 0 while nobody is there.
    pub least_outdoor_air: f64,
    /// Whether outdoor air may cool. When it reads too warm for that, its damper stays at its least opening. This too
    /// stays as it is while the outdoor or the return air reads as no number.
    pub economizer: bool,
    /// The loop of the supply air, from -1 to 2, or to 1 while outdoor air may not cool.
    pub supply_air: LoopState,
    /// The loops of each zone and its box.
    pub zones: [ZoneControl; ZONES],
}

impl Loops {
    /// Loops for `plant`, whose noise goes by `seed`. They are at rest, with the setpoints of the moment at which the
    /// plant stands.
    ///
    /// # Errors
    ///
    /// When a number of the tuning is none or out of its range, or two of them do not go together.
    pub fn new(tuning: Tuning, seed: u64, plant: &Plant) -> Result<Self, TuningError> {
        tuning.check()?;
        let moment = plant.moment();
        let readings = Readings::of(moment, seed, &tuning.noise);
        let period = tuning.hours.period(moment.time_of_day_ms);
        // A plant starts with a number for each reading, so the end of the reset is never what stands.
        let setpoint_before = tuning.supply_air_reset[0].supply_air;
        let control = Control::at_rest(&tuning, period, &readings, setpoint_before, true);
        Ok(Self {
            tuning,
            seed,
            design_airflows: plant.params().zones.map(|zone| zone.design_airflow),
            asked: None,
            before: control,
            control,
        })
    }

    /// What the loops go by at a moment of the plant: that of the next step, or the one that stands after the last.
    pub fn readings(&self, moment: Moment<'_>) -> Readings {
        let last = &self.stood(moment).readings;
        Readings::of(moment, self.seed, &self.tuning.noise).or_last(&moment.given.overrides, last)
    }

    /// The row of points at a moment of the plant, as the step before it left them: [`Plant::moment`] gives the one that
    /// stands now.
    ///
    /// A step that was refused was not made, so after it the row is the same as before, whole.
    pub fn points(&self, moment: Moment<'_>) -> Points {
        Points::of(moment, self.stood(moment), &self.readings(moment))
    }

    /// Where the loops stood after the last step that was made before a moment. What they gave for the step of the
    /// moment itself does not count: it may have been refused.
    fn stood(&self, moment: Moment<'_>) -> &Control {
        if self.asked == Some(moment.step) {
            &self.before
        } else {
            &self.control
        }
    }

    /// Where the loops stand after the last step that they were asked for, or at rest before the first. The plant may
    /// have refused that step: [`Loops::points`] goes by the last one that was made.
    pub fn control(&self) -> &Control {
        &self.control
    }

    /// The step of the loops at the beginning of an inner step, and what the plant is given for that step.
    pub fn input(&mut self, moment: Moment<'_>) -> StepInput {
        if self.asked != Some(moment.step) {
            self.asked = Some(moment.step);
            self.before = self.control;
        }
        let (tuning, readings) = (&self.tuning, self.readings(moment));
        let period = tuning.hours.period(moment.time_of_day_ms);
        self.control = self
            .before
            .after(tuning, &self.design_airflows, period, &readings);
        StepInput::new(self.control.fan, self.control.commands, tuning.water)
    }
}

impl Control {
    /// No loop runs: everything is shut, and every output and integral is 0. The setpoints stand all the same, and
    /// which way the economizer is. `setpoint_before` and `economizer_before` are how those of the supply air stood in
    /// the step before.
    fn at_rest(
        tuning: &Tuning,
        period: Period,
        readings: &Readings,
        setpoint_before: f64,
        economizer_before: bool,
    ) -> Self {
        Self {
            period,
            readings: *readings,
            fan: false,
            commands: Openings::CLOSED,
            setpoints: match period {
                Period::Night => tuning.night,
                Period::MorningStart | Period::Occupied => tuning.occupied,
            },
            supply_air_setpoint: supply_air_setpoint(
                &tuning.supply_air_reset,
                readings.outdoor_air,
                setpoint_before,
            ),
            least_outdoor_air: match period {
                Period::Occupied => tuning.least_outdoor_air,
                Period::Night | Period::MorningStart => 0.0,
            },
            economizer: economizer(economizer_before, readings, tuning.economizer_hysteresis),
            supply_air: LoopState::AT_REST,
            zones: [ZoneControl::AT_REST; ZONES],
        }
    }

    /// One step. The loops run while the fan is commanded on and reads as running. In any other step they are at
    /// rest, so a fan that does not prove shuts the coils, and the morning begins without anything of the evening.
    ///
    /// The zones come first, each with its airflow setpoint and its flow loop, and then the supply air. All of them go
    /// by the same readings.
    fn after(
        &self,
        tuning: &Tuning,
        design_airflows: &[f64; ZONES],
        period: Period,
        readings: &Readings,
    ) -> Self {
        let fan = period != Period::Night;
        let (setpoint, economizer) = (self.supply_air_setpoint, self.economizer);
        let at_rest = Self {
            fan,
            ..Self::at_rest(tuning, period, readings, setpoint, economizer)
        };
        if !(fan && readings.fan_status) {
            return at_rest;
        }
        let zones = each_zone(|i| {
            self.zones[i].after(
                tuning,
                &at_rest.setpoints,
                &readings.zones[i],
                design_airflows[i],
            )
        });
        let scale = |it: &Self| Scale::new(tuning.idle_band, it.economizer, it.least_outdoor_air);
        let (stood_in, now) = (scale(self), scale(&at_rest));
        let too_warm = readings.supply_air - at_rest.supply_air_setpoint;
        let supply_air = now.step(&stood_in, &self.supply_air, tuning, too_warm);
        let opened = now.opened(supply_air.output);
        Self {
            commands: Openings {
                outdoor_damper: opened.outdoor_damper,
                heating_valve: opened.heating_valve,
                cooling_valve: opened.cooling_valve,
                box_dampers: zones.map(|(_, damper)| damper),
                reheat_valves: zones.map(|(zone, _)| zone.heating.output),
            },
            supply_air,
            zones: zones.map(|(zone, _)| zone),
            ..at_rest
        }
    }
}
