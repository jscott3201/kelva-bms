#!/usr/bin/env bash
# The gate: the single source of the build, lint and test commands. CI calls this script and
# nothing else, so a green local run and a green CI run execute the same commands.
#
#   bash .agents/gate.sh            every part
#   bash .agents/gate.sh hygiene    tracked-file scan, pins, changelog fragments
#   bash .agents/gate.sh rust       fmt, clippy, rustdoc, nextest, doctests, cargo-deny
#   bash .agents/gate.sh web        typecheck, build and tests of the web workspace
set -euo pipefail
cd "$(dirname "$0")/.."
mode=${1:-all}

hygiene() {
  bash scripts/check-tracked-files.sh
  bash scripts/check-pins.sh
  python3 scripts/changelog.py check
}

rust() {
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets --locked -- -D warnings
  RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --locked
  cargo nextest run --workspace --locked --profile ci --no-tests=fail
  cargo test --workspace --doc --locked
  cargo deny check
}

web() (
  cd web
  npm ci --no-audit --no-fund
  npm run typecheck
  npm run build
  npm test
)

case "$mode:$#" in
  all:0 | all:1) hygiene; rust; web ;;
  hygiene:1) hygiene ;;
  rust:1) rust ;;
  web:1) web ;;
  *) echo 'usage: bash .agents/gate.sh [all|hygiene|rust|web]' >&2; exit 2 ;;
esac
echo "Gate OK ($mode)."
