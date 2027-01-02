//! Readings that are missing, and a device that is silent.

use kelva_bench_plant::Overrides;

use super::{Run, bytes_of_a_run, file};
use crate::Form;
use crate::gate_plant::Missing;

/// It goes by the second, needs no warm-up and no step, and the plant goes on as if nothing was.
#[test]
fn a_silent_device_is_silent_to_the_second_and_changes_nothing_in_the_plant() {
    let silent = file(
        0,
        60,
        "ahu1 dropout all_points no_answer | 0 5
         vav2 dropout all_points no_answer | 11 19
         vav5 dropout all_points no_answer | 30 null",
    );
    assert_eq!(bytes_of_a_run(&silent), bytes_of_a_run(&file(0, 60, "")));
    let faults = Run::of(&silent).it.faults;
    let items = [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5)];
    for second in -10..70 {
        let found = items.map(|of| faults.is_silent(of, second));
        let expected = items.map(|of| match of {
            None => (0..5).contains(&second),
            Some(1) => (11..19).contains(&second),
            Some(4) => (30..60).contains(&second),
            _ => false,
        });
        assert_eq!(found, expected, "{second}");
    }
    for step in 0..10 {
        assert_eq!(faults.overrides(step), Overrides::default());
        assert_eq!(faults.missing(step).count(), 0);
    }
}

#[test]
fn a_reading_that_drops_out_is_missing_in_the_plant_and_in_the_answer_with_its_form() {
    let mut run = Run::of(&file(
        10,
        60,
        "vav3 dropout Zone_Air_Temperature_Sensor fault_flag | 0 30
         ahu1 dropout Return_Air_Temperature_Sensor no_answer | 20 40
         vav3 dropout Supply_Air_Flow_Sensor no_answer | 20 30
         vav1 dropout all_points no_answer | 0 null
         vav4 frozen Supply_Air_Flow_Sensor | 0 null",
    ));
    let missing = |of, point, form| Missing { of, point, form };
    let zone = missing(Some(2), "Zone_Air_Temperature_Sensor", Form::FaultFlag);
    let return_air = missing(None, "Return_Air_Temperature_Sensor", Form::NoAnswer);
    let airflow = missing(Some(2), "Supply_Air_Flow_Sensor", Form::NoAnswer);
    for (second, expected) in [
        (0, vec![zone]),
        (10, vec![zone]),
        (20, vec![zone, return_air, airflow]),
        (30, vec![return_air]),
        (40, vec![]),
    ] {
        run.until(second);
        let step = run.it.plant.moment().step - 1;
        let found: Vec<_> = run.it.faults.missing(step).collect();
        assert_eq!(found, expected, "{second}");
        let row = run.row();
        let without = row
            .iter()
            .filter(|it| it.2.is_none())
            .map(|it| (it.0, it.1.name));
        let mut without: Vec<_> = without.collect();
        let mut named: Vec<_> = found.iter().map(|it| (it.of, it.point)).collect();
        without.sort_unstable();
        named.sort_unstable();
        assert_eq!(without, named, "{second}");
    }
}
