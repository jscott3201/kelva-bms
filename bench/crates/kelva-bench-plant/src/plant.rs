//! The plant: its time, its inner steps, and where the commands of a step are asked for.

use crate::balance::{Given, Rises};
use crate::day::at;
use crate::input::each_zone;
use crate::{
    AdvanceError, DAY_MS, Day, Openings, Params, STEP_MS, SetupError, Start, State, StepInput,
    lagged,
};

/// One air handler and five boxes with their zones, which move only when they are told to.
///
/// The same parameters, day, start and input of each step give the same bytes, however the calls are spaced. Nothing
/// is saved anywhere: a plant that is made again from the same start runs the same again. A clone goes on by itself
/// from where its original stood.
///
/// ```
/// use kelva_bench_plant::{Day, Openings, Params, Plant, Start, StepInput, Water};
///
/// let water = Water { hot: 60.0, chilled: 7.0 };
/// let day = Day { outdoor_air: [5.0; 24], gains: [1.5; 24] };
/// let start = Start {
///     time_of_day_ms: 0,
///     fan: 0.0,
///     positions: Openings::CLOSED,
///     water,
///     zone_temperatures: [20.0; 5],
/// };
/// let mut plant = Plant::new(Params::default(), day, start)?;
/// assert_eq!(plant.state().return_air, 20.0);
///
/// // A loop keeps what it needs from one inner step to the next, as the valve of this one between 20.5 and 21.5 °C.
/// let mut reheat = 0.0;
/// plant.advance_to(3_600_000, |moment| {
///     match moment.state.zones[0].temperature {
///         cold if cold < 20.5 => reheat = 1.0,
///         warm if warm > 21.5 => reheat = 0.0,
///         _ => {}
///     }
///     let commands = Openings {
///         box_dampers: [0.4; 5],
///         reheat_valves: [reheat; 5],
///         ..Openings::CLOSED
///     };
///     StepInput::new(true, commands, water)
/// })?;
/// assert!(plant.state().fan_status());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Plant {
    params: Params,
    day: Day,
    /// The time of day at the start, in milliseconds since midnight.
    started_ms: u64,
    /// How many inner steps are done.
    steps: u64,
    /// The time that the plant was moved to, from its start. The steps that are done end at it or less than one step
    /// before.
    stands_at_ms: u64,
    rises: Rises,
    /// Where the 13 actuators would be if none had a floor. Their lags go on from here.
    underneath: Openings,
    state: State,
    /// What the last step that was made was given. A step that is refused was not made, and leaves nothing here.
    given: StepInput,
}

/// What stands when the commands of an inner step are asked for.
#[derive(Clone, Copy, Debug)]
pub struct Moment<'a> {
    /// Everything that can be read, at the beginning of the step.
    pub state: &'a State,
    /// What the step before was given, which led to that state: its overrides of the sensors hold for what is read now.
    /// Before the first step that is a fan that is off, everything shut, and no override.
    pub given: &'a StepInput,
    /// The number of the step: how many are done, so 0 at the start.
    pub step: u64,
    /// The time of day at the beginning of the step, in whole milliseconds since midnight.
    pub time_of_day_ms: u64,
}

impl Plant {
    /// A plant that stands at its start. Every value can be read, and comes from the same balances as after a step.
    ///
    /// Each coil has the rise of temperature that it would have in the end at the positions and the water of the
    /// start, and within its limits.
    ///
    /// # Errors
    ///
    /// When a parameter breaks a balance, the fan is too slow, or a value of the day or the start is no number or out
    /// of its range.
    pub fn new(params: Params, day: Day, start: Start) -> Result<Self, SetupError> {
        params.check()?;
        day.check().map_err(SetupError::Day)?;
        start.check().map_err(SetupError::Start)?;
        let Start {
            time_of_day_ms,
            fan,
            positions,
            water,
            zone_temperatures: temperatures,
        } = start;
        if time_of_day_ms >= DAY_MS {
            return Err(SetupError::TimeOfDay { ms: time_of_day_ms });
        }
        let given = Given {
            outdoor_air: at(&day.outdoor_air, time_of_day_ms),
            gains: at(&day.gains, time_of_day_ms),
            water,
            fan,
            positions,
            temperatures,
        };
        let mut rises = Rises::NONE;
        // With no time constant each coil is at once where it would be in the end.
        let state = given.balanced(&params, &mut rises, 0.0);
        Ok(Self {
            params,
            day,
            started_ms: time_of_day_ms,
            steps: 0,
            stands_at_ms: 0,
            rises,
            underneath: positions,
            state,
            given: StepInput::new(false, Openings::CLOSED, water),
        })
    }

    /// The parameters that the plant was made from, all of them checked.
    pub(crate) fn params(&self) -> &Params {
        &self.params
    }

    /// Everything that can be read, after the last inner step that was done.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// What the commands of the next inner step will be asked for with.
    pub fn moment(&self) -> Moment<'_> {
        Moment {
            state: &self.state,
            given: &self.given,
            step: self.steps,
            time_of_day_ms: self.time_of_day_ms(),
        }
    }

    /// Moves the plant to `until_ms`, in whole milliseconds from its start: does each inner step that has ended by
    /// then. The rest of the time waits for the next call. The same time again does nothing.
    ///
    /// One call computes every step up to its time, and has no upper bound of its own. So the caller bounds the time.
    ///
    /// `input` is asked once for each step, at its beginning, and may keep what it needs for the next. The loops of a
    /// controller go there, and not between two calls: then the steps that they see do not depend on how the calls
    /// are spaced.
    ///
    /// # Errors
    ///
    /// An earlier time than the plant stands at is refused, and nothing is asked.
    ///
    /// The commands and the water that a step is given are checked as if it had no override, so a wrong number is
    /// refused also where an override hides it. The water that the coils get is checked too. When a command or a water
    /// temperature is refused, the plant stands at the end of the last step that was done, or at the time of the call
    /// before when no step was. What the refused step was given counts for nothing, its overrides included. The next
    /// call asks again for the same number. So `input` sees that number twice, and whatever it keeps has to bear that.
    pub fn advance_to(
        &mut self,
        until_ms: u64,
        mut input: impl FnMut(Moment<'_>) -> StepInput,
    ) -> Result<(), AdvanceError> {
        if until_ms < self.stands_at_ms {
            return Err(AdvanceError::Earlier {
                stands_at_ms: self.stands_at_ms,
                until_ms,
            });
        }
        while until_ms - self.steps * STEP_MS >= STEP_MS {
            let asked = input(self.moment());
            let step = self.steps;
            let refused = |of| AdvanceError::Command { step, of };
            // What is served needs no check of its own: a command can only be held at one that is taken.
            asked.commands.check().map_err(refused)?;
            let refused = |of| AdvanceError::Water { step, of };
            asked.water.check().map_err(refused)?;
            asked.water_of_the_coils().check().map_err(refused)?;
            self.step(&asked);
        }
        self.stands_at_ms = until_ms;
        Ok(())
    }

    fn time_of_day_ms(&self) -> u64 {
        // The steps that are done end at a time that a caller gave as a `u64`, so the product has room. The sum has
        // it after the remainder.
        (self.started_ms + self.steps * STEP_MS % DAY_MS) % DAY_MS
    }

    /// One inner step, with input that was checked.
    fn step(&mut self, input: &StepInput) {
        let (params, before) = (&self.params, &self.state);
        let temperatures = each_zone(|i| {
            params.zones[i].after_a_step(&before.zones[i], before.outdoor_air, params.air_heat)
        });
        let commanded = if input.served_fan() { 1.0 } else { 0.0 };
        let fan = if input.overrides.fan.stopped {
            0.0
        } else {
            lagged(before.fan, commanded, params.fan_s)
        };
        let (actuators, commands) = (&input.overrides.actuators, input.served_commands());
        self.underneath = actuators.underneath(&self.underneath.moved_toward(&commands, params));
        self.steps += 1;
        self.stands_at_ms = self.steps * STEP_MS;
        let time_of_day_ms = self.time_of_day_ms();
        let given = Given {
            outdoor_air: at(&self.day.outdoor_air, time_of_day_ms),
            gains: at(&self.day.gains, time_of_day_ms),
            water: input.water_of_the_coils(),
            fan,
            positions: actuators.positions(&self.underneath),
            temperatures,
        };
        self.state = given.balanced(&self.params, &mut self.rises, self.params.coil_s);
        self.given = *input;
    }
}
