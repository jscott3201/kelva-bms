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
# With CDPATH set, cd looks for a relative folder there first, and prints the one it took.
unset CDPATH
cd "$(dirname "$0")/.."

classify() {
  local rust=false web=false seen=false path
  while IFS= read -r path; do
    [[ -n $path ]] || continue
    seen=true
    case $path in
      # The guide pages that a Rust test reads. The test module `guide` of kelva-node
      # (crates/kelva-node/tests/configuration/guide.rs) checks the sample of the configuration
      # file, and the one of kelva-api (crates/kelva-api/src/tests/guide.rs) sends the requests of
      # every page about the API.
      guide/src/content/docs/configure/write-the-configuration-file.md | \
        guide/src/content/docs/api/*) rust=true; web=true ;;
      # The user guide shares the web lane: both are Node builds, and the guide will show web's
      # components and theme.
      web/* | guide/*) web=true ;;
      # The guide's build writes its reference pages from the document that kelva-api keeps, and stops at
      # what it does not know there.
      crates/kelva-api/openapi.json) rust=true; web=true ;;
      # The one Node release both workspaces and the web lane use, and the npm licence allow file,
      # which the web part reads (hygiene, which always runs, checks that it parses).
      .node-version | npm-licences.toml) web=true ;;
      # cargo-deny reads deny.toml, and so does the web part's npm licence check.
      deny.toml) rust=true; web=true ;;
      crates/* | bench/* | Cargo.toml | Cargo.lock | rust-toolchain.toml | rustfmt.toml | \
        clippy.toml | ENGINE_PIN | .config/* | .cargo/*) rust=true ;;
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
      # A squash merge pushes one commit with one parent. Anything else runs all: several commits,
      # a new branch, or a merge commit, such as a release merged into main, which carries every
      # commit of the branch it merges.
      local parent=''
      if ! git rev-parse --verify -q 'HEAD^2' >/dev/null; then
        parent=$(git rev-parse --verify -q 'HEAD^1') || true
      fi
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
  # The settings: the test that writes the file runs in the Rust lane, and what holds the guide's list to it in
  # hygiene, which has no lane.
  check 'rust=true web=false' crates/kelva-base/src/settings/register.rs
  check 'rust=true web=false' crates/kelva-base/settings-register.json
  check 'rust=false web=true' guide/src/content/docs/configure/settings.md
  check 'rust=true web=true' crates/kelva-api/openapi.json
  check 'rust=true web=false' bench/crates/kelva-bench-device/src/lib.rs
  check 'rust=true web=false' bench/crates/kelva-bench-device/README.md docs/testing.md
  check 'rust=true web=false' Cargo.lock
  check 'rust=true web=false' .config/nextest.toml
  check 'rust=true web=false' ENGINE_PIN
  check 'rust=true web=true' deny.toml
  check 'rust=false web=true' web/src/main.tsx
  check 'rust=false web=true' guide/src/content/docs/index.md guide/package-lock.json
  check 'rust=true web=true' guide/src/content/docs/configure/write-the-configuration-file.md
  check 'rust=true web=true' guide/src/content/docs/api/command-a-point.md
  check 'rust=true web=true' guide/src/content/docs/api/a-new-page.md
  check 'rust=true web=true' guide/src/content/docs/api/reference/points.mdx
  check 'rust=false web=true' guide/src/content/docs/configure/run-and-stop-the-node.md
  check 'rust=false web=true' docs/agents/README.md web/package-lock.json
  check 'rust=false web=true' .node-version
  check 'rust=false web=true' npm-licences.toml
  check 'rust=true web=true' .github/workflows/gate.yml
  check 'rust=true web=true' .agents/gate.sh
  check 'rust=true web=true' scripts/ci-lanes.sh
  check 'rust=true web=true' scripts/notes.md
  check 'rust=true web=true' .gitignore
  check 'rust=true web=true' a-new-top-level-file
  check 'rust=true web=true' ''
  check 'rust=true web=false' rust-toolchain.toml rustfmt.toml clippy.toml .cargo/config.toml
  check 'rust=true web=true' crates/kelva-api/src/lib.rs web/src/main.tsx
  check 'rust=true web=true' '"web/\303\251.ts"'
  event_cases
  [[ $failed == 0 ]] || exit 1
  echo 'CI lane rules hold.'
  finished=yes
}

# Shuts the machine's git out of the self-test: the repository that GIT_DIR names in a hook, and a
# person's settings (signing, hooks, an ignore file). First it points git at an empty repository, at an
# index that is not there and at settings that refuse a commit, so the self-test fails without the lines
# that drop them.
isolate_git() { # isolate_git <scratch folder>
  local name
  mkdir "$1/machine"
  printf '#!/bin/sh\necho "FAIL: ci-lanes: the self-test runs with the git settings of the machine" >&2\nexit 1\n' \
    > "$1/machine/pre-commit"
  chmod +x "$1/machine/pre-commit"
  printf '[commit]\ngpgSign = true\n[tag]\ngpgSign = true\n[core]\nhooksPath = "%s"\n' "$1/machine" \
    > "$1/machine/settings"
  # With GIT_DIR set, git init makes no repository here and writes to the one that GIT_DIR names.
  export GIT_DIR=$1/decoy
  (unset "${!GIT_@}" && GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git init -q "$1/elsewhere")
  [[ ! -e $1/decoy ]] || {
    echo 'FAIL: ci-lanes: git init wrote to the repository that GIT_DIR named' >&2
    exit 1
  }
  export GIT_DIR=$1/elsewhere/.git GIT_INDEX_FILE=$1/index-of-the-machine
  export GIT_CONFIG_GLOBAL=$1/machine/settings

  # Every variable of git, not only those of `git rev-parse --local-env-vars`: a template folder has
  # hooks too. The one that names the settings is not dropped but set, or git would read ~/.gitconfig.
  for name in "${!GIT_@}"; do
    [[ $name == GIT_CONFIG_GLOBAL ]] || unset "$name"
  done
  # Settings of its own, not none: with none, git still reads `ignore` and `attributes` in ~/.config/git.
  printf '[core]\nexcludesFile = /dev/null\nattributesFile = /dev/null\n' > "$1/settings"
  export GIT_CONFIG_GLOBAL=$1/settings GIT_CONFIG_NOSYSTEM=1 GIT_ATTR_NOSYSTEM=1
}

# Runs when the self-test ends, however it ends.
finished=
leave() { # leave <scratch folder>
  local status=$? elsewhere=$1/elsewhere/.git
  # After an error of `set -u`, bash 3.2 gives an EXIT trap the status 0.
  if [[ $status == 0 && $finished != yes ]]; then
    echo 'FAIL: ci-lanes: the self-test ended early, and the cases after that did not run' >&2
    status=1
  fi
  if [[ ! -d $elsewhere ]]; then
    echo 'FAIL: ci-lanes: the self-test ended before its throwaway repository was made' >&2
    status=1
  elif [[ -e $1/index-of-the-machine || $(git --git-dir="$elsewhere" rev-list --all --count) != 0 ||
    -n $(git --git-dir="$elsewhere" for-each-ref) ]]; then
    echo 'FAIL: ci-lanes: the self-test wrote to the repository or the index that a hook names' >&2
    status=1
  fi
  rm -rf "$1"
  exit "$status"
}

# from_event against real histories in a scratch repository: which commit a change is diffed
# against, and that every history it cannot read runs every lane.
event_cases() {
  local tmp main
  tmp=$(mktemp -d)
  # Expanded now: tmp is local to this function.
  # shellcheck disable=SC2064
  trap "leave '$tmp'" EXIT
  isolate_git "$tmp"
  (
    cd "$tmp"
    g() { git -c user.name=gate -c user.email=gate@invalid -c init.defaultBranch=development "$@"; }
    g init -q repo && cd repo
    mkdir -p docs crates/a && echo a > docs/a.md && echo a > crates/a/lib.rs
    g add -A && g commit -qm base
    g checkout -qb docs-change && echo b >> docs/a.md && g commit -qam docs
    g checkout -qb two-commits && echo c >> docs/a.md && g commit -qam docs-again
    g checkout -qb rust-change development && echo b >> crates/a/lib.rs && g commit -qam rust
    g checkout -q --detach development && g merge -q --no-ff docs-change -m merge-docs
    g tag merge-docs
    g checkout -q --detach development && g merge -q --no-ff rust-change -m merge-rust
    g tag merge-rust
    # A release: a merge commit on the branch it lands on, carrying every commit of the merged one.
    g checkout -q --detach development && g merge -q --no-ff two-commits -m merge-release
    g tag merge-release
  )
  local repo=$tmp/repo
  main=$(git -C "$repo" rev-parse development)
  event() { # event <want> <name> <checkout> EVENT_NAME BEFORE
    local want=$1 name=$2 got
    git -C "$repo" checkout -q --detach "$3"
    got=$(cd "$repo" && EVENT_NAME=$4 BEFORE=$5 from_event 2>/dev/null | tr '\n' ' ')
    if [[ $got != "$want " ]]; then
      echo "FAIL: ci-lanes event $name: got '$got', want '$want'" >&2
      failed=1
    fi
  }
  event 'rust=false web=false' a_docs_pull_request_diffs_against_its_base merge-docs pull_request ''
  event 'rust=true web=false' a_rust_pull_request_diffs_against_its_base merge-rust pull_request ''
  event 'rust=true web=true' a_pull_request_checkout_with_no_second_parent docs-change pull_request ''
  event 'rust=false web=false' a_squash_push_diffs_against_its_parent docs-change push "$main"
  event 'rust=true web=true' a_push_of_several_commits two-commits push "$main"
  # Its first parent is the commit before the push, and its net change is docs only.
  event 'rust=true web=true' a_push_of_a_merge_commit_that_carries_several_commits merge-release \
    push "$main"
  event 'rust=true web=true' a_push_that_creates_a_branch docs-change push \
    0000000000000000000000000000000000000000
  event 'rust=true web=true' a_scheduled_run docs-change schedule ''
  event 'rust=true web=true' a_dispatched_run docs-change workflow_dispatch ''
  event 'rust=true web=true' a_merge_commit_whose_first_parent_is_not_the_before_commit \
    merge-release push "$(git -C "$repo" rev-parse docs-change)"
  # A clone too shallow to hold the parent cannot be diffed.
  git clone -q --depth 1 "file://$repo" "$tmp/shallow" 2>/dev/null
  local got depth clone
  got=$(cd "$tmp/shallow" && EVENT_NAME=push BEFORE=$main from_event 2>/dev/null | tr '\n' ' ')
  if [[ $got != 'rust=true web=true ' ]]; then
    echo "FAIL: ci-lanes event a_clone_without_the_parent: got '$got'" >&2
    failed=1
  fi
  # A merge commit cloned as CI checks it out (depth 2: both parents present) and with none.
  for depth in 2 1; do
    clone=$tmp/merge-$depth
    git clone -q --depth "$depth" --branch merge-release "file://$repo" "$clone" 2>/dev/null
    got=$(cd "$clone" && EVENT_NAME=push BEFORE=$main from_event 2>/dev/null | tr '\n' ' ')
    if [[ $got != 'rust=true web=true ' ]]; then
      echo "FAIL: ci-lanes event a_shallow_clone_of_a_merge_commit (depth $depth): got '$got'" >&2
      failed=1
    fi
  done
}

case "${1:-}:$#" in
  :0) from_event ;;
  --paths:1) classify ;;
  --self-test:1) self_test ;;
  *) echo 'usage: bash scripts/ci-lanes.sh [--paths|--self-test]' >&2; exit 2 ;;
esac
