//! The guide page of the configuration file, which has the one sample.
//!
//! A change to that page alone has to run this test, so `scripts/ci-lanes.sh` names the page.

use std::path::Path;

use kelva_model::canonical::LARGEST_NUMBER;
use kelva_node::configuration::{MAX_BYTES, MAX_POINTS, check};
use kelva_points::point::{Accepts, PointUnit, Scale, Unit};

use crate::fixture::{accepted, good, set, set_in};
use crate::made_up_zones::none;

const PAGE: &str = "../../guide/src/content/docs/configure/write-the-configuration-file.md";

fn page() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(PAGE);
    std::fs::read_to_string(path).unwrap_or_else(|error| {
        panic!("the guide page of the configuration file cannot be read at {PAGE}: {error}")
    })
}

/// The one block of TOML in the page.
fn sample(page: &str) -> &str {
    let mut blocks = page.split("\n```toml\n").skip(1);
    let (Some(block), None) = (blocks.next(), blocks.next()) else {
        panic!(
            "{PAGE} has no sample, or more than one: expected one block that begins with ```toml"
        );
    };
    let end = block.find("\n```\n").expect("the sample in the page ends");
    &block[..=end]
}

#[test]
fn the_sample_in_the_guide_is_accepted_and_lets_the_node_write_nothing() {
    let page = page();
    let configuration = accepted(sample(&page));
    assert_eq!(configuration.level_table().confirmation(), None);
    assert_eq!(configuration.allow_list().len(), 1);
    let zone = configuration.site().time_zone().unwrap();
    assert_eq!(zone.as_str(), "America/Chicago");
    // The two defaults of both inputs, so that a person who tries the sample sees them.
    assert_eq!(configuration.defaults().len(), 4);
}

/// The limits on the page are those of the code.
#[test]
fn the_limits_on_the_page_are_those_of_the_check() {
    let taken = |table: &str| {
        let takes = |seconds: &u64| {
            let line = format!("stale_after_seconds = {seconds}");
            check(set(table, "stale_after_seconds", &line).as_bytes(), &none()).is_ok()
        };
        let all: Vec<u64> = (1..=20).chain(890..=910).filter(takes).collect();
        (all[0], all[all.len() - 1])
    };
    let (least, most) = taken("# mode");
    let (least_of_rule, most_of_rule) = taken("# status");
    let page = page();
    for words in [
        format!("before the node stops trusting it. | {least} to {most} |"),
        format!("`stale_after_seconds` of {least_of_rule} or {most_of_rule}."),
        format!("A file has at most {} KiB", MAX_BYTES / 1024),
        format!("and a list at most {MAX_POINTS} entries"),
        format!("go from -{LARGEST_NUMBER} to {LARGEST_NUMBER}."),
    ] {
        assert!(page.contains(&words), "the page does not say: {words}");
    }
}

/// A file with a field that the page does not have would be a riddle to whoever reads it.
#[test]
fn the_guide_lists_every_field() {
    let page = page();
    let rows: Vec<&str> = page
        .lines()
        .filter(|line| line.starts_with("| `"))
        .collect();
    let with_every_field = good();
    let keys = with_every_field
        .lines()
        .filter_map(|line| line.split_once(" = "))
        .map(|(key, _)| key);
    // It stands in the place of another one.
    for key in keys.chain(["stated_unit"]) {
        let listed = rows.iter().any(|row| {
            let first = row.split(" | ").next().unwrap();
            first.contains(&format!("`{key}`"))
        });
        assert!(listed, "{PAGE} has no row for `{key}`");
    }
}

/// Whoever states a unit that the device would contradict, or that hides a fault of the device, finds it here.
#[test]
fn the_guide_says_when_to_state_a_unit_and_what_a_statement_can_hide() {
    let page = page().replace("\n  ", " ").replace('\n', " ");
    for words in [
        "State a unit only where the device says none.",
        "Look at the number first",
        "Take the statement out once the device names a unit",
        "A device that lost its setup often says \"no units\" too. A statement that was left on the point then hides that.",
        "refuses a command with `device_unit_differs` until the device names the unit itself",
        "does not notice another device** that answers at the address with the same instance",
    ] {
        assert!(page.contains(words), "the page does not say: {words}");
    }
}

/// They stand on the page in the order in which a refusal names them.
#[test]
fn the_guide_lists_every_unit_and_no_other_and_the_file_takes_each_at_both_scales() {
    let page = page();
    let head = "\n| `unit` | What it is |\n| --- | --- |\n";
    let (_, after) = page
        .split_once(head)
        .expect("the page has a table of the units");
    let rows = after.lines().take_while(|line| line.starts_with('|'));
    let listed: Vec<_> = rows.map(|row| row.split('`').nth(1).unwrap()).collect();
    let units: Vec<_> = Unit::ALL.iter().map(|unit| unit.code()).collect();
    assert_eq!(listed, units);
    for (name, &unit) in listed.iter().zip(Unit::ALL) {
        for (spelled, scale) in [
            ("absolute", Scale::Absolute),
            ("difference", Scale::Difference),
        ] {
            let text = set("# temperature", "unit", &format!("unit = \"{name}\""));
            let text = set_in(
                &text,
                "# temperature",
                "scale",
                &format!("scale = \"{spelled}\""),
            );
            let accepts = accepted(&text).site().points()[2].point.accepts.clone();
            let Accepts::Number { unit: found, .. } = accepts else {
                panic!("{accepts:?}");
            };
            assert_eq!(found, Some(PointUnit { unit, scale }));
        }
    }
}
