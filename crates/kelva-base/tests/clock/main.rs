//! What a build of this crate offers for telling time and for tests alone, and what time it tells, seen from outside
//! the crate.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

#[cfg(target_os = "linux")]
mod time_namespace;

use std::path::Path;
use std::process::Command;

/// Documents the crate by itself with the given features, and says whether `SimulatedClock`, `SimulatedTrust`,
/// the module `cases` and the module `supervision::faults` are in it. A build of its own is needed: in a build of the
/// whole workspace's tests a feature is on as soon as one crate's tests ask for it.
fn has_what_is_for_tests(features: &str) -> [bool; 4] {
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("clock-{features}"));
    let pages = target.join("doc/kelva_base");
    // Cargo leaves the pages of an earlier run in place.
    if pages.exists() {
        std::fs::remove_dir_all(&pages).unwrap();
    }
    let output = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["rustdoc", "--lib", "--locked", "--offline"])
        .args(["--features", features])
        .arg("--target-dir")
        .arg(&target)
        .env("RUSTDOCFLAGS", "-D warnings")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(pages.join("clock/struct.Clock.html").exists());
    let for_tests = [
        "clock/struct.SimulatedClock.html",
        "clock/trust/struct.SimulatedTrust.html",
        "cases/index.html",
        "supervision/faults/index.html",
    ];
    for_tests.map(|page| pages.join(page).exists())
}

#[test]
fn what_is_for_tests_only_is_absent_without_its_feature() {
    for (features, expected) in [
        ("", [false; 4]),
        ("simulated-clock", [true, true, true, false]),
        ("fault-injection", [false, false, false, true]),
    ] {
        let found = has_what_is_for_tests(features);
        assert_eq!(found, expected, "with the features {features:?}");
    }
}
