//! What a build of this crate offers for telling time, and what it tells, seen from outside the crate.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

#[cfg(target_os = "linux")]
mod time_namespace;

use std::path::Path;
use std::process::Command;

/// Documents the crate by itself with the given features, and says whether `SimulatedClock` and the
/// module `cases` are in it. A build of its own is needed: in a build of the whole workspace's tests
/// the feature is on as soon as one crate's tests ask for it.
fn has_clock_and_cases(features: &str) -> [bool; 2] {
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
    ["clock/struct.SimulatedClock.html", "cases/index.html"].map(|page| pages.join(page).exists())
}

#[test]
fn the_simulated_clock_and_the_cases_on_it_are_absent_without_their_feature() {
    assert_eq!(has_clock_and_cases(""), [false, false]);
    assert_eq!(has_clock_and_cases("simulated-clock"), [true, true]);
}
