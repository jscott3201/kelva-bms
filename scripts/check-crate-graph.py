#!/usr/bin/env python3
"""Hold the node's crates to the graph AGENTS.md gives them ("Layout").

    python3 scripts/check-crate-graph.py               check this tree; needs cargo (gate lint)
    python3 scripts/check-crate-graph.py --members     print each workspace member, one a line, for
                                                       the gate's build of each crate alone (lint)
    python3 scripts/check-crate-graph.py --self-test   check the rules below against fixed cases
                                                       (gate hygiene)

It reads what cargo resolved with every feature on, and refuses:

- An edge against the layer order. Every crate in crates/ sits in one layer of LAYERS, and names
  only crates in a layer below its own, or in its own layer when that layer lets its crates share.
  Every kind of dependency counts, dev-dependencies too: a test that builds a crate above its own
  builds a second copy of its own crate. Cargo refuses a cycle, not an upward edge. A crate may name
  itself under [dev-dependencies], as cargo allows, to turn on features for its own tests.
- A crate of the node that kelva-cli builds with, other than kelva-base. Its own tests may build
  with others: the rule reads normal and build dependencies only.
- A feature of kelva-base that is for tests only, turned on outside [dev-dependencies] by any crate
  but the bench's: simulated-clock, which makes the node's clock steppable, fault-injection, which
  makes a part of the node fail on demand, and journal-schemas, which writes files of the source.
  It is refused in a dependency entry, in a feature
  of the crate that names kelva-base, and through a feature of kelva-base that turns it on in turn.
  A feature counts whether or not anything turns it on, so neither binary is one flag away from
  either. Cargo leaves dev-dependencies out of a binary's build, and
  scripts/check-bench-containment.py keeps the bench out of the node, so kelva-node and kelva-cli
  never build with them.
- shuttle, which runs the threads of a test in many orders, and the three packages that it is made of, outside
  [dev-dependencies]. This holds for every package that cargo resolves but these four: the bench's too, and a
  library from outside that would bring one along.
- A crate of this repository, the bench's and one that the workspace excludes too, that does not take
  the workspace's lints, which forbid unsafe code. The one exception is kelva-kernel-clock, which has a
  list of its own: it says "deny" there, so that its one call can be allowed where it stands, and has
  everything else as the workspace has it (AGENTS.md, rule 3). scripts/check-unsafe-code.py holds the
  code to that one place.
- Any crate but kelva-node that names kelva-kernel-clock, for its tests too. What the kernel says of
  its clock is not yet an answer: kelva-node alone decides whether the time can be trusted.

A crate in crates/ that no layer names, and a crate a layer names that cargo does not resolve in
crates/, are failures too, so the table and the tree cannot drift apart. The bench is outside the
layers. A graph that cannot be read, or that cargo printed without its resolved dependencies, is a
failure. The gate's lint part also builds each workspace member alone, so a crate that compiles
only because another member turns a feature on fails there.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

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
TOOL, TOOL_BUILDS_WITH = "kelva-cli", ("kelva-base",)
# The features that are for tests only, each under the key of its rule in HINTS.
BASE, FOR_TESTS = "kelva-base", {
    "clock": "simulated-clock",
    "faults": "fault-injection",
    "schemas": "journal-schemas",
}
# The library that is for tests only, and its parts, as Cargo.lock has them. Nothing compares the names: whoever
# moves the pin of shuttle looks at them again.
TEST_LIBRARIES = {"shuttle", "shuttle-engine", "shuttle-schedulers", "shuttle-std"}
# The one crate that may have unsafe code.
WITH_UNSAFE = "kelva-kernel-clock"
# The one crate that decides whether the clock is trusted, and so the only one that asks the kernel.
DECIDES = "kelva-node"
KINDS = {None: "normal", "build": "build", "dev": "dev"}
SECTIONS = {None: "dependencies", "build": "build-dependencies"}
UNREAD = "FAIL: the crate graph cannot be read"
HEADER = "FAIL: the crate graph breaks the order in AGENTS.md, Layout:"
# One line after the findings for each rule they break, in this order.
HINTS = {
    "table": "To fix: place each crate in LAYERS in scripts/check-crate-graph.py and in AGENTS.md.",
    "layer": "To fix: a crate uses only crates below it, or beside it in the core; kelva-node "
    "wires the rest together.",
    "tool": f"To fix: {TOOL} builds with {', '.join(TOOL_BUILDS_WITH)} alone; its tests may name "
    "other crates of the node under [dev-dependencies].",
} | {
    rule: f"To fix: turn {feature} on under [dev-dependencies] only (docs/testing.md, Keeping tests "
    "fast and independent)."
    for rule, feature in FOR_TESTS.items()
} | {
    "library": "To fix: name shuttle under [dev-dependencies] only (docs/testing.md, Thread orders).",
    "lints": "To fix: [lints] is workspace = true in every crate, and the workspace forbids unsafe_code "
    f"(AGENTS.md, rule 3). {WITH_UNSAFE} alone has a list of its own: the workspace's, with unsafe_code "
    'at "deny".',
    "trust": f"To fix: ask kelva_base::clock::trust. Only {DECIDES} names {WITH_UNSAFE}.",
}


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


def findings(metadata: dict) -> list[tuple[str, str]]:
    """Each way the graph breaks a rule above, as the rule (a key of HINTS) and one line."""
    root = os.path.realpath(metadata["workspace_root"])
    packages = {package["id"]: package for package in metadata["packages"]}

    def under(package: str, folder: str) -> bool:
        manifest = os.path.realpath(packages[package]["manifest_path"])
        return manifest.startswith(os.path.join(root, folder) + os.sep)

    crates = {packages[p]["name"]: p for p in packages if under(p, "crates")}
    if not crates:
        sys.exit("FAIL: cargo resolves no package under crates/, so nothing was checked")
    layer = {name: index for index, (_, names, _) in enumerate(LAYERS) for name in names}
    found = [
        ("table", f"{name}: in crates/, but in no layer of scripts/check-crate-graph.py")
        for name in sorted(crates)
        if name not in layer
    ] + [
        (
            "table",
            f"{name}: in a layer of scripts/check-crate-graph.py, but cargo resolves no such "
            "crate in crates/",
        )
        for name in sorted(layer)
        if name not in crates
    ]
    if found:
        return found
    deps = {node["id"]: node["deps"] for node in metadata["resolve"]["nodes"]}

    for name in sorted(crates):
        for dependency in deps[crates[name]]:
            target = packages[dependency["pkg"]]["name"]
            if target == name or crates.get(target) != dependency["pkg"]:
                continue
            kinds = ", ".join(sorted({KINDS[kind["kind"]] for kind in dependency["dep_kinds"]}))
            mine, theirs = layer[name], layer[target]
            if theirs < mine:
                found.append((
                    "layer",
                    f"{name} -> {target} ({kinds}): {LAYERS[mine][0]} may not use "
                    f"{LAYERS[theirs][0]}, a layer above",
                ))
            elif theirs == mine and not LAYERS[mine][2]:
                found.append((
                    "layer",
                    f"{name} -> {target} ({kinds}): {LAYERS[mine][0]} do not use each other",
                ))
            built = sorted({KINDS[kind["kind"]] for kind in dependency["dep_kinds"]} - {"dev"})
            if name == TOOL and target not in TOOL_BUILDS_WITH and built:
                found.append((
                    "tool",
                    f"{name} -> {target} ({', '.join(built)}): {TOOL} builds with no crate of the "
                    f"node but {', '.join(TOOL_BUILDS_WITH)}",
                ))
    for rule, feature in FOR_TESTS.items():
        lines = places_of(feature, packages, crates[BASE], lambda p: under(p, "bench"))
        found += [(rule, line) for line in lines]
    for user in sorted(packages, key=lambda user: packages[user]["name"]):
        name = packages[user]["name"]
        if name not in (DECIDES, WITH_UNSAFE) and any(d["pkg"] == crates[WITH_UNSAFE] for d in deps[user]):
            found.append(("trust", f"{name} -> {WITH_UNSAFE}: only {DECIDES} asks the kernel about its clock"))
        if name not in TEST_LIBRARIES:
            built = {packages[d["pkg"]]["name"] for d in deps[user] if any(k["kind"] != "dev" for k in d["dep_kinds"])}
            found += [("library", f"{name} -> {part}: for tests only") for part in sorted(built & TEST_LIBRARIES)]
    ours = [package for package in packages.values() if package["source"] is None]
    return found + [("lints", line) for line in without_the_lints(root, ours)]


def without_the_lints(root: str, ours: list) -> list[str]:
    """Each of our crates that does not take the workspace's lints, and the workspace if it allows unsafe code."""

    def manifest(path: str) -> dict:
        try:
            return tomllib.loads(Path(path).read_text(encoding="utf-8"))
        except (OSError, ValueError) as error:
            sys.exit(f"{UNREAD}: {error}")

    lints = manifest(os.path.join(root, "Cargo.toml")).get("workspace", {}).get("lints", {})
    rust = lints.get("rust", {})
    found = [] if rust.get("unsafe_code") == "forbid" else ["Cargo.toml: unsafe_code is not forbidden"]
    own = lints | {"rust": rust | {"unsafe_code": "deny"}}
    for package in sorted(ours, key=lambda package: package["name"]):
        name, has = package["name"], manifest(package["manifest_path"]).get("lints")
        if name == WITH_UNSAFE and has != own:
            found.append(f"{name}: its own lints differ from the workspace's in more than unsafe_code")
        elif name != WITH_UNSAFE and has != {"workspace": True}:
            found.append(f"{name}: does not take the workspace's lints")
    return found


def places_of(for_tests: str, packages: dict, base: str, in_bench) -> list[str]:
    """Each place outside the bench and [dev-dependencies] that turns this feature of kelva-base on."""
    features = packages[base]["features"]
    # The features of kelva-base that turn it on, itself included.
    turns_on = {for_tests}
    while grown := {
        feature
        for feature, enables in features.items()
        if feature not in turns_on and turns_on & set(enables)
    }:
        turns_on |= grown

    def why(feature: str) -> str:
        return "" if feature == for_tests else f", which turns on {for_tests}"

    found = []
    if "default" in turns_on:
        found.append(f"{BASE}: its default features turn on {for_tests}")
    for package in sorted(packages, key=lambda p: packages[p]["name"]):
        if package == base or in_bench(package):
            continue
        name, names = packages[package]["name"], set()
        for entry in packages[package]["dependencies"]:
            if entry["name"] != BASE or entry["kind"] == "dev":
                continue
            names.add(entry["rename"] or entry["name"])
            section = SECTIONS[entry["kind"]]
            if entry["target"]:
                section = f"target.'{entry['target']}'.{section}"
            for feature in sorted(turns_on & set(entry["features"])):
                found.append(f"{name}: [{section}] {BASE} turns on {feature}{why(feature)}")
        for own, enables in sorted(packages[package]["features"].items()):
            for value in enables:
                dependency, slash, feature = value.partition("/")
                if slash and dependency.removesuffix("?") in names and feature in turns_on:
                    found.append(f"{name}: feature {own} turns on {value}{why(feature)}")
    return found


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
        f"takes the workspace's lints, and only {DECIDES} asks the kernel about its clock."
    )


def members() -> None:
    metadata = read_metadata()
    names = {package["id"]: package["name"] for package in metadata["packages"]}
    found = sorted(names[member] for member in metadata["workspace_members"])
    if not found:
        sys.exit("FAIL: cargo resolves no workspace member, so nothing would be built")
    print("\n".join(found))


# Each case is the graph a stub cargo prints, so no case needs a toolchain or the network.
# DEVELOPMENT_GRAPH is development's graph when this check was written, as far as the rules read
# it: each entry is (crate, dependency, kind) with the features it turns on, or a dict that also
# gives a rename or a target. A case changes entries (None removes one), feature tables, folders
# and the lints of a manifest, then names what is refused: each rule broken, with every line it must
# print and no other. A case that names nothing is accepted.
FOLDERS = {name: f"crates/{name}" for _, names, _ in LAYERS for name in names} | {
    "kelva-bench-device": "bench/crates/kelva-bench-device",
} | {n: f"../registry/{n}" for n in ("shuttle", "shuttle-engine", "shuttle-schedulers", "shuttle-std", "tokio")}
FEATURES = {
    "kelva-base": {
        "fault-injection": ["tokio", "tokio/rt", "tokio/sync"],
        "simulated-clock": [],
        "store": ["dep:rusqlite"],
        "tokio": ["dep:tokio"],
    }
}
DEVELOPMENT_GRAPH = {
    ("kelva-base", "shuttle", "dev"): [],
    ("shuttle", "shuttle-engine", None): [],
    ("kelva-drivers", "kelva-base", None): [],
    ("kelva-drivers", "kelva-base", "dev"): ["simulated-clock"],
    ("kelva-drivers", "kelva-bench-device", "dev"): [],
    ("kelva-points", "kelva-base", None): ["store"],
    ("kelva-points", "kelva-drivers", None): [],
    ("kelva-points", "tokio", None): [],
    ("kelva-points", "kelva-base", "dev"): ["simulated-clock"],
    ("kelva-points", "kelva-bench-device", "dev"): [],
    ("kelva-runtime", "kelva-base", None): [],
    ("kelva-runtime", "kelva-points", None): [],
    ("kelva-runtime", "kelva-base", "dev"): ["simulated-clock"],
    ("kelva-faults", "kelva-base", None): ["store"],
    ("kelva-faults", "kelva-points", None): [],
    ("kelva-faults", "kelva-runtime", None): [],
    ("kelva-faults", "kelva-base", "dev"): ["simulated-clock"],
    ("kelva-api", "kelva-base", None): [],
    ("kelva-api", "kelva-faults", None): [],
    ("kelva-api", "kelva-points", None): [],
    ("kelva-api", "kelva-runtime", None): [],
    ("kelva-api", "kelva-base", "dev"): ["simulated-clock", "store"],
    ("kelva-api", "kelva-bench-device", "dev"): [],
    ("kelva-api", "kelva-drivers", "dev"): [],
    ("kelva-node", "kelva-api", None): [],
    ("kelva-node", "kelva-base", None): ["store"],
    ("kelva-node", "kelva-drivers", None): [],
    ("kelva-node", "kelva-faults", None): [],
    ("kelva-node", "kelva-kernel-clock", None): [],
    ("kelva-node", "kelva-points", None): [],
    ("kelva-node", "kelva-runtime", None): [],
    ("kelva-node", "kelva-base", "dev"): ["fault-injection", "simulated-clock", "store"],
    ("kelva-node", "kelva-bench-device", "dev"): [],
    ("kelva-cli", "kelva-base", None): [],
}
# The lints as each manifest has them; "" is the one of the workspace.
LINTS = {
    "": '[workspace.lints]\nrust = { unsafe_code = "forbid", missing_docs = "deny" }\nclippy.todo = "deny"\n',
    WITH_UNSAFE: '[lints]\nrust = { unsafe_code = "deny", missing_docs = "deny" }\nclippy.todo = "deny"\n',
}
TAKES_THEM = "[lints]\nworkspace = true\n"
NO_LINTS = "does not take the workspace's lints"
OTHER_LINTS = f"{WITH_UNSAFE}: its own lints differ from the workspace's in more than unsafe_code"
ASKS = f"{WITH_UNSAFE}: only {DECIDES} asks the kernel about its clock"
CLOCK_ON = ["simulated-clock"]
NO_LAYER = "in crates/, but in no layer of scripts/check-crate-graph.py"
GONE = "in a layer of scripts/check-crate-graph.py, but cargo resolves no such crate in crates/"
ONLY_BASE = "kelva-cli builds with no crate of the node but kelva-base"
CASES = {
    "a_graph_that_keeps_every_rule": {},
    "an_upward_edge_from_the_core_to_a_service": {
        "entries": {("kelva-points", "kelva-faults", None): []},
        "refused": {
            "layer": [
                "kelva-points -> kelva-faults (normal): the core may not use the services, "
                "a layer above"
            ]
        },
    },
    "an_upward_edge_from_the_base": {
        "entries": {("kelva-base", "kelva-drivers", None): []},
        "refused": {
            "layer": [
                "kelva-base -> kelva-drivers (normal): the base may not use the drivers, "
                "a layer above"
            ]
        },
    },
    "an_upward_dev_dependency": {
        "entries": {("kelva-drivers", "kelva-points", "dev"): []},
        "refused": {
            "layer": [
                "kelva-drivers -> kelva-points (dev): the drivers may not use the core, "
                "a layer above"
            ]
        },
    },
    "an_upward_build_dependency": {
        "entries": {("kelva-model", "kelva-api", "build"): []},
        "refused": {
            "layer": [
                "kelva-model -> kelva-api (build): the core may not use the API, a layer above"
            ]
        },
    },
    "an_upward_edge_of_two_kinds": {
        "entries": {("kelva-api", "kelva-node", None): [], ("kelva-api", "kelva-node", "dev"): []},
        "refused": {
            "layer": [
                "kelva-api -> kelva-node (dev, normal): the API may not use the binaries, "
                "a layer above"
            ]
        },
    },
    "an_edge_down_past_two_layers": {"entries": {("kelva-history", "kelva-base", None): []}},
    "a_service_that_uses_another": {
        "entries": {("kelva-alarms", "kelva-history", None): []},
        "refused": {
            "layer": ["kelva-alarms -> kelva-history (normal): the services do not use each other"]
        },
    },
    "a_core_crate_that_uses_another": {"entries": {("kelva-model", "kelva-points", None): []}},
    "a_crate_that_names_itself_for_its_tests": {
        "entries": {("kelva-api", "kelva-api", "dev"): [], ("kelva-cli", "kelva-cli", "dev"): []}
    },
    "the_node_using_the_tool": {
        "entries": {("kelva-node", "kelva-cli", None): []},
        "refused": {
            "layer": ["kelva-node -> kelva-cli (normal): the binaries do not use each other"]
        },
    },
    "the_tool_testing_with_the_node": {
        "entries": {("kelva-cli", "kelva-node", "dev"): []},
        "refused": {"layer": ["kelva-cli -> kelva-node (dev): the binaries do not use each other"]},
    },
    "the_tool_building_with_the_node": {
        "entries": {("kelva-cli", "kelva-node", None): []},
        "refused": {
            "layer": ["kelva-cli -> kelva-node (normal): the binaries do not use each other"],
            "tool": [f"kelva-cli -> kelva-node (normal): {ONLY_BASE}"],
        },
    },
    "the_tool_naming_kelva_points": {
        "entries": {("kelva-cli", "kelva-points", None): []},
        "refused": {"tool": [f"kelva-cli -> kelva-points (normal): {ONLY_BASE}"]},
    },
    "the_tool_with_a_build_dependency_on_a_crate_of_the_node": {
        "entries": {("kelva-cli", "kelva-api", "build"): []},
        "refused": {"tool": [f"kelva-cli -> kelva-api (build): {ONLY_BASE}"]},
    },
    "the_tool_testing_with_kelva_points": {"entries": {("kelva-cli", "kelva-points", "dev"): []}},
    "the_tool_with_a_crate_from_outside_the_node": {"entries": {("kelva-cli", "tokio", None): []}},
    "a_bench_crate_that_uses_the_node": {
        "entries": {("kelva-bench-device", "kelva-api", None): []}
    },
    "a_crate_in_no_layer": {
        "folders": {"kelva-newcomer": "crates/kelva-newcomer"},
        "refused": {"table": [f"kelva-newcomer: {NO_LAYER}"]},
    },
    "a_crate_nested_in_a_crate_of_the_node": {
        "folders": {"kelva-nested": "crates/kelva-node/kelva-nested"},
        "refused": {"table": [f"kelva-nested: {NO_LAYER}"]},
    },
    "a_layer_crate_that_is_gone": {
        "folders": {"kelva-model": None},
        "refused": {"table": [f"kelva-model: {GONE}"]},
    },
    "a_layer_crate_outside_crates": {
        "folders": {"kelva-model": "tools/kelva-model"},
        "refused": {"table": [f"kelva-model: {GONE}"]},
    },
    "the_clock_under_dependencies": {
        "entries": {("kelva-faults", "kelva-base", None): ["store", "simulated-clock"]},
        "refused": {"clock": ["kelva-faults: [dependencies] kelva-base turns on simulated-clock"]},
    },
    "the_clock_under_dev_dependencies": {
        "entries": {("kelva-cli", "kelva-base", "dev"): CLOCK_ON},
    },
    "the_clock_for_its_own_tests": {
        "entries": {("kelva-base", "kelva-base", "dev"): CLOCK_ON},
    },
    "the_clock_under_build_dependencies": {
        "entries": {("kelva-node", "kelva-base", "build"): CLOCK_ON},
        "refused": {"clock": ["kelva-node: [build-dependencies] kelva-base turns on simulated-clock"]},
    },
    "the_clock_for_one_target": {
        "entries": {
            ("kelva-cli", "kelva-base", None): {"features": CLOCK_ON, "target": "cfg(unix)"}
        },
        "refused": {
            "clock": [
                "kelva-cli: [target.'cfg(unix)'.dependencies] kelva-base turns on simulated-clock"
            ]
        },
    },
    "the_clock_in_a_crate_no_binary_builds_with_yet": {
        "entries": {("kelva-history", "kelva-base", None): CLOCK_ON},
        "refused": {"clock": ["kelva-history: [dependencies] kelva-base turns on simulated-clock"]},
    },
    "the_clock_in_a_bench_crate": {
        "entries": {("kelva-bench-device", "kelva-base", None): CLOCK_ON},
    },
    "the_clock_through_a_feature": {
        "features": {"kelva-points": {"test-support": ["kelva-base/simulated-clock"]}},
        "refused": {"clock": ["kelva-points: feature test-support turns on kelva-base/simulated-clock"]},
    },
    "the_clock_through_a_weak_feature": {
        "features": {"kelva-runtime": {"steppable": ["tokio/time", "kelva-base?/simulated-clock"]}},
        "refused": {"clock": ["kelva-runtime: feature steppable turns on kelva-base?/simulated-clock"]},
    },
    "the_clock_through_a_renamed_dependency": {
        "entries": {
            ("kelva-points", "kelva-base", None): {"features": ["store"], "rename": "base"}
        },
        "features": {"kelva-points": {"steppable": ["base/simulated-clock"]}},
        "refused": {"clock": ["kelva-points: feature steppable turns on base/simulated-clock"]},
    },
    "a_feature_for_the_clock_of_a_dev_dependency": {
        "entries": {("kelva-history", "kelva-base", "dev"): []},
        "features": {"kelva-history": {"steppable": ["kelva-base/simulated-clock"]}},
    },
    "a_feature_of_the_same_name_on_another_crate": {
        "features": {"kelva-points": {"steppable": ["tokio/simulated-clock"]}},
    },
    "the_clock_through_a_feature_of_kelva_base": {
        "entries": {("kelva-points", "kelva-base", None): ["store", "test-clock"]},
        "features": {"kelva-base": {"test-clock": ["simulated-clock"]}},
        "refused": {
            "clock": [
                "kelva-points: [dependencies] kelva-base turns on test-clock, which turns on "
                "simulated-clock"
            ]
        },
    },
    "the_clock_two_features_deep_in_kelva_base": {
        "features": {"kelva-base": {"test-clock": ["simulated-clock"], "store": ["test-clock"]}},
        "refused": {
            "clock": [
                f"kelva-{crate}: [dependencies] kelva-base turns on store, which turns on "
                "simulated-clock"
                for crate in ("faults", "node", "points")
            ]
        },
    },
    "the_clock_in_the_default_features_of_kelva_base": {
        "features": {"kelva-base": {"default": ["simulated-clock"]}},
        "refused": {"clock": ["kelva-base: its default features turn on simulated-clock"]},
    },
    "the_faults_under_dependencies": {
        "entries": {("kelva-node", "kelva-base", None): ["fault-injection", "store"]},
        "refused": {"faults": ["kelva-node: [dependencies] kelva-base turns on fault-injection"]},
    },
    "the_schemas_under_dependencies": {
        "entries": {("kelva-node", "kelva-base", None): ["journal-schemas", "store"]},
        "refused": {"schemas": ["kelva-node: [dependencies] kelva-base turns on journal-schemas"]},
    },
    "the_library_of_thread_orders_and_its_parts_under_dependencies": {
        "entries": {("kelva-base", part, None): [] for part in FOLDERS if "shuttle" in part},
        "refused": {"library": [f"kelva-base -> {part}: for tests only" for part in FOLDERS if "shuttle" in part]},
    },
    "the_library_of_thread_orders_in_the_bench_and_through_another_library": {
        "entries": {("kelva-bench-device", "shuttle", "build"): [], ("tokio", "shuttle", None): []},
        "refused": {"library": [f"{name} -> shuttle: for tests only" for name in ("kelva-bench-device", "tokio")]},
    },
    "the_faults_through_a_feature": {
        "features": {"kelva-points": {"test-support": ["kelva-base/fault-injection"]}},
        "refused": {"faults": ["kelva-points: feature test-support turns on kelva-base/fault-injection"]},
    },
    "both_features_for_tests_in_one_entry": {
        "entries": {
            ("kelva-cli", "kelva-base", None): ["fault-injection", "simulated-clock"],
        },
        "refused": {
            "clock": ["kelva-cli: [dependencies] kelva-base turns on simulated-clock"],
            "faults": ["kelva-cli: [dependencies] kelva-base turns on fault-injection"],
        },
    },
    "a_second_crate_with_the_lints_of_the_one_that_may_have_unsafe_code": {
        "lints": {"kelva-drivers": LINTS[WITH_UNSAFE]},
        "refused": {"lints": [f"kelva-drivers: {NO_LINTS}"]},
    },
    "a_crate_without_lints": {
        "lints": {"kelva-model": ""},
        "refused": {"lints": [f"kelva-model: {NO_LINTS}"]},
    },
    "a_bench_crate_without_lints": {
        "lints": {"kelva-bench-device": "[lints]\nworkspace = false\n"},
        "refused": {"lints": [f"kelva-bench-device: {NO_LINTS}"]},
    },
    "a_crate_that_the_workspace_excludes": {
        "folders": {"kelva-aside": "aside/kelva-aside"},
        "excluded": ("kelva-aside",),
        "lints": {"kelva-aside": '[lints]\nrust.unsafe_code = "allow"\n'},
        "refused": {"lints": [f"kelva-aside: {NO_LINTS}"]},
    },
    "the_core_and_the_bench_asking_the_kernel": {
        "entries": {
            ("kelva-points", WITH_UNSAFE, "dev"): [],
            ("kelva-bench-device", WITH_UNSAFE, None): [],
        },
        "refused": {"trust": [f"kelva-bench-device -> {ASKS}", f"kelva-points -> {ASKS}"]},
    },
    "the_one_with_unsafe_code_that_allows_it_everywhere": {
        "lints": {WITH_UNSAFE: LINTS[WITH_UNSAFE].replace('"deny", missing', '"allow", missing')},
        "refused": {"lints": [OTHER_LINTS]},
    },
    "the_one_with_unsafe_code_that_lets_go_of_another_lint": {
        "lints": {WITH_UNSAFE: LINTS[WITH_UNSAFE].replace('clippy.todo = "deny"', "")},
        "refused": {"lints": [OTHER_LINTS]},
    },
    "a_workspace_that_forbids_no_unsafe_code": {
        "lints": {"": LINTS[""].replace("forbid", "deny")},
        "refused": {"lints": ["Cargo.toml: unsafe_code is not forbidden"]},
    },
    "a_misplaced_crate_stops_the_other_rules": {
        "entries": {
            ("kelva-drivers", "kelva-api", None): [],
            ("kelva-cli", "kelva-points", None): [],
            ("kelva-history", "kelva-base", None): CLOCK_ON,
        },
        "folders": {"kelva-newcomer": "crates/kelva-newcomer"},
        "refused": {"table": [f"kelva-newcomer: {NO_LAYER}"]},
    },
    "three_rules_broken_at_once": {
        "entries": {
            ("kelva-drivers", "kelva-api", None): [],
            ("kelva-cli", "kelva-points", None): [],
            ("kelva-history", "kelva-base", None): CLOCK_ON,
        },
        "refused": {
            "layer": [
                "kelva-drivers -> kelva-api (normal): the drivers may not use the API, "
                "a layer above"
            ],
            "tool": [f"kelva-cli -> kelva-points (normal): {ONLY_BASE}"],
            "clock": ["kelva-history: [dependencies] kelva-base turns on simulated-clock"],
        },
    },
}
STUB_CARGO = """#!/usr/bin/env bash
[[ " $* " == *' --locked '* && " $* " == *' --all-features '* ]] || exit 101
cat graph.json 2>/dev/null || exit 101
"""
# The check runs in the Rust lane, so each file that can break a rule turns that lane on.
INPUTS = (
    "Cargo.toml",
    "Cargo.lock",
    "crates/kelva-base/Cargo.toml",
    "crates/kelva-cli/Cargo.toml",
    "crates/kelva-newcomer/Cargo.toml",
    "bench/crates/kelva-bench-device/Cargo.toml",
    "scripts/check-crate-graph.py",
    ".agents/gate.sh",
)


def graph(root: str, case: dict) -> dict:
    """What cargo metadata prints for the workspace of a case, as far as this check reads it."""
    folders = {
        name: folder
        for name, folder in (FOLDERS | case.get("folders", {})).items()
        if folder is not None
    }
    entries = {
        key: value if isinstance(value, dict) else {"features": value}
        for key, value in (DEVELOPMENT_GRAPH | case.get("entries", {})).items()
        if value is not None and key[0] in folders and key[1] in folders
    }
    features = {
        name: FEATURES.get(name, {}) | case.get("features", {}).get(name, {}) for name in folders
    }

    def resolved(name: str) -> list:
        kinds = {}
        for (user, to, kind) in entries:
            if user == name:
                kinds.setdefault(to, []).append({"kind": kind, "target": None})
        return [{"pkg": f"id of {to}", "dep_kinds": listed} for to, listed in kinds.items()]

    return {
        "workspace_root": root,
        "workspace_members": [
            f"id of {name}"
            for name, folder in folders.items()
            if not folder.startswith("..") and name not in case.get("excluded", ())
        ],
        "packages": [
            {
                "id": f"id of {name}",
                "name": name,
                "source": "a registry" if folder.startswith("..") else None,
                "manifest_path": f"{root}/{folder}/Cargo.toml",
                "features": features[name],
                "dependencies": [
                    {
                        "name": to,
                        "kind": kind,
                        "rename": entry.get("rename"),
                        "target": entry.get("target"),
                        "features": entry["features"],
                    }
                    for (user, to, kind), entry in entries.items()
                    if user == name
                ],
            }
            for name, folder in folders.items()
        ],
        "resolve": {"nodes": [{"id": f"id of {name}", "deps": resolved(name)} for name in folders]},
    }


def write_manifests(tree: Path, case: dict) -> None:
    """Writes what this check reads of each manifest itself, which is the lints."""
    folders = {"": ""} | FOLDERS | {k: v for k, v in case.get("folders", {}).items() if v}
    for name, folder in folders.items():
        if not folder.startswith(".."):
            manifest = tree / folder / "Cargo.toml"
            manifest.parent.mkdir(parents=True, exist_ok=True)
            lints = LINTS | case.get("lints", {})
            manifest.write_text(lints.get(name, TAKES_THEM), encoding="utf-8")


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

        def run(printed: dict | str | None, *arguments: str) -> subprocess.CompletedProcess:
            """Runs this script on what cargo printed: a graph, raw text, or None for a cargo that
            fails."""
            file = tree / "graph.json"
            file.unlink(missing_ok=True)
            if printed is not None:
                text = printed if isinstance(printed, str) else json.dumps(printed)
                file.write_text(text, encoding="utf-8")
            script = [sys.executable, os.path.abspath(__file__), *arguments]
            return subprocess.run(script, cwd=tree, env=environment, capture_output=True, text=True)

        def expect(name: str, done: subprocess.CompletedProcess, refused: dict | str | None):
            """None: accepted. A string: refused with that one message. A dict: refused with the
            header, exactly the lines it lists, and the hint of each rule it names."""
            lines = done.stderr.splitlines()
            if refused is None:
                passed = done.returncode == 0
                want = "accepted"
            elif isinstance(refused, str):
                passed = done.returncode == 1 and lines == [refused]
                want = f"refused with {refused!r} alone"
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
            write_manifests(tree, case)
            expect(name, run(graph(str(tree), case)), case.get("refused"))
        expect("a_cargo_that_fails", run(None), f"{UNREAD}: cargo metadata failed")
        expect("a_cargo_that_prints_nothing", run(""), f"{UNREAD}: cargo metadata printed no JSON")
        no_graph = f"{UNREAD}: cargo metadata printed no resolved graph"
        expect("a_cargo_that_prints_an_empty_object", run("{}"), no_graph)
        unresolved = graph(str(tree), {}) | {"resolve": None}
        expect("a_graph_without_its_resolved_dependencies", run(unresolved), no_graph)
        expect(
            "a_cargo_that_fails_to_list_the_members",
            run(None, "--members"),
            f"{UNREAD}: cargo metadata failed",
        )
        expect("a_member_list_from_an_empty_object", run("{}", "--members"), no_graph)
        bench_only = {"folders": {name: None for name in FOLDERS if name != "kelva-bench-device"}}
        expect(
            "a_tree_without_node_crates",
            run(graph(str(tree), bench_only)),
            "FAIL: cargo resolves no package under crates/, so nothing was checked",
        )
        listed = run(graph(str(tree), {}), "--members")
        want = sorted(name for name, folder in FOLDERS.items() if not folder.startswith(".."))
        if listed.returncode != 0 or listed.stdout.split() != want:
            failures.append(
                f"FAIL: check-crate-graph --members: got {listed.stdout!r}{listed.stderr}"
            )
        empty = {"folders": {name: None for name in FOLDERS}}
        expect(
            "a_workspace_with_no_members",
            run(graph(str(tree), empty), "--members"),
            "FAIL: cargo resolves no workspace member, so nothing would be built",
        )

    lanes = Path(__file__).resolve().parent / "ci-lanes.sh"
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
