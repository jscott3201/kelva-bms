#!/usr/bin/env bash
# Decides whether the user guide may be published from the commit that is checked out. The workflow
# guide-pages.yml runs it before it builds, whether a merge or a person started the run.
#
# Allowed, and only in a repository named kelva-bms, are:
# - development, until v0.2.0 is released: main still holds the guide of v0.1. The pull request that
#   prepares v0.2.0 takes that line out, and the start by a merge (docs/release.md, "Publish the guide").
# - main, when a release tag vX.Y.Z names the commit. A merge that was never tagged is no release.
#
# The name counts because GitHub Pages takes the site's address from it, and the guide is built for
# /kelva-bms/: under another name every link of the site would be broken.
#
# This stops a mistake, not an attack: a run uses the copy of the workflow and of this script that its
# own branch holds. What keeps other branches out is the rule of the environment github-pages in the
# repository's settings, which names the branches that may deploy.
#
#   GITHUB_REPOSITORY=<owner/name> GITHUB_REF=<ref> bash scripts/guide-source.sh
#                                                     the checkout needs its tags
#   bash scripts/guide-source.sh --self-test
set -euo pipefail

# Arguments: the repository, the ref, then the tags on the commit, one a line.
allowed() {
  [[ ${1#*/} == kelva-bms ]] || {
    echo "guide-source: the guide is built for /kelva-bms/, and this repository is '${1:-not named}'" >&2
    return 1
  }
  case $2 in
    refs/heads/development) ;;
    refs/heads/main)
      grep -qE '^v[0-9]+\.[0-9]+\.[0-9]+$' <<<"$3" || {
        echo "guide-source: main is published at a release only, and no tag vX.Y.Z names this commit" >&2
        return 1
      } ;;
    *)
      echo "guide-source: the guide is published from main or development, not from ${2:-no ref}" >&2
      return 1 ;;
  esac
}

from_checkout() {
  local tags
  tags=$(git tag --points-at HEAD)
  allowed "${GITHUB_REPOSITORY:-}" "${GITHUB_REF:-}" "$tags"
}

self_test() {
  local failed=0 script
  script=$(realpath "$0")
  expect() {
    local want=$1 got=yes
    allowed "${4-owner/kelva-bms}" "$2" "$3" 2>/dev/null || got=no
    [[ $got == "$want" ]] || { echo "guide-source self-test: '$2' with tags '$3' gave $got" >&2; failed=1; }
  }
  expect yes refs/heads/development ''
  expect yes refs/heads/main v0.2.0
  expect yes refs/heads/main $'nightly\nv0.10.1'
  expect no refs/heads/main ''
  expect no refs/heads/main v0.2.0-rc.1
  expect no refs/heads/main v0.1
  expect no refs/heads/main v0.100
  expect no refs/heads/main v0x2y0
  expect no refs/heads/main xv0.2.0
  expect no refs/heads/main-old v0.2.0
  expect no refs/heads/development-old ''
  expect no refs/heads/guide/development ''
  expect no refs/tags/v0.2.0 v0.2.0
  expect no refs/pull/7/merge ''
  expect no '' ''
  expect no refs/heads/main v0.2.0 owner/kelva
  expect no refs/heads/main v0.2.0 owner/kelva-bms-old
  expect no refs/heads/main v0.2.0 ''
  checkout_cases
  [[ $failed == 0 ]] || exit 1
  echo 'Guide source rules hold.'
}

# The call that the workflow makes, in a scratch repository: which tags count, and what it returns.
checkout_cases() {
  local tmp
  # Git sets GIT_DIR for a hook, and the scratch repository would then be the real one, whose v* tags
  # nobody can delete once they are pushed. A person's own settings (signing, hooks) stay out too.
  # shellcheck disable=SC2046 # one name a word
  unset $(git rev-parse --local-env-vars)
  export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
  tmp=$(mktemp -d)
  g() { git -C "$tmp" -c user.name=gate -c user.email=gate@invalid -c init.defaultBranch=main "$@"; }
  run() {
    local want=$1 got=yes
    (cd "$tmp" && GITHUB_REPOSITORY=${4-owner/kelva-bms} GITHUB_REF=$2 bash "$script") 2>/dev/null || got=no
    [[ $got == "$want" ]] || { echo "guide-source self-test: a checkout of $2, $3, gave $got" >&2; failed=1; }
  }
  g init -q && g commit -q --allow-empty -m one
  run no refs/heads/main 'no tag'
  run yes refs/heads/development 'no tag'
  run no refs/heads/other 'no tag'
  g tag -a v0.2.0 -m v0.2.0
  run yes refs/heads/main 'an annotated tag on the commit'
  g commit -q --allow-empty -m two
  run no refs/heads/main 'a tag on the commit before only'
  g tag v0.2.1
  run yes refs/heads/main 'a tag on the commit'
  run no refs/heads/main 'a tag on the commit, under the old name' owner/kelva
  run no refs/heads/main 'a tag on the commit, with no name' ''
  rm -rf "$tmp"
}

if [[ ${1:-} == --self-test ]]; then
  self_test
else
  from_checkout
fi
