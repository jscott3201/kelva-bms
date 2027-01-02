//! The units of points, from the library's dictionaries.

use super::{PLAIN, place, taken, with};
use crate::units::{Points, Unit};

fn units(point: &str, classes: &[&str]) -> Vec<&'static str> {
    let points = Points::of_the_library().expect("the pinned dictionaries can be read");
    let mut units: Vec<_> = points
        .units_of(point, classes)
        .iter()
        .map(|unit| unit.as_str())
        .collect();
    units.sort_unstable();
    units.dedup();
    units
}

#[test]
fn a_point_has_the_unit_of_its_equipment_or_else_that_of_any_or_else_any() {
    let power = "Thermal_Power_Sensor";
    assert_eq!(units(power, &["brick:Chiller"]), ["tons"]);
    assert_eq!(units(power, &["brick:Boiler"]), ["kW"]);
    assert_eq!(
        units(power, &["brick:Boiler", "brick:Chiller"]),
        ["kW", "tons"]
    );
    assert_eq!(units(power, &["brick:Air_Handling_Unit"]), ["kW", "tons"]);
    // The dictionary of the boxes imports that of the zones, and the one of whole systems writes `degC`.
    assert_eq!(
        units(
            "Zone_Air_Temperature_Sensor",
            &["brick:Variable_Air_Volume_Box"]
        ),
        ["°C"]
    );
    assert_eq!(units("Leaving_Hot_Water_Temperature_Sensor", &[]), ["°C"]);
    assert_eq!(units("Sensor__primary", &[]).len(), 12);
    assert_eq!(units("Made_Up_Sensor", &["brick:Chiller"]).len(), 12);
}

#[test]
fn a_change_of_a_reading_is_held_against_the_classes_of_the_case() {
    let change = "\"Mixed_Air_Temperature_Sensor\", \"unit\": \"K\"";
    let power = with(PLAIN, change, "\"Thermal_Power_Sensor\", \"unit\": \"kW\"");
    taken(&power);
    let of_a_chiller = with(&power, "brick:Variable_Air_Volume_Box", "brick:Chiller");
    assert_eq!(
        place(&of_a_chiller),
        "53 bad-value /readings/changes/0/unit"
    );
}

#[test]
fn dictionaries_that_cannot_be_read_are_told_and_not_passed_over() {
    let with_unit = |unit: &str, imports: &str| {
        format!(
            r#"{{"equipment_class": null, "imports": [{imports}], "points": [{{"name": "A", "unit": "{unit}"}}]}}"#
        )
    };
    let can_be_read = |text: &str| Points::new(&[("a", text.as_bytes())]).is_some();
    assert!(can_be_read(&with_unit("degC", "")));
    assert!(!can_be_read(&with_unit("furlong", "")));
    assert!(!can_be_read(&with_unit("K", "\"points/gone.points.json\"")));
    assert!(!can_be_read("{}"));
}

#[test]
fn the_closed_list_has_what_the_format_has() {
    let plain = Unit::plain();
    assert_eq!(plain.len(), 12);
    for unit in plain {
        let rate = unit.for_each_hour().unwrap();
        assert_eq!(rate.as_str(), format!("{unit}/h"));
        assert_eq!(
            (Unit::new(unit.as_str()), Unit::new(rate.as_str())),
            (Some(unit), Some(rate))
        );
    }
    for unit in ["kW/ton", "kW/ton per °C", "kW/ton per %", "1/°C", "1/%"] {
        assert_eq!(Unit::new(unit).map(Unit::as_str), Some(unit));
    }
    for unit in [
        "", "degC", "varies", "k", "K ", "K/h/h", "kW/ton/h", "parsec",
    ] {
        assert_eq!(Unit::new(unit), None, "{unit}");
    }
}
