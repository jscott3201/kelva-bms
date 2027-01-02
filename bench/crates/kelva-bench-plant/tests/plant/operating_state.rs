//! The operating state, row by row and by what stands beside it.

use kelva_bench_plant::{
    ActuatorOverrides, DayType, FanOverrides, Openings, Overrides, Points, StepInput, Tuning, Value,
};

use crate::made_up::{ByHand, HOUR_MS, WATER, tuning};
use crate::run::{Run, real, value};

fn state_of(row: &Points) -> Option<Value> {
    value(row, None, "Operating_Mode_Status")
}

/// The state that is served beside these commands, with the fan on and proven, at an hour that has its least opening.
fn beside(
    tuning: Tuning,
    hour: u64,
    [heating_valve, cooling_valve, outdoor_damper]: [f64; 3],
) -> [Option<Value>; 4] {
    let mut by_hand = ByHand::new(tuning);
    by_hand.time_of_day_ms = hour * HOUR_MS;
    by_hand.step();
    let commands = Openings {
        outdoor_damper,
        heating_valve,
        cooling_valve,
        ..Openings::CLOSED
    };
    let mut with = |fan, proven| {
        by_hand.given = StepInput::new(fan, commands, WATER);
        by_hand.state.fan = if proven { 0.5 } else { 0.49 };
        state_of(&by_hand.loops.points(by_hand.moment()))
    };
    [
        with(true, true),
        with(true, false),
        with(false, true),
        with(false, false),
    ]
}

/// The least opening is 0 in the morning start and 0.25 in the occupied hours.
#[test]
fn each_row_of_the_table_in_the_morning_start_and_in_the_occupied_hours() {
    for (hour, least) in [(6, 0.0), (12, 0.25)] {
        // The next number on each side: what is not at its end, or at the least opening, is not taken for it.
        let (above, almost_open) = (f64::next_up(least), 1.0_f64.next_down());
        let (below, just_below) = (0.2, 0.25_f64.next_down());
        for (commands, state) in [
            ([0.15, 0.0, least], 1),
            ([1.0, 0.0, least], 1),
            ([0.0, 0.0, above], 2),
            ([0.0, 0.0, 0.6], 2),
            ([0.0, 0.0, 1.0], 2),
            ([0.0, 0.15, 1.0], 3),
            ([0.0, 1.0, 1.0], 3),
            ([0.0, 0.15, least], 4),
            ([0.0, 1.0, least], 4),
            // Nothing is open, both valves are, or heating and cooling with the damper in between.
            ([0.0, 0.0, least], 5),
            ([0.15, 0.15, least], 5),
            ([0.15, 0.15, 1.0], 5),
            ([0.15, 0.0, above], 5),
            ([0.15, 0.0, 1.0], 5),
            ([0.0, 0.15, above], 5),
            ([0.0, 0.15, almost_open], 5),
            ([0.0, 0.0, almost_open], 2),
            // Below the least opening of the occupied hours, and above that of the morning start.
            ([0.0, 0.0, below], if least > 0.0 { 5 } else { 2 }),
            ([0.15, 0.0, below], 5),
            ([0.0, 0.15, below], 5),
            ([0.0, 0.0, just_below], if least > 0.0 { 5 } else { 2 }),
            ([0.15, 0.0, just_below], 5),
            ([0.0, 0.15, just_below], 5),
        ] {
            let five = Some(Value::Int(5));
            let expected = [Some(Value::Int(state)), five, five, five];
            assert_eq!(
                beside(tuning(), hour, commands),
                expected,
                "{hour} {commands:?}"
            );
        }
    }
}

#[test]
fn with_a_least_opening_of_1_cooling_is_4_and_not_3() {
    let tuning = Tuning {
        least_outdoor_air: 1.0,
        ..tuning()
    };
    for (commands, state) in [
        ([0.0, 0.15, 1.0], 4),
        ([0.15, 0.0, 1.0], 1),
        ([0.0, 0.0, 1.0], 5),
    ] {
        let state = Some(Value::Int(state));
        assert_eq!(beside(tuning, 12, commands)[0], state, "{commands:?}");
    }
}

/// A winter noon with the damper at its least opening, where the air handler neither heats nor cools, and its commands
/// held by hand. The state goes by what is served and does not know that it is held.
#[test]
fn held_commands_count_like_any_other() {
    let held = |command| ActuatorOverrides::default().held(command).unwrap();
    for (heating, cooling, damper, state) in [
        (Some(0.15), None, Some(0.3), 1),
        (Some(0.15), Some(0.2), Some(0.3), 5),
        (Some(0.0), Some(0.0), Some(0.1), 5),
        (Some(0.0), Some(0.0), Some(1.0), 2),
        (Some(0.0), Some(0.2), Some(1.0), 3),
        (Some(0.0), Some(0.2), Some(0.3), 4),
    ] {
        let mut run = Run::at(DayType::Winter, 12.0);
        let mut overrides = Overrides::default();
        let all = &mut overrides.actuators;
        for (place, command) in [
            (&mut all.heating_valve, heating),
            (&mut all.cooling_valve, cooling),
            (&mut all.outdoor_damper, damper),
        ] {
            *place = command.map(held).unwrap_or_default();
        }
        let row = run.step(overrides);
        assert_eq!(state_of(&row), Some(Value::Int(state)));
        overrides.fan = FanOverrides {
            held: Some(false),
            ..overrides.fan
        };
        assert_eq!(state_of(&run.step(overrides)), Some(Value::Int(5)));
    }
}

/// The state worked out again from the points beside it, over the occupied hours of each type of day.
///
/// On the spring day the damper stands fully open with both valves shut, in the idle band before cooling.
#[test]
fn on_a_day_without_a_fault_a_fully_open_damper_with_both_valves_shut_is_2() {
    let mut seen = [[0; 6]; 3];
    for (day_type, seen) in DayType::ALL.into_iter().zip(&mut seen) {
        let mut run = Run::at(day_type, 7.0);
        while run.plant.moment().time_of_day_ms < 18 * HOUR_MS {
            let row = run.step(Overrides::default());
            let of = |name| real(&row, None, name);
            let open = [
                of("Valve_Position_Command__Heating_Valve") > 0.0,
                of("Valve_Position_Command__Cooling_Valve") > 0.0,
            ];
            let damper = of("Damper_Position_Command__Outside_Damper");
            let state = match (open, damper) {
                ([true, false], 30.0) => 1,
                ([false, false], 30.0..) if damper > 30.0 => 2,
                ([false, true], 100.0) => 3,
                ([false, true], 30.0) => 4,
                _ => 5,
            };
            assert_eq!(state_of(&row), Some(Value::Int(state)), "{open:?} {damper}");
            seen[usize::from(state)] += 1;
            if damper == 100.0 && open == [false, false] {
                assert_eq!(state, 2);
                seen[0] += 1;
            }
        }
    }
    // Fully open with both valves shut, on the spring day for more than ten minutes.
    assert!(seen[1][0] > 60, "{seen:?}");
    // Each state but 5 is reached on some day, and that in the idle band at the least opening.
    assert!(
        (1..6).all(|state| seen.iter().any(|of| of[state] > 0)),
        "{seen:?}"
    );
}
