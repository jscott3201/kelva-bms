//! The guide page of the configuration file, which has the one sample.
//!
//! A change to that page alone has to run this test, so `scripts/ci-lanes.sh` names the page.

use std::path::Path;

use crate::fixture::{accepted, good};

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
    assert_eq!(configuration.level_table().confirmation, None);
    assert_eq!(configuration.allow_list().len(), 1);
    // The two defaults of both inputs, so that a person who tries the sample sees them.
    assert_eq!(configuration.defaults().len(), 4);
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
        .filter_map(|line| line.split_once(" = "));
    for (key, _) in keys {
        let listed = rows.iter().any(|row| {
            let first = row.split(" | ").next().unwrap();
            first.contains(&format!("`{key}`"))
        });
        assert!(listed, "{PAGE} has no row for `{key}`");
    }
}
