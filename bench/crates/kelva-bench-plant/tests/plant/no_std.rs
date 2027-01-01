//! What keeps the plant to plain operations, in the files themselves.

use std::fs;
use std::path::Path;

/// Without `std` and without a dependency a maths function, a square root or a read of a clock does not compile.
///
/// `min`, `max`, `clamp` and the `algebraic_` operations do compile, and are not used: Rust leaves the sign of a zero
/// open in the first three, and lets the compiler fuse or reorder the others. Every word of the code is compared, so
/// `f64::max` as a function is found like a call of it. The code calls its own limits `least` and `most`.
#[test]
fn the_plant_has_no_std_no_dependency_and_only_plain_operations() {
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
    // A build of the library for unit tests or benchmarks loads `std`.
    assert!(manifest.contains("\ntest = false\nbench = false\n"));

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
    for line in &code {
        for word in line.split(|c: char| !c.is_alphanumeric() && c != '_') {
            let refused = ["extern", "std", "min", "max", "clamp"].contains(&word)
                || word.starts_with("algebraic_");
            assert!(!refused, "{word} in {line}");
        }
    }
}
