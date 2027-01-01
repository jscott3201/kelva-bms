//! What keeps the plant to plain operations, in the files themselves.

use std::fs;
use std::path::Path;

/// With `std`, or a dependency that brings it in, the maths functions of the system and a read of a clock compile
/// again. And the compiler never refuses `min`, `max` and `clamp`, whose sign of a zero Rust leaves open.
#[test]
fn the_plant_has_no_std_no_dependency_and_no_limit_but_a_comparison() {
    let crate_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(crate_root.join("Cargo.toml")).unwrap();
    let sections: Vec<_> = manifest
        .lines()
        .filter(|line| line.starts_with('['))
        .collect();
    assert_eq!(
        sections,
        ["[package]", "[lib]", "[dev-dependencies]", "[lints]"]
    );
    // A build for unit tests loads `std`.
    assert!(manifest.contains("\ntest = false\n"));

    let mut code = Vec::new();
    for file in fs::read_dir(crate_root.join("src")).unwrap() {
        let text = fs::read_to_string(file.unwrap().path()).unwrap();
        code.extend(
            text.lines()
                .map(str::trim)
                .filter(|line| !line.starts_with("//"))
                .map(str::to_owned),
        );
    }
    assert!(code.iter().any(|line| line == "#![no_std]"));
    assert!(code.iter().any(|line| line.contains("fn lagged(")));
    for word in ["extern crate", "std::", "min(", "max(", "clamp("] {
        let found: Vec<_> = code.iter().filter(|line| line.contains(word)).collect();
        assert!(found.is_empty(), "{word} in {found:?}");
    }
}
