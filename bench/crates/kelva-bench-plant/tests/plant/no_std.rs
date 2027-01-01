//! What keeps the plant to plain operations, in the files themselves.

use std::fs;
use std::path::Path;

/// Without `std` and without a dependency a maths function, a square root or a read of a clock does not compile.
///
/// `min`, `max`, `clamp` and the `algebraic_` operations do compile, and are not used: Rust leaves the sign of a zero
/// open in the first three, and lets the compiler fuse or reorder the others. Every word of the code is compared, so
/// `f64::max` as a function is found like a call of it. The code calls its own limits `least` and `most`.
///
/// Code from another folder and code that only some kinds of build have would pass unseen, so what brings them in is
/// refused too: `path`, and each word that begins with `include`, `cfg` or `debug_assert`.
fn refused_word(line: &str) -> Option<&str> {
    line.split(|c: char| !c.is_alphanumeric() && c != '_')
        .find(|word| {
            ["extern", "std", "min", "max", "clamp", "path"].contains(word)
                || ["algebraic_", "include", "cfg", "debug_assert"]
                    .iter()
                    .any(|begin| word.starts_with(begin))
        })
}

#[test]
fn each_word_that_the_code_may_not_have_is_found_in_a_line_that_has_it() {
    for (line, word) in [
        ("extern crate alloc;", "extern"),
        ("use std::time::Instant;", "std"),
        ("let least = one.min(other);", "min"),
        ("let most = f64::max(one, other);", "max"),
        ("part.clamp(0.0, 1.0)", "clamp"),
        ("one.algebraic_add(other)", "algebraic_add"),
        ("#[path = \"../../elsewhere/gain.rs\"]", "path"),
        ("include!(\"../../elsewhere/gain.rs\");", "include"),
        (
            "const TABLE: &str = include_str!(\"../day.txt\");",
            "include_str",
        ),
        ("#[cfg(debug_assertions)]", "cfg"),
        (
            "let gain = if cfg!(debug_assertions) { 1.0 } else { 2.0 };",
            "cfg",
        ),
        (
            "#[cfg_attr(debug_assertions, path = \"gain.rs\")]",
            "cfg_attr",
        ),
        ("cfg_select! {", "cfg_select"),
        ("debug_assert!(gain > 0.0);", "debug_assert"),
        ("debug_assert_eq!(steps, asked());", "debug_assert_eq"),
    ] {
        assert_eq!(refused_word(line), Some(word), "{line}");
    }
    // What the crate needs passes, and a word that only ends like a refused one does.
    for line in [
        "#![no_std]",
        "#[derive(Clone, Copy, Debug)]",
        "minutes + maximum",
    ] {
        assert_eq!(refused_word(line), None, "{line}");
    }
}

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
        assert_eq!(refused_word(line), None, "{line}");
    }
}
