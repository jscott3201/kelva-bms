//! What keeps the plant to plain operations, in the files themselves.

use std::fs;
use std::path::Path;

/// Without `std` and without a dependency a maths function, a square root or a read of a clock does not compile.
///
/// `min`, `max`, `clamp` and the `algebraic_` operations do compile, and are not used: Rust leaves the sign of a zero
/// open in the first three, and lets the compiler fuse or reorder the others. Every word of the code is compared, so
/// `f64::max` as a function is found like a call of it. The code calls its own limits `least` and `most`.
///
/// Code from another folder, code that only some kinds of build have and a value from the environment of a build would
/// pass unseen, so what brings them in is refused too: `path`, `env`, `option_env`, and each word that begins with
/// `include`, `cfg` or `debug_assert`.
fn refused_word(line: &str) -> Option<&str> {
    words(line).find(|word| {
        [
            "extern",
            "std",
            "min",
            "max",
            "clamp",
            "path",
            "env",
            "option_env",
        ]
        .contains(word)
            || ["algebraic_", "include", "cfg", "debug_assert"]
                .iter()
                .any(|begin| word.starts_with(begin))
    })
}

fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| !c.is_alphanumeric() && c != '_')
}

/// The first thing in a file that the code may not have.
///
/// A line that begins with `//` is a comment, unless a string is open there. What the count of quotes cannot follow is
/// refused instead: a block comment, a raw string with quotes in it, a quote as a character, and one that stands alone
/// in a comment behind code.
fn refused(text: &str) -> Option<&str> {
    let mut in_string = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with("//") && !in_string {
            continue;
        }
        let odd = line.matches('"').count() % 2 == 1;
        in_string ^= odd;
        let unreadable = || {
            ["/*", "#\"", "\\\"", "'\"'"]
                .into_iter()
                .find(|it| line.contains(it))
                .or((odd && line.contains("//")).then_some("//"))
        };
        if let Some(found) = refused_word(line).or_else(unreadable) {
            return Some(found);
        }
    }
    None
}

/// The first word of a manifest that builds the library from another file than `src/lib.rs`, or runs a program before.
fn refused_key(manifest: &str) -> Option<&str> {
    manifest
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .flat_map(words)
        .find(|word| ["path", "build"].contains(word))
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
        ("let warm = option_env!(\"WARM\").is_some();", "option_env"),
        ("const PLACE: &str = env!(\"PLACE\");", "env"),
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
fn code_behind_the_end_of_a_comment_or_a_string_is_found() {
    for (text, found) in [
        (
            "let text = \"\n// \"; let most = f64::max(one, other);",
            "max",
        ),
        ("/*\n// */ let most = f64::max(one, other);", "/*"),
        ("let text = r#\"a\"b\n// \"#;", "#\""),
        ("let text = \"a\\\"\n// \";", "\\\""),
        ("let quote = '\"';", "'\"'"),
        ("let pipe = 0.08; // 3\" wide", "//"),
    ] {
        assert_eq!(refused(text), Some(found), "{text}");
    }
    let plain = "// It's \"max\" /* here */\nlet text = \"a \\\n    b\";\n// max\nlet most = 1.0;";
    assert_eq!(refused(plain), None);
}

#[test]
fn a_manifest_that_builds_from_elsewhere_is_found() {
    let manifest = manifest();
    for (section, line, key) in [
        ("[lib]\n", "path = \"elsewhere/lib.rs\"\n", "path"),
        ("[package]\n", "build = \"elsewhere/build.rs\"\n", "build"),
    ] {
        let elsewhere = manifest.replace(section, &format!("{section}{line}"));
        assert_eq!(refused_key(&elsewhere), Some(key), "{elsewhere}");
    }
}

fn crate_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn manifest() -> String {
    fs::read_to_string(crate_root().join("Cargo.toml")).unwrap()
}

#[test]
fn the_plant_has_no_std_no_dependency_and_only_plain_operations() {
    let manifest = manifest();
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

    assert_eq!(refused_key(&manifest), None);
    // Cargo runs a file with this name without a word in the manifest.
    assert!(!crate_root().join("build.rs").exists());

    let mut code = String::new();
    for file in fs::read_dir(crate_root().join("src")).unwrap() {
        let path = file.unwrap().path();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(refused(&text), None, "{}", path.display());
        code.push_str(&text);
    }
    assert!(code.lines().any(|line| line == "#![no_std]"));
    assert!(code.contains("\nfn lagged("));
}
