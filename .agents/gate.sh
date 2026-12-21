#!/usr/bin/env bash
# The gate: the single source of the build, lint and test commands. CI calls this script and
# nothing else, so a green local run and a green CI run execute the same commands.
#
#   bash .agents/gate.sh            every part
#   bash .agents/gate.sh hygiene    tracked-file scan, file size, dependency pins, the build profiles,
#                                   changelog fragments, CI lane, CI OK and bench containment rules,
#                                   the design index; needs no toolchain and no network
#   bash .agents/gate.sh rust       the lint and test parts together
#   bash .agents/gate.sh lint       the engine pin against the library's, the bench kept out of the
#                                   node, fmt, clippy, rustdoc, cargo-deny (check builds), then the
#                                   node and the `kelva` tool each built alone in the release
#                                   profile with warnings denied
#   bash .agents/gate.sh test       nextest, doctests (full test builds)
#   bash .agents/gate.sh web        typecheck, build and tests of the web workspace, and the user
#                                   guide's check and build (a broken internal link fails it)
#
# CI runs `lint` and `test` as two parallel jobs, each with its own cache, and skips a lane the
# change cannot affect (scripts/ci-lanes.sh decides, and fails closed). Locally, `rust` runs both.
set -euo pipefail
cd "$(dirname "$0")/.."
mode=${1:-all}

hygiene() {
  bash scripts/check-tracked-files.sh
  python3 scripts/check-file-size.py --self-test
  python3 scripts/check-file-size.py
  bash scripts/check-pins.sh --self-test
  bash scripts/check-pins.sh --manifests
  python3 scripts/check-profiles.py --self-test
  python3 scripts/check-profiles.py
  python3 scripts/changelog.py check
  bash scripts/ci-lanes.sh --self-test
  bash scripts/ci-ok.sh --self-test
  python3 scripts/check-lane-inputs.py
  python3 scripts/check-bench-containment.py --self-test
  python3 scripts/check-design-index.py
}

rust_lint() {
  bash scripts/check-pins.sh
  python3 scripts/check-bench-containment.py
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets --locked -- -D warnings
  RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --locked
  cargo deny --locked check
  # The binaries a site runs, in the profile it runs them in: overflow checks on (Cargo.toml). A
  # warning only this profile shows fails here; cargo caps the lints of non-path dependencies.
  # One build each: together, cargo would unify features and build the tool with the store.
  RUSTFLAGS='-D warnings' cargo build --release --locked -p kelva-node
  RUSTFLAGS='-D warnings' cargo build --release --locked -p kelva-cli
}

rust_test() {
  cargo nextest run --workspace --locked --profile ci --no-tests=fail
  cargo test --workspace --doc --locked
}

web() (
  cd web
  npm ci --no-audit --no-fund
  npm run typecheck
  npm run build
  npm test
)

guide() (
  cd guide
  npm ci --no-audit --no-fund
  npm run check
  npm run build
)

case "$mode:$#" in
  all:0 | all:1) hygiene; rust_lint; rust_test; web; guide ;;
  hygiene:1) hygiene ;;
  rust:1) rust_lint; rust_test ;;
  lint:1) rust_lint ;;
  test:1) rust_test ;;
  web:1) web; guide ;;
  *) echo 'usage: bash .agents/gate.sh [all|hygiene|rust|lint|test|web]' >&2; exit 2 ;;
esac
# The node refuses to run as root, so the parts that run its tests say how they ran (docs/testing.md).
case "$mode" in
  all | rust | test)
    if [ "$(id -u)" -eq 0 ]; then
      echo "As root: the node's process tests started the node as user 65534, and its refusal of root was tested."
    else
      echo "Not root: the node's refusal of root was not tested (docs/testing.md)."
    fi ;;
esac
echo "Gate OK ($mode)."
