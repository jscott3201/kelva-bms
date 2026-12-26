//! The register as a file, `settings-register.json` beside this crate, for whatever does not read Rust. A test writes it
//! and holds it to the register. `scripts/check-settings-reference.py` holds the guide's list of the settings to the file.

use std::fs;
use std::path::Path;

use serde_json::{Value as Json, json};

use super::*;

/// With this variable in the environment the test writes the file.
const WRITE: &str = "KELVA_WRITE_SETTINGS_REGISTER";

/// The declaration, each field under its own name, and whether its group is a safety group.
///
/// Here and below it is taken apart without `..`: a new field does not compile before the file has it.
fn row(declared: &Declaration) -> Json {
    let Declaration {
        key,
        value,
        unit,
        safer_direction,
        widens_remote_reach,
        always_an_authority_change,
        scopes,
        personal,
        group,
        changed,
        takes_effect,
        owning_note,
    } = *declared;
    let in_ms = |it: Duration| u64::try_from(it.as_millis()).unwrap();
    let value = match value {
        ValueType::Duration(it) => json!({ "duration_ms": bounds(it, in_ms) }),
        ValueType::Count(it) => json!({ "count": bounds(it, u64::from) }),
        ValueType::Text(Wording {
            default,
            longest,
            characters,
        }) => {
            let characters = characters.to_string();
            json!({ "text": { "default": default, "longest": longest, "characters": characters } })
        }
    };
    let scope = |it: &Scope| match it {
        Scope::Node => "node",
        Scope::Part => "part",
        Scope::Site => "site",
        Scope::Deployment => "deployment",
    };
    json!({
        "key": key,
        "value": value,
        "unit": unit,
        "safer_direction": match safer_direction {
            SaferDirection::Lower => "lower",
            SaferDirection::None => "none",
        },
        "widens_remote_reach": widens_remote_reach,
        "always_an_authority_change": always_an_authority_change,
        "scopes": scopes.iter().map(scope).collect::<Vec<_>>(),
        "personal": personal,
        "group": group.name(),
        "is_a_safety_group": group.is_a_safety_group(),
        "changed": match changed {
            Changed::Configured => "configured",
            Changed::Operated => "operated",
        },
        "takes_effect": match takes_effect {
            TakesEffect::AtOnce => "at_once",
            TakesEffect::AtTheNextStartOfTheInstance => "at_the_next_start_of_the_instance",
        },
        "owning_note": owning_note,
    })
}

fn bounds<V: Copy>(figure: Figure<V>, number: impl Fn(V) -> u64) -> Json {
    let Figure {
        default,
        lowest,
        highest,
        fixed_floor,
        narrower,
    } = figure;
    let own = |it: &Narrower<V>| {
        let Narrower {
            part,
            lowest,
            highest,
            reason,
        } = *it;
        json!({ "part": part, "lowest": number(lowest), "highest": number(highest), "reason": reason })
    };
    json!({
        "default": number(default),
        "lowest": number(lowest),
        "highest": number(highest),
        "fixed_floor": fixed_floor.map(|it| match it {
            FixedFloor::Lowest(it) => json!({ "lowest": number(it) }),
            FixedFloor::Highest(it) => json!({ "highest": number(it) }),
        }),
        "narrower": narrower.iter().map(own).collect::<Vec<_>>(),
    })
}

fn listed(rows: &[&Declaration]) -> Json {
    json!({ "settings": rows.iter().map(|it| row(it)).collect::<Vec<_>>() })
}

/// The keys of the settings that a file has otherwise than the register, or that only one of the two has.
fn stale(file: &str, register: &Json) -> Vec<String> {
    let file = serde_json::from_str(file).unwrap_or(Json::Null);
    let rows = |of: &Json| of["settings"].as_array().cloned().unwrap_or_default();
    let (old, new) = (rows(&file), rows(register));
    let gone = old.iter().filter(|it| !new.contains(it));
    let missing = new.iter().filter(|it| !old.contains(it));
    let mut keys: Vec<_> = gone
        .chain(missing)
        .map(|it| it["key"].to_string())
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

#[test]
fn the_file_with_the_settings_is_that_of_the_register() {
    let register = listed(ALL);
    let text = serde_json::to_string_pretty(&register).unwrap() + "\n";
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("settings-register.json");
    if std::env::var_os(WRITE).is_some() {
        fs::write(&path, &text).unwrap();
    }
    let file = fs::read_to_string(&path).unwrap_or_default();
    assert!(
        file == text,
        "crates/kelva-base/settings-register.json is not what the register says. These settings differ: [{}]; if it names \
         none, only their order or the form of the file does. Write it anew with {WRITE}=1 cargo nextest run -p \
         kelva-base the_file_with_the_settings, and then the guide's page with python3 \
         scripts/check-settings-reference.py --write",
        stale(&file, &register).join(", ")
    );
}

/// No setting of the register has a unit or a fixed floor yet, widens remote reach or is personal, so the file does not
/// show that those get there.
#[test]
fn every_figure_of_a_declaration_is_in_its_row() {
    const DOORS_IN_TIME: Figure<Duration> = Figure {
        default: Duration::from_millis(1_500),
        lowest: Duration::from_millis(1),
        highest: Duration::from_secs(3_600),
        fixed_floor: Some(FixedFloor::Highest(Duration::from_secs(7_200))),
        narrower: &[Narrower {
            part: "loader",
            lowest: Duration::from_secs(1),
            highest: Duration::from_secs(2),
            reason: "It has fewer doors.",
        }],
    };
    let timed = Declaration {
        value: ValueType::Duration(DOORS_IN_TIME),
        unit: Some("DEG_C"),
        widens_remote_reach: true,
        ..DOORS
    };
    let part = json!({ "part": "loader", "lowest": 1_000, "highest": 2_000, "reason": "It has fewer doors." });
    let expected = json!({ "duration_ms": {
        "default": 1_500, "lowest": 1, "highest": 3_600_000, "fixed_floor": { "highest": 7_200_000 }, "narrower": [part],
    } });
    assert_eq!(row(&timed)["value"], expected);
    assert_eq!(row(&timed)["unit"], "DEG_C");
    assert_eq!(row(&timed)["widens_remote_reach"], true);
    assert_eq!(row(&timed)["personal"], false);
}

/// Whoever changes the register reads in the red test which setting it is.
#[test]
fn a_setting_that_the_file_has_otherwise_is_named() {
    let other = |key| Declaration { key, ..DOORS };
    let (locks, keys) = (other("example.locks"), other("example.keys"));
    let moved = Declaration {
        owning_note: "docs/design/runtime-host.md",
        ..DOORS
    };
    let both = listed(&[&DOORS, &locks]);
    let named = |rows: &[&Declaration]| stale(&listed(rows).to_string(), &both).join(" ");
    assert_eq!(named(&[&DOORS, &locks]), "");
    assert_eq!(named(&[&moved, &locks]), r#""example.doors""#);
    assert_eq!(named(&[&DOORS]), r#""example.locks""#);
    assert_eq!(named(&[&DOORS, &locks, &keys]), r#""example.keys""#);
    for file in ["", "{ no JSON", "[]"] {
        let every_one = r#""example.doors" "example.locks""#;
        assert_eq!(stale(file, &both).join(" "), every_one);
    }
}
