//! The units of points, from the library's dictionaries.

use super::{PLAIN, place, refused, taken, with};
use crate::read::case;
use crate::units::{Points, Unit};

fn units(point: &str, classes: &[&str]) -> Vec<&'static str> {
    let points = Points::of_the_library().expect("the pinned dictionaries can be read");
    let units = points.units_of(point, classes);
    units.into_iter().map(Unit::as_str).collect()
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
fn an_error_names_every_unit_once_and_the_same_way_in_every_run() {
    let power = with(
        PLAIN,
        "Mixed_Air_Temperature_Sensor",
        "Thermal_Power_Sensor",
    );
    let varies = with(PLAIN, "Mixed_Air_Temperature_Sensor", "Sensor__primary");
    let varies = with(&varies, "\"unit\": \"K\"", "\"unit\": \"K/h\"");
    for (text, expected) in [
        (power, "the unit kW or tons"),
        (
            varies,
            "the unit 1 or % or K or Pa or kPa or L/s or kW or tons or s or ppm",
        ),
    ] {
        // Each `Points` is read anew, and walks its dictionaries in an order of its own.
        for _ in 0..20 {
            let points = Points::new(open_control_library::dictionaries());
            let error = case(text.as_bytes(), None, points.as_ref()).unwrap_err();
            assert_eq!(error, refused(&text));
            assert_eq!(error.expected, expected);
        }
    }
}

/// A dictionary of a made-up `class`, or of none, with at most one point.
fn dictionary(class: &str, imports: &str, points: &str) -> String {
    let class = match class {
        "" => "null".to_owned(),
        name => format!(r#"{{"ontology": "brick", "name": "{name}"}}"#),
    };
    format!(r#"{{"equipment_class": {class}, "imports": [{imports}], "points": [{points}]}}"#)
}

#[test]
fn a_point_that_the_class_imports_goes_before_the_same_one_elsewhere() {
    let of_a_box = dictionary("Box", r#""points/zone.points.json""#, "");
    let of_a_zone = dictionary("", "", r#"{"name": "Air", "unit": "K"}"#);
    let of_a_fan = dictionary("Fan", "", r#"{"name": "Air", "unit": "Pa"}"#);
    let all = [("box", &of_a_box), ("zone", &of_a_zone), ("fan", &of_a_fan)];
    let points = Points::new(&all.map(|(family, text)| (family, text.as_bytes()))).unwrap();
    let units = |class| points.units_of("Air", &[class]);
    let pascal = Unit::new("Pa").unwrap();
    assert_eq!(units("brick:Box"), [Unit::KELVIN]);
    assert_eq!(units("brick:Fan"), [pascal]);
    assert_eq!(units("brick:Pump"), [Unit::KELVIN, pascal]);
}

#[test]
fn dictionaries_that_cannot_be_read_are_told_and_not_passed_over() {
    let can_be_read = |unit: &str, imports: &str| {
        let point = format!(r#"{{"name": "A", "unit": "{unit}"}}"#);
        Points::new(&[("a", dictionary("", imports, &point).as_bytes())]).is_some()
    };
    assert!(can_be_read("degC", ""));
    assert!(!can_be_read("furlong", ""));
    assert!(!can_be_read("K", "\"points/gone.points.json\""));
    assert!(Points::new(&[("a", b"{}")]).is_none());
    let error = case(PLAIN.as_bytes(), None, None).unwrap_err();
    let expected = "line 1: cannot-read: expected the library's dictionaries";
    assert_eq!(error.to_string(), expected);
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
