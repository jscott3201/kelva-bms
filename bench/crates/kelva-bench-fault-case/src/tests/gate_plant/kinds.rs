//! What each kind of fault does, at the four moments around its time.

use kelva_bench_plant::{Value, WaterOverride, noise};

use super::{Run, file};

/// What was seen after a step that has the fault.
struct Seen<'a> {
    run: &'a Run,
    /// The same run, whose last step had no fault.
    without: &'a Run,
    /// The run at the end of the last step before the fault.
    before: &'a Run,
    /// The time from the start of the fault, in seconds.
    since_s: f64,
}

impl Seen<'_> {
    /// Whether the mixed air reads this much more than it would without the fault.
    fn mixed_air_is_off_by(&self, error: f64) -> bool {
        let [now, without] = [self.run, self.without].map(|run| run.real(None, MIXED));
        now == without + error
    }

    fn command(&self, of: Option<usize>, name: &str) -> f64 {
        self.run
            .real(of, &format!("Valve_Position_Command__{name}"))
    }
}

const MIXED: &str = "Mixed_Air_Temperature_Sensor";
const STATUS: &str = "Fan_On_Off_Status__Supply_Fan";
const START: &str = "Start_Stop_Command__Supply_Fan";

type Row = (&'static str, fn(&Seen<'_>) -> bool);

/// What acts beside each fault all the time. The valve of the cooling coil is shut on a winter day, so its water would change
/// nothing.
fn beside(row: &str) -> &'static str {
    if row.contains("Supply_Chilled_Water") {
        "ahu1 stuck Cooling_Valve 100 % | 0 null"
    } else {
        ""
    }
}

/// Every kind that is applied, without its time. The case begins at 08:00, so the building is occupied and heated.
const KINDS: [Row; 20] = [
    ("ahu1 bias Mixed_Air_Temperature_Sensor -2.5 K", |it| {
        it.mixed_air_is_off_by(-2.5)
    }),
    ("ahu1 drift Mixed_Air_Temperature_Sensor 36 K/h", |it| {
        it.mixed_air_is_off_by(it.since_s / 100.0)
    }),
    ("ahu1 noise Mixed_Air_Temperature_Sensor 0.5 K", |it| {
        // The plant gives an added noise the number of its sensor and 1,000, and the mixed air is sensor 2.
        let step = it.run.it.plant.moment().step;
        it.mixed_air_is_off_by(0.5 * noise(5, 1_002, step))
    }),
    ("ahu1 frozen Mixed_Air_Temperature_Sensor", |it| {
        it.run.real(None, MIXED) == it.before.real(None, MIXED)
    }),
    (
        "ahu1 dropout Mixed_Air_Temperature_Sensor no_answer",
        |it| it.run.point(None, MIXED).is_none(),
    ),
    ("vav2 dropout Supply_Air_Flow_Sensor fault_flag", |it| {
        it.run.point(Some(1), "Supply_Air_Flow_Sensor").is_none()
    }),
    (
        "ahu1 wrong_state Fan_On_Off_Status__Supply_Fan false bool",
        |it| {
            it.run.point(None, STATUS) == Some(Value::Bool(false))
                && it.run.it.plant.state().fan > 0.9
        },
    ),
    ("ahu1 stuck Outside_Damper 75 %", |it| {
        it.run.it.plant.state().positions.outdoor_damper == 0.75
    }),
    ("ahu1 stuck Heating_Valve 0 %", |it| {
        it.run.it.plant.state().positions.heating_valve == 0.0
    }),
    ("vav3 stuck Damper 100 %", |it| {
        it.run.real(Some(2), "Damper_Position_Sensor__Damper") == 100.0
    }),
    ("ahu1 leaking Cooling_Valve 25 %", |it| {
        it.run.it.plant.state().positions.cooling_valve == 0.25
    }),
    ("vav5 leaking Reheat_Valve 50 %", |it| {
        it.run.it.plant.state().positions.reheat_valves[4] == 0.5
    }),
    (
        "ahu1 overridden Start_Stop_Command__Supply_Fan false bool",
        |it| it.run.point(None, START) == Some(Value::Bool(false)),
    ),
    (
        "ahu1 overridden Valve_Position_Command__Heating_Valve 100 %",
        |it| it.command(None, "Heating_Valve") == 100.0,
    ),
    (
        "ahu1 overridden Valve_Position_Command__Cooling_Valve 12.5 %",
        |it| it.command(None, "Cooling_Valve") == 12.5,
    ),
    (
        "ahu1 overridden Damper_Position_Command__Outside_Damper 0 %",
        |it| it.run.real(None, "Damper_Position_Command__Outside_Damper") == 0.0,
    ),
    (
        "vav4 overridden Valve_Position_Command__Reheat_Valve 75 %",
        |it| it.command(Some(3), "Reheat_Valve") == 75.0,
    ),
    ("ahu1 stopped Supply_Fan", |it| {
        it.run.it.plant.state().fan == 0.0
    }),
    ("ahu1 wrong_temperature Supply_Hot_Water -45 K", |it| {
        let heat = |run: &Run| run.it.plant.state().zones[1].reheat.heat;
        let given = it.run.it.plant.moment().given.overrides.hot_water;
        given == WaterOverride::at(25.0).unwrap() && heat(it.run) < heat(it.without)
    }),
    ("ahu1 wrong_temperature Supply_Chilled_Water 6 K", |it| {
        let heat = |run: &Run| run.it.plant.state().cooling.heat;
        let given = it.run.it.plant.moment().given.overrides.chilled_water;
        given == WaterOverride::at(13.0).unwrap() && heat(it.run) > heat(it.without)
    }),
];

/// The step that ends one step before `to_s` is the last one with the fault, and the one that ends at `to_s` has none. What the
/// fault leaves behind, such as the lag of an actuator, stays in both runs that are compared.
#[test]
fn each_kind_acts_from_its_start_until_just_before_its_end_and_exactly_as_scripted() {
    for (row, has_it) in KINDS {
        let (from_s, to_s) = (600, 700);
        let of = |faults: &str| Run::of(&file(8 * 3_600, 800, faults));
        let others = beside(row);
        let mut run = of(&format!("{row} | {from_s} {to_s}\n{others}"));
        let mut healthy = of(others);
        run.until(from_s - 20);
        healthy.until(from_s - 20);
        let mut before = run.clone();
        for end_s in [from_s - 10, from_s, to_s - 10, to_s] {
            run.until(end_s - 10);
            let mut without = run.clone();
            without.it.faults = healthy.it.faults.clone();
            run.step();
            without.step();
            if end_s <= from_s {
                healthy.step();
                assert_eq!(without.bytes(), healthy.bytes(), "{row} at {end_s}");
            }
            if (from_s..to_s).contains(&end_s) {
                // The first value of a drift is the one that stood there.
                let is_drift = row.contains(" drift ") && end_s == from_s;
                assert_eq!(run.bytes() == without.bytes(), is_drift, "{row} at {end_s}");
                let since_s = (end_s - from_s) as f64;
                let seen = Seen {
                    run: &run,
                    without: &without,
                    before: &before,
                    since_s,
                };
                assert!(has_it(&seen), "{row} at {end_s}: {}", run.bytes());
            } else {
                assert_eq!(run.bytes(), without.bytes(), "{row} at {end_s}");
                before = run.clone();
            }
        }
    }
}

/// Stuck there it would be closed further. The heating valve is open by more than 1 % on a winter morning.
#[test]
fn a_leak_that_is_less_than_an_actuator_is_open_changes_nothing() {
    let leak = "ahu1 leaking Heating_Valve 1 % | 0 null";
    let of = |faults| {
        let mut run = Run::of(&file(8 * 3_600, 800, faults));
        run.until(700);
        run
    };
    let (leaking, healthy) = (of(leak), of(""));
    let given = leaking.it.plant.moment().given.overrides;
    assert_ne!(given, healthy.it.plant.moment().given.overrides);
    assert_eq!(leaking.bytes(), healthy.bytes());
}
