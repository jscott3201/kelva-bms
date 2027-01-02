//! Which steps have a fault.

use kelva_bench_plant::{Overrides, Value};

use super::{Run, file, refusal, rows};

const TWO_MORE: &str = "ahu1 bias Mixed_Air_Temperature_Sensor 2 K";

/// Each row: the warm-up and the length of the case, the time of the fault, and the seconds at which the steps with the fault
/// end. A dash is a fault that is refused.
const TIMES: &str = "
    0  40 | 10 30   | 10 20
    0  40 | 11 19   | -
    0  40 | 11 20   | -
    0  40 | 11 21   | 20
    0  40 | 20 21   | 20
    0  40 | 1 11    | 10
    0  40 | 30 40   | 30
    0  40 | 30 null | 30
    0  40 | 35 40   | -
    0  40 | 35 null | -
    0  40 | 0 30    | -
    0  40 | 0 null  | -
    0  40 | 0 5     | -
    10 40 | 0 10    | 0
    10 40 | 0 1     | 0
    10 40 | 0 null  | 0 10 20 30
    10 40 | 1 10    | -
    50 20 | 0 11    | 0 10
";

#[test]
fn a_step_has_a_fault_when_it_ends_in_its_time_and_a_fault_without_a_step_is_refused() {
    for [case, time, ends] in rows(TIMES) {
        let (warmup_s, duration_s) = case.split_once(' ').unwrap();
        let [warmup_s, duration_s] = [warmup_s, duration_s.trim()].map(|it| it.parse().unwrap());
        let text = file(warmup_s, duration_s, &format!("{TWO_MORE} | {time}"));
        if ends == "-" {
            let refusal = refusal(&text);
            let place = (refusal.name.word(), refusal.pointer.as_str());
            assert_eq!(place, ("cannot-apply", "/faults/0"), "{case}, {time}");
            let of_second_0 = time.starts_with("0 ");
            assert_eq!(refusal.reason.contains("warm-up"), of_second_0, "{refusal}");
            continue;
        }
        let faults = Run::of(&text).it.faults;
        // Far past the end of the case too: nothing begins again there.
        let has_it = (0..1_000).filter(|step| faults.overrides(*step) != Overrides::default());
        let found: Vec<_> = has_it
            .map(|step| (step as i64 + 1) * 10 - warmup_s)
            .collect();
        let expected: Vec<i64> = ends.split(' ').map(|it| it.parse().unwrap()).collect();
        assert_eq!(found, expected, "{case}, {time}");
        assert_eq!(faults.overrides(u64::MAX), Overrides::default());
    }
}

/// The values at second 0 have a fault from second 0, and those at 20 alone one from 11 to 21.
#[test]
fn the_values_at_a_second_of_the_case_have_the_fault_that_acts_then() {
    for (warmup_s, time, seconds) in [(10, "0 10", vec![0]), (0, "11 21", vec![20])] {
        let text = file(warmup_s, 40, &format!("{TWO_MORE} | {time}"));
        let (mut run, mut healthy) = (Run::of(&text), Run::of(&file(warmup_s, 40, "")));
        for second in (-warmup_s..40).step_by(10) {
            run.until(second);
            healthy.until(second);
            let [read, own] =
                [&run, &healthy].map(|it| it.real(None, "Mixed_Air_Temperature_Sensor"));
            let error = if seconds.contains(&second) { 2.0 } else { 0.0 };
            assert_eq!(read, own + error, "{time} at {second}");
        }
    }
}

#[test]
fn a_fault_to_the_end_is_the_same_with_the_last_second_and_with_null() {
    let of = |to_s: &str| file(10, 200, &format!("vav1 stuck Damper 60 % | 100 {to_s}"));
    assert_eq!(
        super::bytes_of_a_run(&of("200")),
        super::bytes_of_a_run(&of("null"))
    );
}

/// Two of them act on one actuator in different ways, and two on the fan.
#[test]
fn faults_on_different_parts_act_at_one_time_and_none_takes_another_away() {
    let mut run = Run::of(&file(
        10,
        600,
        "ahu1 overridden Valve_Position_Command__Heating_Valve 75 % | 100 400
         ahu1 stuck Heating_Valve 25 % | 200 500
         ahu1 overridden Start_Stop_Command__Supply_Fan true bool | 100 400
         ahu1 wrong_state Fan_On_Off_Status__Supply_Fan false bool | 200 500
         vav4 bias Zone_Air_Temperature_Sensor 5 K | 200 300",
    ));
    for (second, command, is_stuck, is_on, error) in [
        (90, 0.0, false, false, 0.0),
        (100, 75.0, false, true, 0.0),
        (200, 75.0, true, true, 5.0),
        (290, 75.0, true, true, 5.0),
        (300, 75.0, true, true, 0.0),
        (390, 75.0, true, true, 0.0),
        (400, 0.0, true, false, 0.0),
        (500, 0.0, false, false, 0.0),
    ] {
        run.until(second);
        let served = run.real(None, "Valve_Position_Command__Heating_Valve");
        assert_eq!(served, command, "{second}");
        let position = run.it.plant.state().positions.heating_valve;
        assert_eq!(position == 0.25, is_stuck, "{second}: {position}");
        let command = run.point(None, "Start_Stop_Command__Supply_Fan");
        assert_eq!(command, Some(Value::Bool(is_on)), "{second}");
        let read = run.real(Some(3), "Zone_Air_Temperature_Sensor");
        let off = read - run.it.plant.state().zones[3].temperature;
        assert!((off - error).abs() < 0.2, "{second}: {off}");
        let overrides = run.it.plant.moment().given.overrides;
        let status = (200..500).contains(&second).then_some(false);
        assert_eq!(overrides.fan.status, status, "{second}");
    }
}
