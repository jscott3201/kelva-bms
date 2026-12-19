#!/usr/bin/env bash
# ENGINE_PIN is the only pin of the engine: one 40-hex commit. Every engine git dependency in a
# manifest must name exactly that commit, so the engine crates are always taken as one set.
set -euo pipefail
pin=$(cat ENGINE_PIN)
[[ $pin =~ ^[0-9a-f]{40}$ ]] || { echo 'FAIL: ENGINE_PIN is not one 40-hex commit' >&2; exit 1; }
# Compared as a number: macOS pads the count with spaces.
[[ $(wc -l < ENGINE_PIN) -eq 1 ]] || { echo 'FAIL: ENGINE_PIN must be one line' >&2; exit 1; }
bad=$(git grep -n 'open-control-engine' -- 'Cargo.toml' 'crates/*/Cargo.toml' | grep 'git *=' | grep -v "rev *= *\"$pin\"" || true)
if [[ -n $bad ]]; then
  echo 'FAIL: engine dependency not pinned to ENGINE_PIN:' >&2
  echo "$bad" >&2
  exit 1
fi
echo "Engine pin consistent ($pin)."
