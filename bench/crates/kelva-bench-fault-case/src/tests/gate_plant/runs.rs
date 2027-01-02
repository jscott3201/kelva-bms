//! Whole cases: what a run of one depends on, and what a fault does to the building.

use kelva_bench_plant::{DayType, Loops, Params, Plant, Tuning};

use super::super::PLAIN;
use super::{Run, VERSION, bytes_of_a_run, file, taken, with};

const HOUR: i64 = 3_600;

/// Faults of every kind over a winter morning that begins at 06:00.
const A_MORNING: &str = "
    ahu1 drift Supply_Air_Temperature_Sensor 1.5 K/h | 0 null
    ahu1 noise Outside_Air_Temperature_Sensor 0.8 K | 600 9000
    ahu1 stuck Outside_Damper 80 % | 1800 7200
    ahu1 wrong_temperature Supply_Hot_Water -25 K | 3600 9000
    ahu1 wrong_state Fan_On_Off_Status__Supply_Fan false bool | 7200 7500
    ahu1 stopped Supply_Fan | 10000 10600
    vav3 dropout all_points no_answer | 8000 8600
    vav1 bias Zone_Air_Temperature_Sensor 3 K | 0 7200
    vav2 leaking Reheat_Valve 30 % | 0 null
    vav3 dropout Zone_Air_Temperature_Sensor fault_flag | 3600 5400
    vav4 frozen Supply_Air_Flow_Sensor | 1800 5400
    vav5 overridden Valve_Position_Command__Reheat_Valve 0 % | 1800 7200
";

#[test]
fn two_runs_of_one_case_give_the_same_bytes_and_another_seed_gives_others() {
    let text = file(6 * HOUR, 3 * HOUR, A_MORNING);
    let first = bytes_of_a_run(&text);
    assert_eq!(first, bytes_of_a_run(&text));
    assert_ne!(
        first,
        bytes_of_a_run(&with(&text, "\"seed\": 7", "\"seed\": 8"))
    );
    // The seed of the added noise is the fault's own.
    assert_ne!(
        first,
        bytes_of_a_run(&with(&text, "\"seed\": 5", "\"seed\": 6"))
    );
}

/// Without one of its faults the morning is another one. The plant does not notice a silent device, so that one is asked for.
#[test]
fn each_of_the_many_faults_of_a_case_is_in_its_run() {
    let of = |faults: &str| file(6 * HOUR, 3 * HOUR, faults);
    let silent = |faults: &str| Run::of(&of(faults)).it.faults.is_silent(Some(2), 8_000);
    let whole = bytes_of_a_run(&of(A_MORNING));
    for row in A_MORNING.lines().filter(|row| !row.trim().is_empty()) {
        let others = with(A_MORNING, row, "");
        let is_silent = row.contains("all_points");
        assert_eq!(bytes_of_a_run(&of(&others)) == whole, is_silent, "{row}");
        assert_eq!(silent(&others), !is_silent, "{row}");
    }
    assert!(silent(A_MORNING));
}

#[test]
fn a_case_without_a_seed_gives_the_bytes_of_seed_0() {
    let of = |seed| bytes_of_a_run(&with(&file(0, 600, ""), ", \"seed\": 7", seed));
    assert_eq!(of(""), of(", \"seed\": 0"));
    assert_ne!(of(""), of(", \"seed\": 7"));
}

/// Nothing of the case reaches the plant but the type of day and the seed, so the plant is the one with its defaults.
#[test]
fn a_prepared_case_is_the_plant_of_its_day_before_the_first_step() {
    for day_type in DayType::ALL {
        let weather = format!("\"{day_type:?}\"").to_lowercase();
        let text = with(&file(HOUR, 3 * HOUR, A_MORNING), "\"winter\"", &weather);
        let tuning = Tuning::default();
        let start = day_type.start(tuning.water);
        let plant = Plant::new(Params::default(), day_type.day(), start).unwrap();
        let loops = Loops::new(tuning, 7, &plant).unwrap();
        let prepared = Run::of(&text).it;
        assert_eq!(format!("{:?}", prepared.plant), format!("{plant:?}"));
        assert_eq!(format!("{:?}", prepared.loops), format!("{loops:?}"));
    }
}

#[test]
fn a_case_that_lists_one_box_alone_runs_as_one_that_lists_them_all() {
    let all = file(10, 600, "vav3 stuck Damper 50 % | 0 null");
    let (before, rest) = all.split_once("    {\"id\": \"ahu1\"").unwrap();
    let (_, behind) = rest.split_once("  ],\n  \"faults\"").unwrap();
    let box_3 = r#"{"id": "vav3", "class": "brick:Variable_Air_Volume_Box"}"#;
    let alone = format!("{before}{box_3}\n  ],\n  \"faults\"{behind}");
    assert_eq!(taken(&alone).equipment.len(), 1);
    assert_eq!(bytes_of_a_run(&alone), bytes_of_a_run(&all));
}

/// The reader's own case has facts, a context with a line that replaces one, and a fix on offer.
#[test]
fn what_is_only_passed_on_changes_nothing_in_the_run() {
    let text = with(PLAIN, "0123456789abcdef", VERSION);
    let text = with(
        &text,
        "\"replaces\": \"c1\"",
        "\"replaces\": \"never-said\"",
    );
    let (before, rest) = text.split_once("  \"readings\"").unwrap();
    let (_, behind) = rest.split_once("  \"context\"").unwrap();
    let text = format!("{before}  \"context\"{behind}");
    assert_eq!(
        taken(&text).context[1].replaces.as_deref(),
        Some("never-said")
    );
    let case = taken(&text);
    assert!(case.offered_fix.is_some() && case.equipment[0].facts.len() == 4);
    let mut run = Run::of(&text);
    run.until(600);
    assert_eq!(run.it.plant.state().positions.outdoor_damper, 0.2);
    let mut plain = Run::of(&file(
        24 * HOUR,
        24 * HOUR,
        "ahu1 stuck Outside_Damper 20 % | 600 1200",
    ));
    plain.until(600);
    assert_eq!(run.bytes(), plain.bytes());
}

/// The plant has one hot water for the heating coil and the five reheat coils.
#[test]
fn hot_water_that_is_too_cold_takes_heat_from_the_air_handler_and_from_every_box() {
    let cold = "ahu1 wrong_temperature Supply_Hot_Water -40 K | 0 null";
    let of = |faults| {
        let mut run = Run::of(&file(5 * HOUR, 2 * HOUR, faults));
        run.until(HOUR);
        run
    };
    let (cold, healthy) = (of(cold), of(""));
    // A zone that lacks heat opens its valve further, until it is fully open.
    for (i, (zone, own)) in zones(&cold).iter().zip(zones(&healthy)).enumerate() {
        assert!(
            zone.0 < own.0 - 0.3 && zone.1 >= own.1,
            "{i}: {zone:?} {own:?}"
        );
    }
}

/// The temperature of each zone, and how far its reheat valve is open.
fn zones(run: &Run) -> Vec<(f64, f64)> {
    let state = run.it.plant.state();
    let valves = state.positions.reheat_valves;
    state
        .zones
        .iter()
        .zip(valves)
        .map(|(zone, valve)| (zone.temperature, valve))
        .collect()
}

/// A winter day and a summer day, each behind a day of warm-up, with a fault from its first second and another that ends with
/// it. The plant takes every step, and the values of the day before are those without a fault.
#[test]
fn a_whole_day_behind_a_day_of_warm_up_runs_to_its_end_with_its_faults() {
    for (weather, faults) in [
        (
            "winter",
            format!(
                "vav1 frozen Zone_Air_Temperature_Sensor | 0 1000\n{}",
                LATER
            ),
        ),
        (
            "summer",
            format!("ahu1 stuck Cooling_Valve 30 % | 0 50000\n{}", LATER),
        ),
    ] {
        let of = |faults: &str| {
            let text = file(24 * HOUR, 24 * HOUR, faults);
            Run::of(&with(&text, "\"winter\"", &format!("\"{weather}\"")))
        };
        let (mut run, mut healthy) = (of(&faults), of(""));
        run.until(-10);
        healthy.until(-10);
        assert_eq!(run.bytes(), healthy.bytes(), "{weather}");
        run.until(0);
        healthy.until(0);
        assert_eq!(run.it.plant.moment().time_of_day_ms, 0);
        assert_ne!(run.bytes(), healthy.bytes(), "{weather}");
        run.until(24 * HOUR - 10);
        assert_eq!(run.real(Some(1), "Damper_Position_Sensor__Damper"), 100.0);
        run.until(24 * HOUR);
        assert!(run.real(Some(1), "Damper_Position_Sensor__Damper") < 100.0);
    }
}

const LATER: &str = "vav2 stuck Damper 100 % | 40000 null";

/// A fault on the served value alone would leave the building as it is.
#[test]
fn the_loops_act_on_the_fault_of_a_sensor_and_the_building_follows() {
    let of = |faults| {
        let mut run = Run::of(&file(8 * HOUR, 2 * HOUR, faults));
        run.until(HOUR);
        run
    };
    let warm = of("vav2 bias Zone_Air_Temperature_Sensor 3 K | 0 null");
    let went_by = warm.it.loops.control().readings.zones[1].temperature;
    let (zone, valve) = zones(&warm)[1];
    assert!((went_by - zone - 3.0).abs() < 0.3, "{went_by} {zone}");
    let (own_zone, own_valve) = zones(&of(""))[1];
    assert!(valve < own_valve - 0.1, "{valve} {own_valve}");
    assert!(zone < own_zone - 0.3, "{zone} {own_zone}");
}
