#!/usr/bin/env python3
"""Hold the node's crates to the graph AGENTS.md gives them ("Layout").

    python3 scripts/check-crate-graph.py               check this tree; needs cargo (gate lint)
    python3 scripts/check-crate-graph.py --members     print each workspace member, one a line, for
                                                       the gate's build of each crate alone (lint)
    python3 scripts/check-crate-graph.py --self-test   check the rules against fixed cases
                                                       (gate hygiene)

It reads what cargo resolved with every feature on, and refuses what the rules in the modules beside it name.
Each of them has its rules, what to do about a finding, and the cases of the self-test about them:

- crate_graph_order.py: which crate of the node may use which. The table of the layers, LAYERS, is in this file.
- crate_graph_for_tests.py: what is for tests only, and stays out of the binaries.
- crate_graph_kernel_clock.py: the lints, which forbid unsafe code in every crate but one, and who may name
  that one.

crate_graph_fixture.py has the graph that the cases change. This file reads, puts the rules in their order,
and has the cases about more than one subject.

A graph that cannot be read, or that cargo printed without its resolved dependencies, is a
failure. The gate's lint part also builds each workspace member alone, so a crate that compiles
only because another member turns a feature on fails there.
"""

from __future__ import annotations

import importlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import tomllib
from collections.abc import Iterable
from pathlib import Path

import crate_graph_for_tests as for_tests
import crate_graph_kernel_clock as kernel_clock
import crate_graph_order as order
from crate_graph_fixture import STUB_CARGO, folders_of, graph, write_manifests

HERE = Path(__file__).resolve()
# From the top. Each layer: its name, its crates, and whether its crates may use each other. Only
# kelva-node wires crates together (AGENTS.md), so the binaries and the services do not use each
# other: one service reaches another through a port that kelva-node wires. The core shares because
# kelva-runtime hosts rules on kelva-points' values.
LAYERS = (
    ("the binaries", ("kelva-node", "kelva-cli"), False),
    ("the API", ("kelva-api",), False),
    ("the services", ("kelva-alarms", "kelva-faults", "kelva-history", "kelva-schedules"), False),
    ("the core", ("kelva-model", "kelva-points", "kelva-runtime"), True),
    ("the drivers", ("kelva-drivers",), False),
    ("the base", ("kelva-base", "kelva-kernel-clock"), False),
)
UNREAD = "FAIL: the crate graph cannot be read"
HEADER = "FAIL: the crate graph breaks the order in AGENTS.md, Layout:"


def joined(what: str, tables: Iterable[dict]) -> dict:
    """The tables of the modules as one. A name that two of them have is refused, or one of the two would be lost."""
    whole = {}
    for table in tables:
        if twice := sorted(whole.keys() & table.keys()):
            sys.exit(f"FAIL: check-crate-graph: two modules have the {what} {', '.join(twice)}")
        whole |= table
    return whole


SUBJECTS = (order, for_tests, kernel_clock)
# The hints and the cases of a module that is not listed would be lost without a word.
for file in sorted(HERE.parent.glob("crate_graph_*.py")):
    module = importlib.import_module(file.stem)
    if module not in SUBJECTS and (hasattr(module, "HINTS") or hasattr(module, "CASES")):
        sys.exit(f"FAIL: check-crate-graph: {file.name} has hints or cases and is not in SUBJECTS")
# One line after the findings for each rule they break, in this order.
HINTS = joined("rule", (subject.HINTS for subject in SUBJECTS))


def read_metadata() -> dict:
    try:
        run = subprocess.run(
            ["cargo", "metadata", "--locked", "--all-features", "--format-version", "1"],
            stdout=subprocess.PIPE,
        )
    except OSError as error:
        sys.exit(f"{UNREAD} without cargo: {error}")
    if run.returncode != 0:
        sys.exit(f"{UNREAD}: cargo metadata failed")
    try:
        metadata = json.loads(run.stdout)
    except ValueError:
        sys.exit(f"{UNREAD}: cargo metadata printed no JSON")
    shape = {"workspace_root": str, "workspace_members": list, "packages": list, "resolve": dict}
    if (
        not isinstance(metadata, dict)
        or any(not isinstance(metadata.get(key), kind) for key, kind in shape.items())
        or not isinstance(metadata["resolve"].get("nodes"), list)
    ):
        sys.exit(f"{UNREAD}: cargo metadata printed no resolved graph")
    return metadata


def read_manifest(path: str) -> dict:
    try:
        return tomllib.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        sys.exit(f"{UNREAD}: {error}")


def findings(metadata: dict) -> list[tuple[str, str]]:
    """Each way the graph breaks a rule, as the rule (a key of HINTS) and one line, in the order to print them."""
    root = os.path.realpath(metadata["workspace_root"])
    packages = {package["id"]: package for package in metadata["packages"]}

    def under(package: str, folder: str) -> bool:
        manifest = os.path.realpath(packages[package]["manifest_path"])
        return manifest.startswith(os.path.join(root, folder) + os.sep)

    crates = {packages[p]["name"]: p for p in packages if under(p, "crates")}
    if not crates:
        sys.exit("FAIL: cargo resolves no package under crates/, so nothing was checked")
    if found := order.misplaced(LAYERS, crates):
        return found
    deps = {node["id"]: node["deps"] for node in metadata["resolve"]["nodes"]}

    found = order.against_the_order(LAYERS, packages, crates, deps)
    found += for_tests.features_for_tests(packages, crates[for_tests.BASE], lambda p: under(p, "bench"))
    for user in sorted(packages, key=lambda user: packages[user]["name"]):
        name = packages[user]["name"]
        found += kernel_clock.asks_the_kernel(name, deps[user], crates[kernel_clock.WITH_UNSAFE])
        found += for_tests.libraries_for_tests(name, deps[user], packages)
    ours = [package for package in packages.values() if package["source"] is None]
    return found + kernel_clock.without_the_lints(root, ours, read_manifest)


def check() -> None:
    found = findings(read_metadata())
    if found:
        rules = {rule for rule, _ in found}
        sys.exit(
            "\n".join(
                [HEADER]
                + [line for _, line in found]
                + [hint for rule, hint in HINTS.items() if rule in rules]
            )
        )
    print(
        "The crate graph keeps its layers, what is for tests only stays out of the binaries, every crate "
        f"takes the workspace's lints, and only {kernel_clock.DECIDES} asks the kernel about its clock."
    )


def members() -> None:
    metadata = read_metadata()
    names = {package["id"]: package["name"] for package in metadata["packages"]}
    found = sorted(names[member] for member in metadata["workspace_members"])
    if not found:
        sys.exit("FAIL: cargo resolves no workspace member, so nothing would be built")
    print("\n".join(found))


ABOUT_SEVERAL_SUBJECTS = {
    "a_graph_that_keeps_every_rule": {},
    "a_misplaced_crate_stops_the_other_rules": {
        "entries": {
            ("kelva-drivers", "kelva-api", None): [],
            ("kelva-cli", "kelva-points", None): [],
            ("kelva-history", "kelva-base", None): for_tests.CLOCK_ON,
        },
        "folders": {"kelva-newcomer": "crates/kelva-newcomer"},
        "refused": {"table": [f"kelva-newcomer: {order.NO_LAYER}"]},
    },
    "three_rules_broken_at_once": {
        "entries": {
            ("kelva-drivers", "kelva-api", None): [],
            ("kelva-cli", "kelva-points", None): [],
            ("kelva-history", "kelva-base", None): for_tests.CLOCK_ON,
        },
        "refused": {
            "layer": [
                "kelva-drivers -> kelva-api (normal): the drivers may not use the API, "
                "a layer above"
            ],
            "tool": [f"kelva-cli -> kelva-points (normal): {order.ONLY_BASE}"],
            "clock": ["kelva-history: [dependencies] kelva-base turns on simulated-clock"],
        },
    },
    # `layer` and `tool` are found crate by crate, `trust` and `library` package by package: their lines alternate.
    "the_printed_order_when_every_rule_but_the_table_is_broken": {
        "entries": {
            ("kelva-base", "kelva-drivers", None): [],
            ("kelva-cli", "kelva-node", None): [],
            ("kelva-points", "kelva-faults", None): [],
            ("kelva-history", "kelva-base", None): ["fault-injection", "journal-schemas", "simulated-clock"],
            ("kelva-node", "kelva-base", None): for_tests.CLOCK_ON,
            ("kelva-base", "shuttle", None): [],
            ("kelva-bench-device", "shuttle", None): [],
            ("kelva-bench-device", "kelva-kernel-clock", None): [],
            ("kelva-points", "kelva-kernel-clock", None): [],
        },
        "lints": {"": kernel_clock.LINTS[""].replace("forbid", "deny"), "kelva-alarms": "", "kelva-node": ""},
        "refused": [
            "kelva-base -> kelva-drivers (normal): the base may not use the drivers, a layer above",
            "kelva-cli -> kelva-node (normal): the binaries do not use each other",
            f"kelva-cli -> kelva-node (normal): {order.ONLY_BASE}",
            "kelva-points -> kelva-faults (normal): the core may not use the services, a layer above",
            "kelva-history: [dependencies] kelva-base turns on simulated-clock",
            "kelva-node: [dependencies] kelva-base turns on simulated-clock",
            "kelva-history: [dependencies] kelva-base turns on fault-injection",
            "kelva-history: [dependencies] kelva-base turns on journal-schemas",
            "kelva-base -> shuttle: for tests only",
            f"kelva-bench-device -> {kernel_clock.ASKS}",
            "kelva-bench-device -> shuttle: for tests only",
            f"kelva-points -> {kernel_clock.ASKS}",
            "Cargo.toml: unsafe_code is not forbidden",
            f"kelva-alarms: {kernel_clock.NO_LINTS}",
            f"kelva-node: {kernel_clock.NO_LINTS}",
            *(HINTS[rule] for rule in ("layer", "tool", "clock", "faults", "schemas", "library", "lints", "trust")),
        ],
    },
}
CASES = joined("case", (ABOUT_SEVERAL_SUBJECTS, *(subject.CASES for subject in SUBJECTS)))
# The check runs in the Rust lane, so each file that can break a rule turns that lane on.
INPUTS = (
    "Cargo.toml",
    "Cargo.lock",
    "crates/kelva-base/Cargo.toml",
    "crates/kelva-cli/Cargo.toml",
    "crates/kelva-newcomer/Cargo.toml",
    "bench/crates/kelva-bench-device/Cargo.toml",
    "scripts/check-crate-graph.py",
    "scripts/crate_graph_fixture.py",
    "scripts/crate_graph_for_tests.py",
    "scripts/crate_graph_kernel_clock.py",
    "scripts/crate_graph_order.py",
    ".agents/gate.sh",
)


def self_test() -> None:
    failures = []
    with tempfile.TemporaryDirectory() as tmp:
        cargo = Path(tmp) / "bin" / "cargo"
        cargo.parent.mkdir()
        cargo.write_text(STUB_CARGO, encoding="utf-8")
        cargo.chmod(0o755)
        tree = Path(tmp) / "tree"
        tree.mkdir()
        environment = os.environ | {"PATH": f"{cargo.parent}{os.pathsep}{os.environ['PATH']}"}

        def run(printed: dict | str | None, *arguments: str, script: Path = HERE) -> subprocess.CompletedProcess:
            """Runs this script on what cargo printed: a graph, raw text, or None for a cargo that
            fails."""
            file = tree / "graph.json"
            file.unlink(missing_ok=True)
            if printed is not None:
                text = printed if isinstance(printed, str) else json.dumps(printed)
                file.write_text(text, encoding="utf-8")
            command = [sys.executable, str(script), *arguments]
            return subprocess.run(command, cwd=tree, env=environment, capture_output=True, text=True)

        def expect(name: str, done: subprocess.CompletedProcess, refused: dict | list | str | None):
            """None: accepted. A string: refused with that one message. A list: refused with the
            header and these lines in their order. A dict: refused with the header, exactly the lines it
            lists, and the hint of each rule it names."""
            lines = done.stderr.splitlines()
            if refused is None:
                passed = done.returncode == 0
                want = "accepted"
            elif isinstance(refused, str):
                passed = done.returncode == 1 and lines == [refused]
                want = f"refused with {refused!r} alone"
            elif isinstance(refused, list):
                passed = done.returncode == 1 and lines == [HEADER, *refused]
                want = f"refused with {refused!r} in this order"
            else:
                hints = sorted(line for line in lines[1:] if line.startswith("To fix: "))
                block = sorted(line for line in lines[1:] if not line.startswith("To fix: "))
                passed = (
                    done.returncode == 1
                    and lines[:1] == [HEADER]
                    and block == sorted(line for listed in refused.values() for line in listed)
                    and hints == sorted(HINTS[rule] for rule in refused)
                )
                want = f"refused with {refused!r} and its hints alone"
            if not passed:
                failures.append(
                    f"FAIL: check-crate-graph {name}: want it {want}, got status "
                    f"{done.returncode}: {done.stdout}{done.stderr}"
                )

        for name, case in CASES.items():
            write_manifests(tree, LAYERS, case)
            expect(name, run(graph(str(tree), LAYERS, case)), case.get("refused"))
        expect("a_cargo_that_fails", run(None), f"{UNREAD}: cargo metadata failed")
        expect("a_cargo_that_prints_nothing", run(""), f"{UNREAD}: cargo metadata printed no JSON")
        no_graph = f"{UNREAD}: cargo metadata printed no resolved graph"
        expect("a_cargo_that_prints_an_empty_object", run("{}"), no_graph)
        unresolved = graph(str(tree), LAYERS, {}) | {"resolve": None}
        expect("a_graph_without_its_resolved_dependencies", run(unresolved), no_graph)
        expect(
            "a_cargo_that_fails_to_list_the_members",
            run(None, "--members"),
            f"{UNREAD}: cargo metadata failed",
        )
        expect("a_member_list_from_an_empty_object", run("{}", "--members"), no_graph)
        folders = folders_of(LAYERS)
        bench_only = {"folders": {name: None for name in folders if name != "kelva-bench-device"}}
        expect(
            "a_tree_without_node_crates",
            run(graph(str(tree), LAYERS, bench_only)),
            "FAIL: cargo resolves no package under crates/, so nothing was checked",
        )
        listed = run(graph(str(tree), LAYERS, {}), "--members")
        want = sorted(name for name, folder in folders.items() if not folder.startswith(".."))
        if listed.returncode != 0 or listed.stdout.split() != want:
            failures.append(
                f"FAIL: check-crate-graph --members: got {listed.stdout!r}{listed.stderr}"
            )
        empty = {"folders": {name: None for name in folders}}
        expect(
            "a_workspace_with_no_members",
            run(graph(str(tree), LAYERS, empty), "--members"),
            "FAIL: cargo resolves no workspace member, so nothing would be built",
        )
        unlisted = "crate_graph_newcomer.py has hints or cases and is not in SUBJECTS"
        # Each runs a copy of this check with one line more, in a module that it has or in one that is new.
        for name, subject, line, refused in (
            ("a_case_name_in_two_modules", "order", 'CASES["a_crate_without_lints"] = {}',
             "two modules have the case a_crate_without_lints"),
            ("a_rule_name_in_two_modules", "for_tests", 'HINTS["table"] = ""', "two modules have the rule table"),
            ("a_module_with_cases_that_is_not_listed", "newcomer", "CASES = {}", unlisted),
            ("a_module_with_hints_that_is_not_listed", "newcomer", "HINTS = {}", unlisted),
        ):
            copy = Path(tmp) / name
            copy.mkdir()
            for file in (HERE, *HERE.parent.glob("crate_graph_*.py")):
                shutil.copy(file, copy)
            with open(copy / f"crate_graph_{subject}.py", "a", encoding="utf-8") as module:
                module.write(f"{line}\n")
            done = run(graph(str(tree), LAYERS, {}), script=copy / HERE.name)
            expect(name, done, f"FAIL: check-crate-graph: {refused}")

    lanes = HERE.with_name("ci-lanes.sh")
    for path in INPUTS:
        done = subprocess.run(
            ["bash", str(lanes), "--paths"], input=f"{path}\n", capture_output=True, text=True
        )
        if "rust=true" not in done.stdout:
            failures.append(f"FAIL: check-crate-graph: a change to {path} skips its lane")
    if failures:
        sys.exit("\n".join(failures))
    print("Crate graph rules hold.")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif sys.argv[1:] == ["--members"]:
        members()
    elif not sys.argv[1:]:
        check()
    else:
        sys.exit("usage: python3 scripts/check-crate-graph.py [--members|--self-test]")
