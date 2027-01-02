//! A drift: a bias that the module makes for each step.

use kelva_bench_plant::SensorOverrides;

use super::{Run, file, with};

/// The error of the mixed air at `second` of a case without a warm-up.
fn errors(faults: &str, seconds: &[i64]) -> Vec<f64> {
    let (mut run, mut healthy) = (
        Run::of(&file(10, 4_000, faults)),
        Run::of(&file(10, 4_000, "")),
    );
    let error = |&second: &i64| {
        run.until(second);
        healthy.until(second);
        let [read, own] = [&run, &healthy].map(|it| it.real(None, "Mixed_Air_Temperature_Sensor"));
        // Whoever adds 1,000 to a reading loses its last digits.
        ((read - own) * 1e6).round() / 1e6
    };
    seconds.iter().map(error).collect()
}

#[test]
fn a_drift_is_0_at_its_start_and_grows_with_each_step() {
    let drift = "ahu1 drift Mixed_Air_Temperature_Sensor 360 K/h";
    let found = errors(&format!("{drift} | 0 100"), &[0, 10, 20, 90, 100]);
    assert_eq!(found, [0.0, 1.0, 2.0, 9.0, 0.0]);
    // It is counted from its own start, and not from that of the first step that has it.
    let found = errors(&format!("{drift} | 15 100"), &[10, 20, 30, 90]);
    assert_eq!(found, [0.0, 0.5, 1.5, 7.5]);
}

#[test]
fn a_second_drift_right_after_the_first_grows_from_0_again() {
    let drifts = "ahu1 drift Mixed_Air_Temperature_Sensor 360 K/h | 0 100
                  ahu1 drift Mixed_Air_Temperature_Sensor -720 K/h | 100 200";
    let found = errors(drifts, &[90, 100, 110, 190, 200]);
    assert_eq!(found, [9.0, 0.0, -2.0, -18.0, 0.0]);
}

#[test]
fn a_drift_that_reaches_1000_stays_there_either_way() {
    for (rate, most) in [(360_000, 1_000.0), (-360_000, -1_000.0)] {
        let drift = format!("ahu1 drift Mixed_Air_Temperature_Sensor {rate} K/h | 0 null");
        let found = errors(&drift, &[0, 10, 20, 3_990]);
        assert_eq!(found, [0.0, most, most, most]);
    }
    // The steepest that the format has, at the first step after its start and at the last of the longest case.
    let steepest = "ahu1 drift Mixed_Air_Temperature_Sensor 1000000000 K/h | 0 null";
    let longest = with(
        &file(10, 366 * 86_400, steepest),
        "\"step_s\": 10",
        "\"step_s\": 3600",
    );
    let faults = Run::of(&with(&longest, "America/Chicago", "UTC")).it.faults;
    let most = SensorOverrides::default().biased(1_000.0).unwrap();
    for step in [1, 2, 366 * 8_640 - 1] {
        assert_eq!(faults.overrides(step).mixed_air, most);
    }
}
