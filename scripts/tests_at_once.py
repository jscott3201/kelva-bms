#!/usr/bin/env python3
"""How many tests the gate runs at once: three for each core that it may use.

    python3 scripts/tests_at_once.py               print that number and the cores (gate test, coverage)
    python3 scripts/tests_at_once.py --self-test   check the rules below against fixed cases (gate hygiene)

nextest runs one for each core by itself, and its setting takes no multiple of them. Most tests wait, so that leaves a
machine half idle (docs/testing.md, "Keeping tests fast and independent"). repeat-tests.py imports both names.
The cores are those that the process may run on. A quota of CPU time, as a container can have, is not seen.
"""

from __future__ import annotations

import os
import sys
import tomllib
from pathlib import Path
from types import SimpleNamespace

TESTS_PER_CORE = 3


def cores(system: object = os) -> int:
    """How many cores this process may use. Only Linux can say less than all."""
    return len(system.sched_getaffinity(0)) if hasattr(system, "sched_getaffinity") else system.cpu_count() or 1


def self_test() -> None:
    failures = []

    def expect(case: str, got: object, want: object) -> None:
        if got != want:
            failures.append(f"FAIL: tests_at_once {case}: want {want!r}, got {got!r}")

    held = SimpleNamespace(sched_getaffinity=lambda _: {5}, cpu_count=lambda: 16)
    expect("held_to_one_core_of_16", cores(held), 1)
    expect("a_system_that_cannot_hold_it", cores(SimpleNamespace(cpu_count=lambda: 16)), 16)
    expect("a_system_that_does_not_know_its_cores", cores(SimpleNamespace(cpu_count=lambda: None)), 1)

    # `max-threads` keeps the tests of the group apart from each other, and `threads-required` all the others from them.
    with (Path(__file__).resolve().parent.parent / ".config/nextest.toml").open("rb") as file:
        nextest = tomllib.load(file)
    filters = [one.get("filter") for one in nextest["profile"]["default"]["overrides"] if "test-group" in one]
    expect("a_test_of_a_fixed_port_is_in_the_group", "test(/fixed_port/)" in filters, True)
    # An override with one of the two would let a test of the group run beside others.
    overrides = [one for profile in nextest["profile"].values() for one in profile.get("overrides", [])]
    lines = {(one.get("test-group"), one.get("threads-required")) for one in overrides}
    expect("an_override_has_both_lines_or_none", lines - {(None, None)}, {("fixed-resource", "num-test-threads")})
    expect("one_test_of_the_group_at_a_time", nextest["test-groups"], {"fixed-resource": {"max-threads": 1}})
    if failures:
        sys.exit("\n".join(failures))
    print("Rules for the tests that run at once hold.")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    else:
        print(TESTS_PER_CORE * cores(), cores())
