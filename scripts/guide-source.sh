#!/usr/bin/env bash
# Decides whether the user guide may be published from the commit that is checked out. The workflow
# guide-pages.yml runs it before it builds.
#
# Allowed are:
# - development, until v0.2.0 is released: main still holds the guide of v0.1. The pull request that
#   prepares v0.2.0 takes that line out (docs/release.md, "Publish the guide").
# - main, when a release tag vX.Y.Z names the commit. A merge that was never tagged is no release.
#
# This stops a mistake, not an attack: a run uses the copy of the workflow and of this script that its
# own branch holds. What keeps other branches out is the rule of the environment github-pages in the
# repository's settings, which names the branches that may deploy.
#
#   GITHUB_REF=<ref> bash scripts/guide-source.sh     the checkout needs its tags
#   bash scripts/guide-source.sh --self-test
set -euo pipefail

# Arguments: the ref, then the tags on the commit, one a line.
allowed() {
  case $1 in
    refs/heads/development) ;;
    refs/heads/main)
      grep -qE '^v[0-9]+\.[0-9]+\.[0-9]+$' <<<"$2" || {
        echo "guide-source: main is published at a release only, and no tag vX.Y.Z names this commit" >&2
        return 1
      } ;;
    *)
      echo "guide-source: the guide is published from main or development, not from ${1:-no ref}" >&2
      return 1 ;;
  esac
}

self_test() {
  local failed=0
  expect() {
    local want=$1 got=yes
    allowed "$2" "$3" 2>/dev/null || got=no
    [[ $got == "$want" ]] || { echo "guide-source self-test: '$2' with tags '$3' gave $got" >&2; failed=1; }
  }
  expect yes refs/heads/development ''
  expect yes refs/heads/main v0.2.0
  expect yes refs/heads/main $'nightly\nv0.10.1'
  expect no refs/heads/main ''
  expect no refs/heads/main v0.2.0-rc.1
  expect no refs/heads/main v0.1
  expect no refs/heads/main xv0.2.0
  expect no refs/heads/main-old v0.2.0
  expect no refs/heads/guide/development ''
  expect no refs/tags/v0.2.0 v0.2.0
  expect no refs/pull/7/merge ''
  expect no '' ''
  [[ $failed == 0 ]] || exit 1
  echo 'Guide source rules hold.'
}

if [[ ${1:-} == --self-test ]]; then
  self_test
else
  allowed "${GITHUB_REF:-}" "$(git tag --points-at HEAD)"
fi
