#!/usr/bin/env bash
# The gate: the single source of the build, lint and test commands. Every one that CI runs is a part
# of this script, so a green local run and a green CI run execute the same commands. Beside it, the
# workflows only install the tools, publish the coverage reports and the user guide, and run
# scripts/ci-lanes.sh, scripts/check-profiles.py --digest, scripts/ci-ok.sh and scripts/guide-source.sh,
# which choose the lanes, name the Rust caches, decide CI OK and say whether a commit's guide may be
# published, and the ARM64 run's check of the commit it tests.
#
#   bash .agents/gate.sh            every part
#   bash .agents/gate.sh hygiene    tracked-file scan, file size, dependency pins, the build profiles
#                                   and the keys of the Rust caches, changelog fragments, CI lane,
#                                   CI OK, guide source, bench containment, crate graph, shipped build, npm
#                                   licence and coverage table rules, that a part with a trap is red when
#                                   it stops early, the exceptions from the check of clock reads, the one
#                                   place with unsafe code, the files that may have the raw value of a
#                                   secret or a personal value, the place of the files that only tests use,
#                                   the list of the design notes, the guide's list of the settings, what the part
#                                   `repeat` says and that nothing of it stays, which tests are named as slow
#                                   and when that is red, how many tests run at once; needs no toolchain and
#                                   no network
#   bash .agents/gate.sh rust       the lint and test parts together
#   bash .agents/gate.sh lint       the engine pin against the library's, the bench kept out of the
#                                   node, the crate graph, fmt, clippy, each crate checked alone,
#                                   rustdoc, cargo-deny (check builds), then the part `clocks`
#   bash .agents/gate.sh clocks     no read of a clock around the node's clock port, and that the check
#                                   for it refuses one; then the node and the `kelva` tool each alone
#                                   in the release profile: no read of a clock around the port in it,
#                                   built with warnings denied, and without the clocks that a test
#                                   steps and the faults that it puts into a part. All of it is about
#                                   the target it runs on, so the ARM64 run has it too.
#   bash .agents/gate.sh test       nextest, doctests (full test builds), then the name of each test that
#                                   took longer than a test may (docs/testing.md, "How long a test may take").
#                                   Three tests run at once for each core that it may use, or as many as
#                                   NEXTEST_TEST_THREADS says. The part `coverage` does the same.
#   bash .agents/gate.sh web        typecheck, lint and format check, build and tests of the web
#                                   workspace, and the user guide's check and build (a broken
#                                   internal link fails it); then each one's npm licences. It names
#                                   the running Node when that is not the one .node-version pins,
#                                   and carries on.
#   bash .agents/gate.sh coverage [<crate>...]
#                                   which lines and regions the tests reach, for every crate or the
#                                   crates named: a table and an lcov report in target/llvm-cov/. It
#                                   measures and checks nothing, so it is not one of "every part",
#                                   but a failing test fails it. CI runs it once a day. It needs
#                                   cargo-llvm-cov and the toolchain's llvm-tools (docs/testing.md,
#                                   "Coverage").
#   bash .agents/gate.sh loads      one minute of each design load of the bench in the release profile, with
#                                   a reader that holds every value against the plan (docs/testing.md,
#                                   "Design loads"). The reports are in target/bench-load/. It takes four
#                                   minutes, so it is not one of "every part". CI runs it once a day.
#   bash .agents/gate.sh pages      checks the user guide and builds the copy for GitHub Pages into
#                                   guide/dist, under the address /kelva-bms/. The part `web` builds the
#                                   same pages for the node, under /help/, so this one is not one of
#                                   "every part". guide-pages.yml runs it before it publishes.
#   bash .agents/gate.sh repeat <filterset> [--minutes <n>] [--runs <n>]
#                                   the tests that nextest's filter expression names, again and again beside more
#                                   work than the cores can do: 200 runs or 10 minutes, whichever is over first. It
#                                   names each test that was red, and how often (docs/testing.md, "Tests again and
#                                   again under load"). It is not one of "every part". CI runs it once a day for
#                                   every test.
#
# CI runs `lint` and `test` as two parallel jobs, each with its own cache, and skips a lane the
# change cannot affect (scripts/ci-lanes.sh decides, and fails closed). Locally, `rust` runs both.
set -euo pipefail
cd "$(dirname "$0")/.."
repo=$(pwd -P)
mode=${1:-all}
# Set on the last line of a part that has an EXIT trap. After an error of `set -u`, the bash of macOS (3.2)
# gives such a trap the status 0, so the trap ends red when this is not set (scripts/check-exit-traps.py).
finished=

hygiene() {
  bash scripts/check-tracked-files.sh
  python3 scripts/check-file-size.py --self-test
  python3 scripts/check-file-size.py
  bash scripts/check-pins.sh --self-test
  bash scripts/check-pins.sh --manifests
  python3 scripts/check-profiles.py --self-test
  python3 scripts/check-profiles.py
  python3 scripts/changelog.py --self-test
  python3 scripts/changelog.py check
  bash scripts/ci-lanes.sh --self-test
  bash scripts/ci-ok.sh --self-test
  bash scripts/guide-source.sh --self-test
  python3 scripts/check-exit-traps.py --self-test
  python3 scripts/check-exit-traps.py
  python3 scripts/check-lane-inputs.py
  python3 scripts/check-bench-containment.py --self-test
  python3 scripts/check-crate-graph.py --self-test
  python3 scripts/rust_text.py
  python3 scripts/check-clock-exceptions.py
  python3 scripts/check-unsafe-code.py
  python3 scripts/check-raw-values.py
  python3 scripts/check-shipped-build.py --self-test
  python3 scripts/check-npm-licences.py --self-test
  python3 scripts/coverage-table.py --self-test
  python3 scripts/repeat-tests.py --self-test
  python3 scripts/slow-tests.py --self-test
  python3 scripts/tests_at_once.py --self-test
  python3 scripts/check-test-modules.py
  python3 scripts/check-journal-kinds.py
  python3 scripts/check-design-index.py
  python3 scripts/check-settings-reference.py --self-test
  python3 scripts/check-settings-reference.py
}

rust_lint() {
  bash scripts/check-pins.sh
  python3 scripts/check-bench-containment.py
  python3 scripts/check-crate-graph.py
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets --locked -- -D warnings
  # Each workspace member alone, with only the features its own dependencies turn on. The build
  # above unifies every member's features, so a crate that compiles only because another member
  # turns a feature on passes it. Cargo's `build.warnings` turns lint warnings into errors in local
  # packages, the workspace's crates and any path dependency; cargo caps the lints of registry and
  # git dependencies either way. Unlike RUSTFLAGS, it leaves the dependencies' builds as they are.
  local crates crate
  crates=$(python3 scripts/check-crate-graph.py --members)
  for crate in $crates; do
    echo "gate: cargo check -p $crate"
    CARGO_BUILD_WARNINGS=deny cargo check --locked -p "$crate"
  done
  RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --locked
  cargo deny --locked check
  clocks
}

# Call it directly, never in a condition or $(...), where bash clears set -e: a pass that fails would not
# stop it.
clocks() {
  # What a site runs reads time through the clock port alone (kelva_base::clock). The lint that finds
  # the other reads is off in the workspace, because a test may read any clock. So this pass leaves
  # out the tests, and the bench. A read that has to stay says why at its place, and one that says so
  # without need fails too (docs/testing.md, "Clock reads").
  clock_lint --workspace --exclude 'kelva-bench-*' --lib --bins --all-features
  clock_lint_refuses
  # The binaries a site runs, in the profile it runs them in: overflow checks on (Cargo.toml). A
  # warning only this profile shows fails here; cargo caps the lints of non-path dependencies.
  # One build each: together, cargo would unify features and build the tool with the store.
  release_build kelva-node kelva-node
  release_build kelva-cli kelva
}

# clock_lint <what cargo is to look at>: refuses a read of a clock around the port in it, and an exception that
# is not an `expect` with a reason. The list is the root's: clippy would take a clippy.toml that lies nearer to
# a crate instead.
clock_lint() {
  CLIPPY_CONF_DIR="$repo" cargo clippy --locked "$@" -- -D warnings -D clippy::disallowed_methods \
    -D clippy::allow_attributes -D clippy::allow_attributes_without_reason
}

# Shows that `clock_lint` refuses anything: a file of the bench has a read for each of its three lints. It has to
# fail for these three, each once, and for nothing else.
clock_lint_refuses() {
  local said found want='"code":"clippy::allow_attributes"
"code":"clippy::allow_attributes_without_reason"
"code":"clippy::disallowed_methods"'
  if said=$(clock_lint --workspace --example refused_reads --message-format=json 2>&1); then
    echo "FAIL: the check of clock reads passes bench/crates/kelva-bench-clock/examples/refused_reads.rs"
    return 1
  fi
  if ! found=$(grep -o '"code":"[^"]*"' <<<"$said" | LC_ALL=C sort) || [ "$found" != "$want" ]; then
    printf '%s\n' "$said" "FAIL: the check of clock reads does not refuse refused_reads.rs for its three lints alone"
    return 1
  fi
  echo "The check of clock reads refuses a read that no exception is for."
}

# release_build <crate> <binary>: the binary as a site gets it. Code that is only in this profile, or only
# without the features of the tests, is in no other build, so the reads of a clock are looked for here once more.
# Cargo's own account of the build then goes to the check that it has nothing that is for tests only. Both have the
# same RUSTFLAGS, so that they share the build scripts.
release_build() {
  RUSTFLAGS='-D warnings' clock_lint --release -p "$1"
  RUSTFLAGS='-D warnings' cargo build --release --locked -p "$1" \
    --message-format=json-render-diagnostics |
    python3 scripts/check-shipped-build.py "$2"
}

# Sets how many tests nextest runs at once, and says so, because nextest does not. What a person has set stays as it is,
# also an empty text, and nextest judges it. A flag for nextest would win over the variable, so there is none.
set_tests_at_once() {
  local numbers cores origin='set by a person in NEXTEST_TEST_THREADS'
  if [ -z "${NEXTEST_TEST_THREADS+set}" ]; then
    # A step of its own: an `export` of `$(...)` would go on when the script fails.
    numbers=$(python3 scripts/tests_at_once.py)
    [[ $numbers =~ ^[0-9]+\ [0-9]+$ ]] || { echo "gate: no number of tests and cores: '$numbers'" >&2; return 1; }
    read -r NEXTEST_TEST_THREADS cores <<< "$numbers"
    export NEXTEST_TEST_THREADS
    origin="worked out for $cores core(s)"
  fi
  echo "gate: tests at once: '$NEXTEST_TEST_THREADS', $origin"
}

# nextest ends with 0 when every test was green and with 100 when one was red. Then there is a report, and the time of
# each test is judged from it. With any other status nextest has said why it has no result, and nobody asks for a
# report. `||` switches `set -e` off for the command in front of it, so each status is kept, and the part ends with the
# first that is red.
rust_test() {
  local report=target/nextest/ci/junit.xml ran=0 docs=0 late=0
  set_tests_at_once
  # Never the report of an earlier run.
  rm -f "$report"
  cargo nextest run --workspace --locked --profile ci --no-tests=fail || ran=$?
  [ "$ran" -ne 0 ] || cargo test --workspace --doc --locked || docs=$?
  case $ran in 0 | 100) python3 scripts/slow-tests.py "$report" || late=$? ;; esac
  [ "$ran" -eq 0 ] || return "$ran"
  [ "$docs" -eq 0 ] || return "$docs"
  return "$late"
}

coverage() {
  local reports=target/llvm-cov members crate selected=()
  members=$(python3 scripts/check-crate-graph.py --members)
  # shellcheck disable=SC2086 # one word a crate
  [ $# -gt 0 ] || set -- $members
  for crate in "$@"; do
    if ! grep -qxF -e "$crate" <<< "$members"; then
      echo "gate: no crate of this workspace is named '$crate'" >&2
      exit 2
    fi
    selected+=(-p "$crate")
  done
  # Without llvm-tools, stop and name the command that installs them, instead of installing them.
  export CARGO_LLVM_COV_SETUP=no
  # A run that fails leaves no table behind, not even an earlier one.
  rm -rf "$reports"
  mkdir -p "$reports"
  # The report reads every test binary of the workspace in the tool's own target folder, not only the
  # ones this run built. A binary left from older source would count lines that are no longer there.
  # This removes the workspace's crates and keeps the dependencies.
  cargo llvm-cov clean --workspace
  set_tests_at_once
  # Every feature, so that a crate measured alone is the crate the whole workspace builds:
  # kelva-base alone has no node store. A crate with code and no test has 0 % and is no failure.
  cargo llvm-cov nextest "${selected[@]}" --all-features --locked --profile ci --no-tests=warn \
    --lcov --output-path "$reports/lcov.info"
  cargo llvm-cov report "${selected[@]}" --json --summary-only --output-path "$reports/coverage.json"
  python3 scripts/coverage-table.py "$reports/coverage.json" "$@" > "$reports/table.unfinished"
  mv "$reports/table.unfinished" "$reports/table.md"
  cat "$reports/table.md"
}

# When a load fails, its report is kept and the next load still runs. The seed is fixed, so each run makes the same
# changes, and none is red because chance gave a class too few of them.
loads() {
  local reports=target/bench-load load failed=
  rm -rf "$reports"
  mkdir -p "$reports"
  for load in edge industrial-pc server; do
    cargo run --release --locked -p kelva-bench-load -- "$load" --check --seconds 60 --seed 7 \
      --list "$reports/$load.list" > "$reports/$load.json" || failed="$failed $load"
    cat "$reports/$load.json"
  done
  if [ -n "$failed" ]; then
    echo "gate: these loads failed, and the lines above say why:$failed" >&2
    return 1
  fi
}

# CI installs the Node release in .node-version. A local run on another release is told so, and
# goes on: both workspaces' engines floors and engine-strict decide what installs.
node_notice() {
  local pinned running
  pinned=$(tr -d '[:space:]' < .node-version)
  running=$(node --version)
  running=${running#v}
  if [ "$running" != "$pinned" ]; then
    echo "gate: notice: Node $running is running; .node-version pins $pinned, which CI uses."
  fi
}

# The npm licence check (scripts/check-npm-licences.py, npm-licences.json) learns which packages'
# code a build holds from a second build with source maps, written to a folder of its own outside
# dist/. This sets maps to that folder's physical path, so the paths in the maps lead back into the
# workspace. It is called directly, never in $(...), where bash clears set -e: a failed mktemp stops
# the gate here. A path that is empty, the root or inside the repository is refused before anything
# is built into it or the trap removes it.
make_maps_folder() {
  local made
  made=$(mktemp -d)
  maps=$(cd "$made" && pwd -P) || maps=''
  case $maps in
    '' | / | "$repo" | "$repo"/*)
      echo "gate: refused '$maps' as the folder for the source maps: it must be new and outside the repository" >&2
      exit 1 ;;
  esac
}

web() (
  cd web
  npm ci --no-audit --no-fund
  npm run typecheck
  npm run lint
  npm run build
  npm test
  make_maps_folder
  trap 'rm -rf "$maps"; [ "$finished" = yes ] || exit 1' EXIT
  # Errors only: the build above showed its warnings, and this one adds Vite's note that it will
  # not empty a folder outside the workspace, which names the temporary path.
  npm run --silent build -- --sourcemap --outDir "$maps" --logLevel error
  python3 ../scripts/check-npm-licences.py web "$maps"
  finished=yes
)

guide() (
  cd guide
  npm ci --no-audit --no-fund
  npm test
  npm run check
  npm run build
  make_maps_folder
  trap 'rm -rf "$maps"; [ "$finished" = yes ] || exit 1' EXIT
  # This second build is for GitHub Pages' address, so a link that is broken only there fails here too.
  GUIDE_BASE=/kelva-bms/ GUIDE_SOURCEMAPS=1 npm run --silent build -- --outDir "$maps" --silent
  python3 ../scripts/check-npm-licences.py guide "$maps"
  finished=yes
)

# The address GitHub Pages gives the guide: the repository's name.
pages() (
  cd guide
  npm ci --no-audit --no-fund
  npm run check
  GUIDE_BASE=/kelva-bms/ npm run build
)

case "$mode:$#" in
  all:0 | all:1) hygiene; rust_lint; rust_test; node_notice; web; guide ;;
  hygiene:1) hygiene ;;
  rust:1) rust_lint; rust_test ;;
  lint:1) rust_lint ;;
  clocks:1) clocks ;;
  test:1) rust_test ;;
  web:1) node_notice; web; guide ;;
  pages:1) node_notice; pages ;;
  loads:1) loads ;;
  # No "Gate OK": it measured, and checked nothing.
  coverage:*) coverage "${@:2}"; exit ;;
  # The script takes the place of this one, so that whoever kills the gate kills what has the load. It says itself
  # how it ended.
  repeat:*) exec python3 scripts/repeat-tests.py "${@:2}" ;;
  *) echo 'usage: bash .agents/gate.sh [all|hygiene|rust|lint|clocks|test|web|pages|loads|coverage [<crate>...]|repeat <filterset>]' >&2; exit 2 ;;
esac
# The node refuses to run as root, so the parts that run its tests say how they ran (docs/testing.md).
case "$mode" in
  all | rust | test)
    if [ "$(id -u)" -eq 0 ]; then
      echo "As root: the node's process tests started the node as user 65534, and its refusal of root was tested."
    else
      echo "Not root: the node's refusal of root was not tested (docs/testing.md)."
    fi
    # On Linux the test itself says whether it ran: it depends on what the system allows.
    if [ "$(uname -s)" != Linux ]; then
      echo "Not Linux: that the node reads the boot clock was not tested (docs/testing.md)."
    fi ;;
esac
echo "Gate OK ($mode)."
