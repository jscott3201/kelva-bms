//! The fan that stands still, its status alone wrong, and its command held.

use kelva_bench_plant::{
    DayType, FanOverrides, LoopState, Openings, Overrides, Points, Value, ZoneControl,
};

use crate::made_up::assert_near;
use crate::run::{Run, differ, value};

const NONE: FanOverrides = FanOverrides {
    held: None,
    stopped: false,
    status: None,
};

fn on_the_fan(fan: FanOverrides) -> Overrides {
    Overrides {
        fan,
        ..Overrides::default()
    }
}

/// The command, the status and the operating state as they are served.
fn served(row: &Points) -> (Option<Value>, Option<Value>, Option<Value>) {
    let of = |name| value(row, None, name);
    (
        of("Start_Stop_Command__Supply_Fan"),
        of("Fan_On_Off_Status__Supply_Fan"),
        of("Operating_Mode_Status"),
    )
}

fn reads(command: bool, status: bool, state: u8) -> (Option<Value>, Option<Value>, Option<Value>) {
    let on = |it| Some(Value::Bool(it));
    (on(command), on(status), Some(Value::Int(state)))
}

/// Everything is commanded shut, and no loop has anything in hand.
fn at_rest(run: &Run) -> bool {
    let rest = LoopState {
        output: 0.0,
        integral: 0.0,
    };
    let of_a_zone = |it: &ZoneControl| [it.heating, it.cooling, it.flow] == [rest; 3];
    let control = run.control();
    control.commands == Openings::CLOSED
        && control.supply_air == rest
        && control.zones.iter().all(of_a_zone)
}

/// A spring morning that is cooled with outdoor air, state 2.
fn morning() -> Run {
    let run = Run::at(DayType::Shoulder, 9.0);
    assert_eq!(served(&run.row()), reads(true, true, 2));
    run
}

/// For one step and for many. The command stays on, also where it is held, and the loops shut everything a step after the
/// status went off.
#[test]
fn a_stopped_fan_stands_still_at_once_and_goes_on_from_standing_with_its_lag() {
    for (held, steps) in [(None, 1), (None, 2), (None, 30), (Some(true), 30)] {
        let stopped = on_the_fan(FanOverrides {
            stopped: true,
            held,
            ..NONE
        });
        let mut run = morning();
        for step in 0..steps {
            let row = run.step(stopped);
            assert_eq!(served(&row), reads(true, false, 5));
            assert_eq!(
                (run.plant.state().fan, run.plant.state().airflow),
                (0.0, 0.0)
            );
            assert_eq!(at_rest(&run), step > 0);
        }
        // With 15 s the fan goes two fifths of the way in a step: 0.4, 0.64, 0.784.
        for (fan, status) in [(0.4, false), (0.64, true), (0.784, true)] {
            let row = run.step(Overrides::default());
            assert_near(run.plant.state().fan, fan);
            assert_eq!(served(&row).1, Some(Value::Bool(status)));
            // The loops run again in the step after the one that proves it.
            assert_eq!(at_rest(&run), fan < 0.7);
        }
    }
}

/// In its first step a stopped fan changes the status, the operating state and what the air does. No command and no
/// position of an actuator moves.
#[test]
fn in_its_first_step_an_override_of_the_fan_moves_no_actuator_and_no_noise() {
    let before = morning();
    let mut without = before.clone();
    without.step(Overrides::default());
    let fan = [
        "Start_Stop_Command__Supply_Fan",
        "Fan_On_Off_Status__Supply_Fan",
        "Operating_Mode_Status",
    ];
    for (its, of_the_fan) in [
        (
            FanOverrides {
                stopped: true,
                ..NONE
            },
            &fan[1..],
        ),
        (
            FanOverrides {
                status: Some(false),
                ..NONE
            },
            &fan[1..],
        ),
        (
            FanOverrides {
                held: Some(false),
                ..NONE
            },
            &[fan[0], fan[2]],
        ),
    ] {
        let mut with = before.clone();
        let row = with.step(on_the_fan(its));
        let moved = differ(&row, &without.row()).into_iter().map(|it| it.1);
        let moved: Vec<_> = moved
            .filter(|name| !name.ends_with("_Sensor") && !name.contains("_Box"))
            .collect();
        assert_eq!(moved, of_the_fan, "{its:?}");
        assert_eq!(with.control(), without.control());
        let (state, as_before) = (with.plant.state(), without.plant.state());
        assert_eq!(state.positions, as_before.positions);
        assert_eq!(with.readings(), with.own_readings());
        // The status alone moves nothing that is true.
        assert_eq!(state == as_before, its.status.is_some());
    }
}

#[test]
fn a_status_that_reads_off_by_mistake_shuts_the_loops_while_the_fan_runs_on() {
    let wrong = on_the_fan(FanOverrides {
        status: Some(false),
        ..NONE
    });
    let mut run = morning();
    for step in 0..30 {
        let row = run.step(wrong);
        assert_eq!(served(&row), reads(true, false, 5));
        assert!(run.plant.state().fan > 0.999, "it runs as it is commanded");
        assert_eq!(at_rest(&run), step > 0);
    }
    let row = run.step(Overrides::default());
    assert_eq!(served(&row).1, Some(Value::Bool(true)));
    assert!(at_rest(&run));
    run.step(Overrides::default());
    assert!(!at_rest(&run));
}

/// At night, and over the beginning of the morning start, where the loops then run before the fan has air.
#[test]
fn a_status_that_reads_on_by_mistake_starts_no_loop_at_night_and_hides_a_fan_that_stands() {
    let wrong = FanOverrides {
        status: Some(true),
        ..NONE
    };
    let mut run = Run::at(DayType::Winter, 3.0 - 10.0 / 60.0);
    for _ in 0..60 {
        assert_eq!(served(&run.step(on_the_fan(wrong))), reads(false, true, 5));
        assert!(at_rest(&run) && !run.plant.state().fan_status());
    }
    let both = on_the_fan(FanOverrides {
        stopped: true,
        ..wrong
    });
    for _ in 0..60 {
        let row = run.step(both);
        assert_eq!(served(&row).1, Some(Value::Bool(true)));
        assert!(!at_rest(&run));
        assert_eq!(run.plant.state().fan, 0.0);
    }
    let row = run.step(Overrides::default());
    assert_eq!(served(&row).1, Some(Value::Bool(false)));
}

#[test]
fn a_fan_whose_command_is_held_on_at_night_runs_and_no_loop_does() {
    let held = on_the_fan(FanOverrides {
        held: Some(true),
        ..NONE
    });
    let mut run = Run::at(DayType::Winter, 1.0);
    for step in 0..360 {
        assert_eq!(served(&run.step(held)), reads(true, step > 0, 5));
        assert!(at_rest(&run) && !run.control().fan);
    }
    assert!(run.plant.state().fan > 0.999);
    assert_eq!(
        served(&run.step(Overrides::default())).0,
        Some(Value::Bool(false))
    );
    // 0.6, and 0.36 after the next step.
    assert_near(run.plant.state().fan, 0.6);
    assert_eq!(
        served(&run.step(Overrides::default())),
        reads(false, false, 5)
    );
}

/// The status falls with the second step, and the loops go to rest in the third.
#[test]
fn a_fan_whose_command_is_held_off_by_day_takes_the_loops_to_rest() {
    let held = on_the_fan(FanOverrides {
        held: Some(false),
        ..NONE
    });
    let mut run = morning();
    for step in 0..360 {
        assert_eq!(served(&run.step(held)), reads(false, step < 1, 5));
        assert_eq!(at_rest(&run), step > 1);
        assert!(run.control().fan, "the hours ask for it");
    }
    for _ in 0..3 {
        run.step(Overrides::default());
    }
    assert!(!at_rest(&run));
}
