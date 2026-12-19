#!/usr/bin/env bash
# The CI OK decision: the one required status passes only when every job that had to run
# succeeded. A job may be skipped only when scripts/ci-lanes.sh turned its lane off.
#
#   bash scripts/ci-ok.sh              in CI: read the job results and lanes from the environment
#   bash scripts/ci-ok.sh --self-test  check the decision against fixed cases (gate hygiene)
#
# Environment: RUST_LANE and WEB_LANE (true or false), and the result of each job: LANES, HYGIENE,
# RUST_LINT, RUST_TEST, WEB (success, failure, cancelled or skipped).
set -euo pipefail

# A job passes when it succeeded, or when it was skipped because its lane was off.
passed() { [[ $1 == success || ($1 == skipped && $2 == false) ]]; }

decide() {
  echo "lanes: rust=${RUST_LANE:-} web=${WEB_LANE:-}"
  echo "jobs: lanes=${LANES:-} hygiene=${HYGIENE:-} rust-lint=${RUST_LINT:-} rust-test=${RUST_TEST:-} web=${WEB:-}"
  [[ ${RUST_LANE:-} =~ ^(true|false)$ && ${WEB_LANE:-} =~ ^(true|false)$ ]] || return 1
  [[ ${LANES:-} == success && ${HYGIENE:-} == success ]] || return 1
  passed "${RUST_LINT:-}" "$RUST_LANE" || return 1
  passed "${RUST_TEST:-}" "$RUST_LANE" || return 1
  passed "${WEB:-}" "$WEB_LANE" || return 1
}

self_test() {
  local failed=0
  # case <want pass|fail> <name> RUST_LANE WEB_LANE LANES HYGIENE RUST_LINT RUST_TEST WEB
  case_() {
    local want=$1 name=$2 got=pass
    RUST_LANE=$3 WEB_LANE=$4 LANES=$5 HYGIENE=$6 RUST_LINT=$7 RUST_TEST=$8 WEB=$9 \
      decide >/dev/null || got=fail
    if [[ $got != "$want" ]]; then
      echo "FAIL: ci-ok $name: got $got, want $want" >&2
      failed=1
    fi
  }
  case_ pass every_lane_on_and_every_job_succeeded true true success success success success success
  case_ pass a_docs_change_skips_every_lane false false success success skipped skipped skipped
  case_ pass a_web_change_skips_the_rust_jobs false true success success skipped skipped success
  case_ fail a_lane_on_with_its_job_skipped true false success success success skipped skipped
  case_ fail the_web_lane_on_with_its_job_skipped true true success success success success skipped
  case_ fail a_lane_off_but_its_job_failed false false success success failure skipped skipped
  case_ fail a_lane_off_but_its_job_cancelled false true success success skipped cancelled success
  case_ fail the_lanes_job_failed_and_left_no_outputs '' '' failure success skipped skipped skipped
  case_ fail a_lane_output_that_is_not_a_boolean yes false success success success success skipped
  case_ fail hygiene_skipped false false success skipped skipped skipped skipped
  case_ fail hygiene_cancelled true true success cancelled success success success
  case_ fail a_test_failure true false success success success failure skipped
  [[ $failed == 0 ]] || exit 1
  echo 'CI OK rules hold.'
}

case "${1:-}:$#" in
  :0) decide ;;
  --self-test:1) self_test ;;
  *) echo 'usage: bash scripts/ci-ok.sh [--self-test]' >&2; exit 2 ;;
esac
