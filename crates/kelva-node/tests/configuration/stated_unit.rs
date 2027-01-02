//! `stated_unit`, the key of a unit that a person states for a device that does not say one: in the file, in a row, in a plan
//! and after one start and the next.

use kelva_base::clock::Clock;
use kelva_base::id::{PointId, kind};
use kelva_base::supervision::Heartbeat;
use kelva_drivers::contract::{self, DeviceUnit, Sample, Update};
use kelva_model::rows::{Difference, RowId};
use kelva_model::section::Section;
use kelva_node::configuration::rows_of;
use kelva_points::collection::Collector;
use kelva_points::point::{Accepts, Point, PointUnit, Scale, Unit};
use kelva_points::table::{Intake, PointState, Quality, Reading};
use serde_json::{Value, json};

use crate::fixture::{Folder, accepted, assert_found, edit, good, id, set, set_in};
use crate::refused_rows;
use crate::site_store::SiteStore;
use crate::starts::Starts;

/// The supply air temperature, the one point of the good file that has a unit.
const TEMPERATURE: u16 = 3;

/// The good file with this in the place of the unit of the temperature.
fn with(line: &str) -> String {
    set("# temperature", "unit", line)
}

fn stated() -> String {
    with("stated_unit = \"DEG_C\"")
}

const fn celsius(unit_is_stated: bool) -> Accepts {
    Accepts::Number {
        unit: Some(PointUnit {
            unit: Unit::DegreesCelsius,
            scale: Scale::Absolute,
        }),
        unit_is_stated,
        range: Some(-40.0..=85.5),
    }
}

/// The record of a point, and its row.
#[test]
fn a_stated_unit_is_the_unit_of_the_point_and_has_a_key_of_its_own_in_the_file_and_in_the_row() {
    for (text, key, other, is_stated) in [
        (stated(), "stated_unit", "unit", true),
        (good(), "unit", "stated_unit", false),
    ] {
        let site = accepted(&text);
        let point = &site.site().points()[2].point;
        assert_eq!(point.accepts, celsius(is_stated));
        assert_eq!(point.unit_is_stated(), is_stated);
        let rows = rows_of(site.site()).unwrap();
        let row = &rows[&row_of(TEMPERATURE)];
        assert_eq!((&row[key], row.get(other)), (&json!("DEG_C"), None));
        assert_eq!(row["scale"], "absolute");
    }
}

fn row_of(number: u16) -> RowId {
    let (record, key) = ("point".to_owned(), id::<kind::Point>(number).to_string());
    RowId { record, key }
}

#[test]
fn a_statement_that_says_nothing_of_a_unit_is_a_finding_in_the_file() {
    let line = "stated_unit = \"DEG_C\"";
    let at = |point: usize, problem| (point, "stated_unit", problem);
    for (text, (point, key, problem)) in [
        // Which of the two holds is not said.
        (with(&format!("unit = \"DEG_C\"\n{line}")), at(2, "NotWith")),
        (with(&format!("unit = \"none\"\n{line}")), at(2, "NotWith")),
        (with("stated_unit = \"none\""), at(2, "NotOneOf")),
        (with("stated_unit = \"\""), at(2, "NotOneOf")),
        (with("stated_unit = \"deg_c\""), at(2, "NotOneOf")),
        (with("stated_unit = 62"), at(2, "WrongType")),
        // Neither of the two.
        (with("# nothing"), (2, "unit", "Missing")),
    ] {
        let first = if key == "unit" {
            "[[points]] # temperature"
        } else {
            "stated_unit"
        };
        assert_found(
            &text,
            &[(first, &format!("points[{point}].{key}"), problem)],
        );
    }
    let text = set_in(&stated(), "# temperature", "scale", "# no scale");
    assert_found(
        &text,
        &[("[[points]] # temperature", "points[2].scale", "NeededBy")],
    );
    // At a value that is no number.
    for (at, name) in [(0, "command"), (4, "mode"), (5, "note")] {
        let head = format!("[[points]] # {name}");
        let text = edit(&good(), &head, &format!("{head}\n{line}"));
        assert_found(
            &text,
            &[(line, &format!("points[{at}].stated_unit"), "NotWith")],
        );
    }
    // Without a kind nobody knows whether it belongs there, so the kind is what is missing.
    let text = set_in(&stated(), "# temperature", "kind", "# no kind");
    assert_found(
        &text,
        &[("[[points]] # temperature", "points[2].kind", "Missing")],
    );
}

#[test]
fn a_statement_that_says_nothing_of_a_unit_is_a_finding_in_a_row() {
    // The points of the good file: 1 is a boolean, 3 has a unit, 4 none, 5 states and 6 text.
    for (number, fields, expected) in [
        (
            3,
            json!({ "stated_unit": "DEG_C" }),
            &["stated_unit: NotWith"][..],
        ),
        (
            4,
            json!({ "stated_unit": "DEG_C" }),
            &["stated_unit: NotWith"],
        ),
        (
            3,
            json!({ "unit": null, "stated_unit": "none" }),
            &["stated_unit: NotOneOf"],
        ),
        (
            3,
            json!({ "unit": null, "stated_unit": "" }),
            &["stated_unit: NotARow"],
        ),
        (
            3,
            json!({ "unit": null, "stated_unit": "DEG_C", "scale": null }),
            &["scale: NeededBy"],
        ),
        (
            1,
            json!({ "stated_unit": "DEG_C" }),
            &["stated_unit: NotWith"],
        ),
        (
            5,
            json!({ "stated_unit": "DEG_C" }),
            &["stated_unit: NotWith"],
        ),
        (
            6,
            json!({ "stated_unit": "DEG_C" }),
            &["stated_unit: NotWith"],
        ),
        (3, json!({ "unit": null }), &["unit: Missing"]),
    ] {
        let found = refused_rows::found_at_a_point(number, fields.clone());
        let expected: Vec<_> = expected.iter().map(|it| format!("point {it}")).collect();
        assert_eq!(found, expected, "{fields}");
    }
}

/// A person has to see a statement before it holds, so a new point with one never passes for a mere addition: not with a value
/// that no site can have either, and not when the point was there once and comes back.
#[test]
fn a_new_point_with_a_statement_has_the_class_of_a_changed_reading_beside_its_own() {
    let folder = Folder::new();
    let mut store = SiteStore::at(&folder.at("node.db"));
    let file = accepted(&stated());
    let all = rows_of(file.site()).unwrap();
    let mut without = all.clone();
    let point = without.remove(&row_of(TEMPERATURE)).unwrap();
    // No site yet, one that never had the point, one that has it, and one out of which it was taken.
    for (before, is_there) in [
        (None, false),
        (Some(&without), false),
        (Some(&all), true),
        (Some(&without), false),
    ] {
        if let Some(rows) = before {
            let difference = Difference::of(store.head(&Section::ALL), rows).unwrap();
            let planned = store.plan(&difference);
            store.publish(&planned, file.file());
        }
        if is_there {
            continue;
        }
        let mut classes_with = |fields: Value| {
            let mut rows = all.clone();
            let row = rows.get_mut(&row_of(TEMPERATURE)).unwrap();
            row.remove("stated_unit");
            row.extend(fields.as_object().unwrap().clone());
            let difference = Difference::of(store.head(&Section::ALL), &rows).unwrap();
            let plan = store.plan(&difference).plan;
            let planned = plan.rows.iter().find(|it| it.row == row_of(TEMPERATURE));
            format!("{:?}", planned.unwrap().classes)
        };
        let both = r#"{"additive", "read_behaviour"}"#;
        for (fields, expected) in [
            (json!({ "stated_unit": "DEG_C" }), both),
            (json!({ "stated_unit": "none" }), both),
            (json!({ "stated_unit": "" }), both),
            (json!({ "stated_unit": 62 }), both),
            (json!({ "stated_unit": "DEG_C", "unit": "DEG_C" }), both),
            (json!({ "unit": "DEG_C" }), r#"{"additive"}"#),
        ] {
            assert_eq!(classes_with(fields.clone()), expected, "{fields}");
        }
    }
    assert_eq!(point["stated_unit"], "DEG_C");
}

/// The node after a start: its points as the head says them, and what a driver brings.
struct Node {
    collector: Collector,
    intake: Intake,
    clock: Clock,
}

/// What becomes of a number whose unit the device gives by this code: ok or not, and whether it has the mark.
type Found = (Quality, bool);

/// Three codes that the device gives one after another.
type Codes = [(u32, Found); 3];

const READ: Found = (Quality::Ok, false);
const STATED: Found = (Quality::Ok, true);
const BAD: Found = (Quality::Bad, false);

impl Node {
    async fn after_a_start(starts: &Starts, text: &str) -> Self {
        let (runs_by, _) = starts.runs_by(&accepted(text)).await.unwrap();
        let points = runs_by.points().iter().map(|it| it.point.clone());
        let clock = Clock::system();
        let intake = Intake::new(points, clock.clone(), 1).unwrap();
        let collector = Collector::new(intake.clone(), Heartbeat::default());
        Self {
            collector,
            intake,
            clock,
        }
    }

    fn reading(&self) -> Reading {
        let point: PointId = id(TEMPERATURE);
        self.intake.latest_values().read(point).unwrap()
    }

    fn takes(&self, code: u32) -> Found {
        self.collector.take(Update::Sample(Sample {
            point: id(TEMPERATURE),
            value: Ok(contract::Value::Number(21.5)),
            unit: Ok(Some(DeviceUnit::Bacnet(code))),
            flags: None,
            arrived: self.clock.now(),
            device_time: None,
            via: contract::Via::Poll,
        }));
        let reading = self.reading();
        (reading.quality(), reading.unit_stated_not_read())
    }
}

/// 62 is °C, 64 °F, 121 the difference of 1 K, and 95 "no-units". Each start finds the head of the one before.
#[tokio::test]
async fn a_statement_holds_for_the_entry_as_the_file_has_it_and_goes_with_its_key() {
    let starts = Starts::new();
    let of_the_object = set_in(
        &stated(),
        "# temperature",
        "object_instance",
        "object_instance = 33",
    );
    let of_the_device = edit(&stated(), "instance = 1001", "instance = 1002");
    let difference = set_in(
        &stated(),
        "# temperature",
        "scale",
        "scale = \"difference\"",
    );
    let fahrenheit = |key: &str| with(&format!("{key} = \"DEG_F\""));
    // The file, the revision that the head has then, what its point is, and what becomes of each code.
    let files: [(String, &str, Option<Unit>, bool, Codes); 8] = [
        (
            stated(),
            "1",
            Some(Unit::DegreesCelsius),
            true,
            // The unit of its row is known where the device names another one.
            [(64, BAD), (95, STATED), (62, READ)],
        ),
        // A restart.
        (
            stated(),
            "1",
            Some(Unit::DegreesCelsius),
            true,
            [(64, BAD), (95, STATED), (62, READ)],
        ),
        (
            difference,
            "2",
            Some(Unit::DegreesCelsius),
            true,
            [(95, STATED), (121, READ), (62, READ)],
        ),
        (
            of_the_object,
            "3",
            Some(Unit::DegreesCelsius),
            true,
            [(121, BAD), (95, STATED), (62, READ)],
        ),
        (
            of_the_device,
            "4",
            Some(Unit::DegreesCelsius),
            true,
            [(64, BAD), (95, STATED), (62, READ)],
        ),
        (
            fahrenheit("stated_unit"),
            "5",
            Some(Unit::DegreesFahrenheit),
            true,
            [(62, BAD), (95, STATED), (64, READ)],
        ),
        // The unit is no longer stated. What the device does not say is bad from then on.
        (
            fahrenheit("unit"),
            "6",
            Some(Unit::DegreesFahrenheit),
            false,
            [(95, BAD), (62, BAD), (64, READ)],
        ),
        (
            set_in(&with("unit = \"none\""), "# temperature", "scale", ""),
            "7",
            None,
            false,
            [(95, READ), (62, READ), (64, READ)],
        ),
    ];
    for (text, revision, unit, is_stated, codes) in files {
        let node = Node::after_a_start(&starts, &text).await;
        assert_eq!(starts.count(), [revision, "0"]);
        let reading = node.reading();
        let point: &Point = reading.point();
        assert_eq!(point.unit().map(|it| it.unit), unit, "{revision}");
        assert_eq!(point.unit_is_stated(), is_stated, "{revision}");
        // Nothing of the start before is there, in whatever unit it was.
        assert_eq!(reading.state(), PointState::NeverRead);
        for (at, (code, expected)) in codes.into_iter().enumerate() {
            assert_eq!(node.takes(code), expected, "{code} in {revision}");
            if let PointState::Bad { last, .. } = node.reading().state() {
                let seen = codes[..at].iter().any(|it| it.1 != BAD);
                assert_eq!(last.is_some(), seen);
            }
        }
    }
}
