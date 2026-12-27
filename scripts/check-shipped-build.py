#!/usr/bin/env python3
"""Refuse a build of a binary that a site runs when it has something that is for tests only.

    cargo build --release -p <crate> --message-format=json-render-diagnostics |
      python3 scripts/check-shipped-build.py <binary>       check that build (gate lint)
    python3 scripts/check-shipped-build.py --self-test      check the rules below against fixed cases
                                                            (gate hygiene)

A site's node reads time through the production clock only, and no part of it fails on demand. kelva-base's
feature simulated-clock adds a clock that a test or the bench steps, fault-injection the faults that a
test puts into a part, and journal-schemas a check that writes files of the source.
scripts/check-crate-graph.py refuses the three in the manifests outside [dev-dependencies]. This looks at the result: cargo names every crate of a build, with the features that it
was built with. It refuses a build of the binary that holds

- kelva-base with simulated-clock, with fault-injection or with journal-schemas,
- tokio with test-util, which stops and steps the clock of every timer, or
- a crate of the bench, which has what steps the two clocks.

A build of tests holds them all: cargo test --workspace and cargo build --all-targets give a crate every
feature that the tests of any crate ask for. So nothing is ever packaged from one.

An account that cannot be read, that does not say that the build succeeded, or that names no such binary
or no kelva_base is a failure.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# What is for tests only: the target of a crate as cargo names it, and its features.
FOR_TESTS = {
    "kelva_base": ("fault-injection", "journal-schemas", "simulated-clock"),
    "tokio": ("test-util",),
}
HINT = (
    "Nothing is packaged from a build of tests. Build the binary alone, with the features that its own "
    "dependencies turn on (docs/testing.md, Clock reads)."
)


def check(binary: str, account) -> None:
    """Checks the build of `binary` that cargo tells of in `account`, one JSON message a line."""
    unread = f"FAIL: cargo's account of the build of {binary} cannot be used"
    built, is_whole = [], False
    try:
        for message in map(json.loads, account):
            if message["reason"] == "compiler-artifact":
                folder = Path(message["manifest_path"]).parent
                kinds = message["target"]["kind"]
                built.append((message["target"]["name"], kinds, folder, message["features"]))
            elif message["reason"] == "build-finished":
                is_whole = message["success"] is True
    except (ValueError, KeyError, TypeError) as error:
        sys.exit(f"{unread}: {error!r}")
    if not is_whole:
        sys.exit(f"{unread}: it does not say that the build succeeded")
    if not any(name == binary and "bin" in kinds for name, kinds, _, _ in built):
        sys.exit(f"{unread}: it names no binary {binary}")
    if not any(name == "kelva_base" for name, _, _, _ in built):
        sys.exit(f"{unread}: it names no kelva_base")
    found = [
        f"{name} is built with {feature}"
        for name, _, _, features in built
        for feature in FOR_TESTS.get(name, ())
        if feature in features
    ]
    found += [
        f"{folder.name} is a crate of the bench"
        for folder in sorted({folder for _, _, folder, _ in built})
        if ROOT / "bench" in folder.resolve().parents
    ]
    if found:
        head = f"FAIL: this build of {binary} is not one to ship, because it has what only tests may have:"
        sys.exit("\n".join([head, *found, HINT]))
    print(f"{binary} is built without a clock that can be stepped and without faults to put in.")


# What cargo prints of a build, as (target, its kind, the folder of its crate, its features), and what
# the check says of it, None where it accepts it.
NODE = ("kelva-node", "bin", "crates/kelva-node", [])
BASE = ("kelva_base", "lib", "crates/kelva-base", ["store"])
STEPPED = ("kelva_base", "lib", "crates/kelva-base", ["simulated-clock", "store"])
FAILING = ("kelva_base", "lib", "crates/kelva-base", ["fault-injection", "store", "tokio"])
TIMERS = ("tokio", "lib", "../registry/tokio-1.54.2", ["rt", "time"])
STEPPED_TIMERS = ("tokio", "lib", "../registry/tokio-1.54.2", ["rt", "test-util", "time"])
BENCH = ("kelva_bench_clock", "lib", "bench/crates/kelva-bench-clock", [])
CASES = {
    "a_node_built_alone": ([BASE, TIMERS, NODE], None),
    "a_node_with_the_clock_of_the_tests": ([STEPPED, TIMERS, NODE], "kelva_base is built with"),
    "a_build_that_holds_both_kelva_bases": ([BASE, STEPPED, NODE], "kelva_base is built with"),
    "a_node_whose_parts_can_be_made_to_fail": (
        [FAILING, TIMERS, NODE],
        "kelva_base is built with fault-injection",
    ),
    "a_node_with_the_check_of_the_schemas": (
        [("kelva_base", "lib", "crates/kelva-base", ["journal-schemas", "store"]), TIMERS, NODE],
        "kelva_base is built with journal-schemas",
    ),
    "a_node_whose_timers_can_be_stepped": ([BASE, STEPPED_TIMERS, NODE], "tokio is built with test-util"),
    "a_node_with_a_crate_of_the_bench": ([BASE, BENCH, NODE], "kelva-bench-clock is a crate of"),
    "a_feature_of_that_name_on_another_crate": (
        [BASE, ("tokio", "lib", "../registry/tokio-1.54.2", ["simulated-clock"]), NODE],
        None,
    ),
    "a_build_of_another_binary": (
        [BASE, ("kelva", "bin", "crates/kelva-cli", [])],
        "names no binary kelva-node",
    ),
    "a_library_with_the_name_of_the_binary": (
        [BASE, ("kelva-node", "lib", "crates/kelva-node", [])],
        "names no binary kelva-node",
    ),
    "a_build_without_kelva_base": ([NODE], "names no kelva_base"),
}
FINISHED = '{"reason": "build-finished", "success": true}'
FAILED = '{"reason": "build-finished", "success": false}'
# The check runs in the Rust lane, so each file that decides what it reads turns that lane on.
INPUTS = ("Cargo.toml", "crates/kelva-node/Cargo.toml", "scripts/check-shipped-build.py", ".agents/gate.sh")


def lines(build: list) -> list[str]:
    return [
        json.dumps({
            "reason": "compiler-artifact",
            "manifest_path": f"{ROOT}/{folder}/Cargo.toml",
            "target": {"name": name, "kind": [kind]},
            "features": features,
        })
        for name, kind, folder, features in build
    ]


def self_test() -> None:
    whole = lines([BASE, NODE])
    cases = {name: (lines(build) + [FINISHED], want) for name, (build, want) in CASES.items()} | {
        "a_build_that_failed": (whole + [FAILED], "does not say that the build succeeded"),
        "an_account_that_breaks_off": (whole, "does not say that the build succeeded"),
        "no_account": ([], "does not say that the build succeeded"),
        "text_that_is_no_json": (whole + ["warning: unused", FINISHED], "JSONDecodeError"),
        "a_message_without_a_reason": (["{}", *whole, FINISHED], "KeyError"),
        "a_message_that_is_no_object": (["1", *whole, FINISHED], "TypeError"),
    }
    failures = []
    for name, (account, want) in cases.items():
        done = subprocess.run(
            [sys.executable, os.path.abspath(__file__), "kelva-node"],
            input="\n".join(account),
            capture_output=True,
            text=True,
        )
        refused = done.returncode == 1 and done.stderr.startswith("FAIL: ")
        if not (done.returncode == 0 if want is None else refused and want in done.stderr):
            failures.append(
                f"FAIL: check-shipped-build {name}: want {want or 'it accepted'!r}, got status "
                f"{done.returncode}: {done.stdout}{done.stderr}"
            )
    for path in INPUTS:
        done = subprocess.run(
            ["bash", str(ROOT / "scripts" / "ci-lanes.sh"), "--paths"],
            input=f"{path}\n",
            capture_output=True,
            text=True,
        )
        if "rust=true" not in done.stdout:
            failures.append(f"FAIL: check-shipped-build: a change to {path} skips its lane")
    if failures:
        sys.exit("\n".join(failures))
    print("Shipped build rules hold.")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif len(sys.argv) == 2 and not sys.argv[1].startswith("-"):
        check(sys.argv[1], sys.stdin)
    else:
        sys.exit("usage: python3 scripts/check-shipped-build.py <binary>|--self-test")
