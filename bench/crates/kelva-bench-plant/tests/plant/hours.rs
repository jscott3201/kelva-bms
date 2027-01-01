//! When the loops run: by the hours of the building, and by what the status of the fan reads.

use kelva_bench_plant::{Control, LoopState, Openings, Setpoints};

use crate::made_up::{ByHand, HOUR_MS, tuning};

const AT_REST: LoopState = LoopState {
    output: 0.0,
    integral: 0.0,
};

/// Everything is commanded shut, and no loop has anything in hand.
#[track_caller]
fn assert_at_rest(control: &Control) {
    assert_eq!(control.commands, Openings::CLOSED);
    assert_eq!(control.supply_air, AT_REST);
    for zone in &control.zones {
        assert_eq!([zone.heating, zone.cooling, zone.flow], [AT_REST; 3]);
        assert_eq!(zone.airflow_setpoint, 0.0);
    }
}

/// Loops that all have something to do: a supply air that is too cold, and a zone that is too cold, one that is too
/// warm and boxes without air.
fn busy() -> ByHand {
    let mut by_hand = ByHand::new(tuning());
    by_hand.state.supply_air = 5.0;
    by_hand.state.zones[0].temperature = 12.0;
    by_hand.state.zones[1].temperature = 31.0;
    by_hand.state.zones[2].airflow = 0.0;
    let control = by_hand.hour();
    let it = &control.commands;
    assert!(
        it.heating_valve == 1.0
            && it.reheat_valves[0] == 1.0
            && it.box_dampers == [1.0, 1.0, 1.0, 0.2, 0.2]
    );
    by_hand
}

/// Morning start at 05:00, occupied from 08:00 to 18:00.
#[test]
fn the_hours_switch_the_fan_the_setpoints_and_the_least_opening_of_the_damper() {
    let (occupied, night) = (tuning().occupied, tuning().night);
    let at = |hour, minute_ms| hour * HOUR_MS + minute_ms;
    for (time_of_day_ms, fan, setpoints, least) in [
        (0, false, night, 0.0),
        (at(5, 0) - 1, false, night, 0.0),
        (at(5, 0), true, occupied, 0.0),
        (at(8, 0) - 1, true, occupied, 0.0),
        (at(8, 0), true, occupied, 0.25),
        (at(18, 0) - 1, true, occupied, 0.25),
        (at(18, 0), false, night, 0.0),
        (at(24, 0) - 1, false, night, 0.0),
    ] {
        let mut by_hand = ByHand::new(tuning());
        by_hand.time_of_day_ms = time_of_day_ms;
        let control = by_hand.step();
        assert_eq!(
            (control.fan, control.setpoints),
            (fan, setpoints),
            "{time_of_day_ms}"
        );
        let damper = control.commands.outdoor_damper;
        assert_eq!(
            [control.least_outdoor_air, damper],
            [least; 2],
            "{time_of_day_ms}"
        );
        if !fan {
            // The fan still reads as running here, as in the first step of an evening.
            assert_at_rest(&control);
        }
    }
    assert_eq!(
        night,
        Setpoints {
            heating: 15.0,
            cooling: 30.0
        }
    );
}

#[test]
fn a_fan_that_reads_as_off_shuts_everything_in_the_same_step_and_leaves_nothing_for_later() {
    let mut by_hand = busy();
    by_hand.state.fan = 0.49;
    for _ in 0..3 {
        let control = by_hand.step();
        assert!(control.fan, "the command stands");
        assert_eq!(control.setpoints, tuning().occupied);
        assert_eq!(control.least_outdoor_air, 0.25, "it stands too");
        assert_at_rest(&control);
    }
    by_hand.state.fan = 1.0;
    let mut new = ByHand::new(tuning());
    new.state = by_hand.state;
    assert_eq!(by_hand.step(), new.step());
}

#[test]
fn a_fan_that_never_proves_keeps_the_coils_shut() {
    let mut by_hand = busy();
    by_hand.loops = ByHand::new(tuning()).loops;
    by_hand.state.fan = 0.0;
    for _ in 0..360 {
        assert_at_rest(&by_hand.step());
    }
}

#[test]
fn a_morning_begins_with_nothing_of_the_evening() {
    let mut by_hand = busy();
    by_hand.time_of_day_ms = 18 * HOUR_MS;
    assert_at_rest(&by_hand.step());
    by_hand.time_of_day_ms = 5 * HOUR_MS;
    let mut new = ByHand::new(tuning());
    (new.state, new.time_of_day_ms) = (by_hand.state, by_hand.time_of_day_ms);
    assert_eq!(by_hand.step(), new.step());
}
