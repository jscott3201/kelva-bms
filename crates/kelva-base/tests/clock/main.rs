//! What a build of this crate offers for telling time, and what it tells, seen from outside the crate.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

#[cfg(target_os = "linux")]
mod time_namespace;

use std::path::Path;
use std::process::Command;

/// Documents the crate by itself with the given features, and says whether `SimulatedClock` is in
/// it. A build of its own is needed: in a build of the whole workspace's tests the feature is on as
/// soon as one crate's tests ask for it.
fn has_simulated_clock(features: &str) -> bool {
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
    pages.join("clock/struct.SimulatedClock.html").exists()
}

#[test]
fn the_simulated_clock_is_absent_without_its_feature() {
    assert!(!has_simulated_clock(""));
    assert!(has_simulated_clock("simulated-clock"));
}
