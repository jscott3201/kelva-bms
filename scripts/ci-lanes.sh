#!/usr/bin/env bash
# Decides which CI lanes a change needs, so a change that cannot affect the Rust build or the web
# workspace does not pay for them. The hygiene part always runs.
#
#   bash scripts/ci-lanes.sh               in CI: diff the event's commits, print rust= and web=
#   bash scripts/ci-lanes.sh --paths       classify the changed paths read from stdin
#   bash scripts/ci-lanes.sh --self-test   check the rules below against fixed cases (gate hygiene)
#
# It fails closed: a path no rule names, an empty change list, an event it does not know or a
# history it cannot read turns every lane on. Skipping a lane is the only thing it can get wrong
# in the unsafe direction, so a new top-level path runs everything until a rule names it.
set -euo pipefail
cd "$(dirname "$0")/.."

classify() {
  local rust=false web=false seen=false path
  while IFS= read -r path; do
    [[ -n $path ]] || continue
    seen=true
    case $path in
      web/*) web=true ;;
      crates/* | Cargo.toml | Cargo.lock | rust-toolchain.toml | rustfmt.toml | clippy.toml | \
        deny.toml | ENGINE_PIN | .config/* | .cargo/*) rust=true ;;
      # Prose and agent kits: no build reads them. Markdown outside the root is not covered here,
      # because a crate or the web workspace may include it.
      docs/* | changelog.d/* | .claude/* | LICENSE-*) ;;
      *.md) [[ $path != */* ]] || { rust=true; web=true; } ;;
      *) rust=true; web=true ;;
    esac
  done
  [[ $seen == true ]] || { rust=true; web=true; }
  echo "rust=$rust"
  echo "web=$web"
}

every_lane() {
  echo "ci-lanes: $1; every lane runs" >&2
  printf 'rust=true\nweb=true\n'
}

from_event() {
  local base=''
  case ${EVENT_NAME:-} in
    pull_request)
      # The pull request checkout is GitHub's merge commit: its first parent is the base tip.
      if git rev-parse --verify -q 'HEAD^2' >/dev/null; then
        base=$(git rev-parse --verify -q 'HEAD^1') || true
      fi
      ;;
    push)
      # A squash merge pushes one commit. Anything else (several commits, a new branch) runs all.
      local parent
      parent=$(git rev-parse --verify -q 'HEAD^1') || true
      [[ -n $parent && ${BEFORE:-} == "$parent" ]] && base=$parent
      ;;
  esac
  if [[ -z $base ]]; then
    every_lane "event '${EVENT_NAME:-unset}' has no single base commit to diff"
    return
  fi
  local paths
  paths=$(git diff --name-only --no-renames "$base" HEAD) || { every_lane 'git diff failed'; return; }
  echo "ci-lanes: $(wc -l <<<"$paths") changed path(s) since ${base:0:12}" >&2
  classify <<<"$paths"
}

self_test() {
  local failed=0 got want paths
  check() {
    want=$1; shift
    paths=$(printf '%s\n' "$@")
    got=$(classify <<<"$paths" | tr '\n' ' ')
    if [[ $got != "$want " ]]; then
      echo "FAIL: ci-lanes for [$*]: got '$got', want '$want'" >&2
      failed=1
    fi
  }
  check 'rust=false web=false' docs/design/runtime-host.md
  check 'rust=false web=false' README.md AGENTS.md changelog.d/AIO-1-x.md LICENSE-MIT
  check 'rust=false web=false' .claude/skills/kelva-gate/SKILL.md
  check 'rust=true web=false' crates/kelva-points/src/lib.rs
  check 'rust=true web=false' crates/kelva-api/README.md
  check 'rust=true web=false' Cargo.lock
  check 'rust=true web=false' .config/nextest.toml
  check 'rust=true web=false' ENGINE_PIN deny.toml
  check 'rust=false web=true' web/src/main.tsx
  check 'rust=false web=true' docs/agents/README.md web/package-lock.json
  check 'rust=true web=true' .github/workflows/gate.yml
  check 'rust=true web=true' .agents/gate.sh
  check 'rust=true web=true' scripts/ci-lanes.sh
  check 'rust=true web=true' scripts/notes.md
  check 'rust=true web=true' .gitignore
  check 'rust=true web=true' a-new-top-level-file
  check 'rust=true web=true' ''
  [[ $failed == 0 ]] || exit 1
  echo 'CI lane rules hold.'
}

case "${1:-}:$#" in
  :0) from_event ;;
  --paths:1) classify ;;
  --self-test:1) self_test ;;
  *) echo 'usage: bash scripts/ci-lanes.sh [--paths|--self-test]' >&2; exit 2 ;;
esac
