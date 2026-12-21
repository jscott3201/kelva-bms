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
  builds a second copy of its own crate. Cargo refuses a cycle, not an upward edge.
- A crate of the node that kelva-cli builds with, other than kelva-base. It may name others for
  its tests.
- kelva-base's feature simulated-clock, which makes the node's clock steppable, turned on outside
  [dev-dependencies] by any crate but the bench's: in a dependency entry, in a feature of the crate
  that names kelva-base, or through a feature of kelva-base that turns it on in turn. A feature
  counts whether or not anything turns it on, so neither binary is one flag away from a steppable
  clock. Cargo leaves dev-dependencies out of a binary's build, and
  scripts/check-bench-containment.py keeps the bench out of the node, so kelva-node and kelva-cli
  never build with it.

A crate in crates/ that no layer names, and a crate a layer names that cargo does not resolve in
crates/, are failures too, so the table and the tree cannot drift apart. The bench is outside the
layers. A graph that cannot be read is a failure. The gate's lint part also builds each workspace
member alone, so a crate that compiles only because another member turns a feature on fails there.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

# From the top. Each layer: its name, its crates, and whether its crates may use each other.
LAYERS = (
    ("the binaries", ("kelva-node", "kelva-cli"), False),
    ("the API", ("kelva-api",), False),
    ("the services", ("kelva-alarms", "kelva-faults", "kelva-history", "kelva-schedules"), True),
    ("the core", ("kelva-model", "kelva-points", "kelva-runtime"), True),
    ("the drivers", ("kelva-drivers",), False),
    ("the base", ("kelva-base",), False),
)
TOOL, TOOL_BUILDS_WITH = "kelva-cli", ("kelva-base",)
CLOCK_CRATE, CLOCK = "kelva-base", "simulated-clock"
KINDS = {None: "normal", "build": "build", "dev": "dev"}
SECTIONS = {None: "dependencies", "build": "build-dependencies"}


def read_metadata() -> dict:
    try:
        run = subprocess.run(
            ["cargo", "metadata", "--locked", "--all-features", "--format-version", "1"],
            stdout=subprocess.PIPE,
        )
    except OSError as error:
        sys.exit(f"FAIL: the crate graph cannot be read without cargo: {error}")
    if run.returncode != 0:
        sys.exit("FAIL: the crate graph cannot be read: cargo metadata failed")
    return json.loads(run.stdout)


def findings(metadata: dict) -> list[str]:
    """Each way the graph breaks a rule above, one line each."""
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
        f"{name}: in crates/, but in no layer of scripts/check-crate-graph.py"
        for name in sorted(crates)
        if name not in layer
    ] + [
        f"{name}: in a layer of scripts/check-crate-graph.py, but cargo resolves no such crate "
        "in crates/"
        for name in sorted(layer)
        if name not in crates
    ]
    if found:
        return found
    deps = {node["id"]: node["deps"] for node in metadata["resolve"]["nodes"]}

    for name in sorted(crates):
        for dependency in deps[crates[name]]:
            target = packages[dependency["pkg"]]["name"]
            if crates.get(target) != dependency["pkg"]:
                continue
            kinds = ", ".join(sorted({KINDS[kind["kind"]] for kind in dependency["dep_kinds"]}))
            mine, theirs = layer[name], layer[target]
            if theirs < mine:
                found.append(
                    f"{name} -> {target} ({kinds}): {LAYERS[mine][0]} may not use "
                    f"{LAYERS[theirs][0]}, a layer above"
                )
            elif theirs == mine and not LAYERS[mine][2]:
                found.append(
                    f"{name} -> {target} ({kinds}): {LAYERS[mine][0]} do not use each other"
                )
            built = sorted({KINDS[kind["kind"]] for kind in dependency["dep_kinds"]} - {"dev"})
            if name == TOOL and target not in TOOL_BUILDS_WITH and built:
                found.append(
                    f"{name} -> {target} ({', '.join(built)}): {TOOL} builds with no crate of the "
                    f"node but {', '.join(TOOL_BUILDS_WITH)}"
                )
    return found + clock_findings(packages, crates[CLOCK_CRATE], lambda p: under(p, "bench"))


def clock_findings(packages: dict, clock_crate: str, in_bench) -> list[str]:
    """Each place outside the bench and [dev-dependencies] that turns the simulated clock on."""
    features = packages[clock_crate]["features"]
    # The features of kelva-base that turn the clock on, itself included.
    turns_on = {CLOCK}
    while grown := {
        feature
        for feature, enables in features.items()
        if feature not in turns_on and turns_on & set(enables)
    }:
        turns_on |= grown

    def why(feature: str) -> str:
        return "" if feature == CLOCK else f", which turns on {CLOCK}"

    found = []
    if "default" in turns_on:
        found.append(f"{CLOCK_CRATE}: its default features turn on {CLOCK}")
    for package in sorted(packages, key=lambda p: packages[p]["name"]):
        if package == clock_crate or in_bench(package):
            continue
        name, names = packages[package]["name"], set()
        for entry in packages[package]["dependencies"]:
            if entry["name"] != CLOCK_CRATE or entry["kind"] == "dev":
                continue
            names.add(entry["rename"] or entry["name"])
            section = SECTIONS[entry["kind"]]
            if entry["target"]:
                section = f"target.'{entry['target']}'.{section}"
            for feature in sorted(turns_on & set(entry["features"])):
                found.append(f"{name}: [{section}] {CLOCK_CRATE} turns on {feature}{why(feature)}")
        for own, enables in sorted(packages[package]["features"].items()):
            for value in enables:
                dependency, slash, feature = value.partition("/")
                if slash and dependency.removesuffix("?") in names and feature in turns_on:
                    found.append(f"{name}: feature {own} turns on {value}{why(feature)}")
    return found


def check() -> None:
    found = findings(read_metadata())
    if found:
        sys.exit(
            "FAIL: the crate graph breaks the order in AGENTS.md, Layout:\n"
            + "\n".join(found)
            + "\nPlace a new crate in LAYERS in scripts/check-crate-graph.py and in AGENTS.md;"
            f" turn {CLOCK} on under [dev-dependencies] only."
        )
    print("The crate graph keeps its layers, and the simulated clock stays out of the binaries.")


def members() -> None:
    metadata = read_metadata()
    names = {package["id"]: package["name"] for package in metadata["packages"]}
    found = sorted(names[member] for member in metadata["workspace_members"])
    if not found:
        sys.exit("FAIL: cargo resolves no workspace member, so nothing would be built")
    print("\n".join(found))


# Each case is the graph a stub cargo prints, so no case needs a toolchain or the network. TODAY is
# the graph of development when this check was written, as far as the rules read it: each entry is
# (crate, dependency, kind) with the features it turns on, or a dict that also gives a rename or a
# target. A case changes entries (None removes one), feature tables and folders, then names the
# line that is refused, or None.
FOLDERS = {name: f"crates/{name}" for _, names, _ in LAYERS for name in names} | {
    "kelva-bench-device": "bench/crates/kelva-bench-device",
    "tokio": "../registry/tokio",
}
FEATURES = {"kelva-base": {"simulated-clock": [], "store": ["dep:rusqlite"]}}
TODAY = {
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
    ("kelva-node", "kelva-points", None): [],
    ("kelva-node", "kelva-runtime", None): [],
    ("kelva-node", "kelva-base", "dev"): ["simulated-clock", "store"],
    ("kelva-node", "kelva-bench-device", "dev"): [],
    ("kelva-cli", "kelva-base", None): [],
}
CLOCK_ON = ["simulated-clock"]
CASES = {
    "the_graph_of_development_today": {},
    "an_upward_edge_from_the_core_to_a_service": {
        "entries": {("kelva-points", "kelva-faults", None): []},
        "refused": "kelva-points -> kelva-faults (normal): the core may not use the services, "
        "a layer above",
    },
    "an_upward_edge_from_the_base": {
        "entries": {("kelva-base", "kelva-drivers", None): []},
        "refused": "kelva-base -> kelva-drivers (normal): the base may not use the drivers, "
        "a layer above",
    },
    "an_upward_dev_dependency": {
        "entries": {("kelva-drivers", "kelva-points", "dev"): []},
        "refused": "kelva-drivers -> kelva-points (dev): the drivers may not use the core, "
        "a layer above",
    },
    "an_upward_build_dependency": {
        "entries": {("kelva-model", "kelva-api", "build"): []},
        "refused": "kelva-model -> kelva-api (build): the core may not use the API, a layer above",
    },
    "an_upward_edge_of_two_kinds": {
        "entries": {("kelva-api", "kelva-node", None): [], ("kelva-api", "kelva-node", "dev"): []},
        "refused": "kelva-api -> kelva-node (dev, normal): the API may not use the binaries, "
        "a layer above",
    },
    "an_edge_down_past_two_layers": {"entries": {("kelva-history", "kelva-base", None): []}},
    "a_service_that_uses_another": {"entries": {("kelva-alarms", "kelva-history", None): []}},
    "the_node_using_the_tool": {
        "entries": {("kelva-node", "kelva-cli", None): []},
        "refused": "kelva-node -> kelva-cli (normal): the binaries do not use each other",
    },
    "the_tool_testing_with_the_node": {
        "entries": {("kelva-cli", "kelva-node", "dev"): []},
        "refused": "kelva-cli -> kelva-node (dev): the binaries do not use each other",
    },
    "the_tool_naming_kelva_points": {
        "entries": {("kelva-cli", "kelva-points", None): []},
        "refused": "kelva-cli -> kelva-points (normal): kelva-cli builds with no crate of the "
        "node but kelva-base",
    },
    "the_tool_with_a_build_dependency_on_a_crate_of_the_node": {
        "entries": {("kelva-cli", "kelva-api", "build"): []},
        "refused": "kelva-cli -> kelva-api (build): kelva-cli builds with no crate of the node "
        "but kelva-base",
    },
    "the_tool_testing_with_kelva_points": {"entries": {("kelva-cli", "kelva-points", "dev"): []}},
    "the_tool_with_a_crate_from_outside_the_node": {"entries": {("kelva-cli", "tokio", None): []}},
    "a_bench_crate_that_uses_the_node": {
        "entries": {("kelva-bench-device", "kelva-api", None): []}
    },
    "a_crate_in_no_layer": {
        "folders": {"kelva-newcomer": "crates/kelva-newcomer"},
        "refused": "kelva-newcomer: in crates/, but in no layer of scripts/check-crate-graph.py",
    },
    "a_crate_nested_in_a_crate_of_the_node": {
        "folders": {"kelva-nested": "crates/kelva-node/kelva-nested"},
        "refused": "kelva-nested: in crates/, but in no layer of scripts/check-crate-graph.py",
    },
    "a_layer_crate_that_is_gone": {
        "folders": {"kelva-model": None},
        "refused": "kelva-model: in a layer of scripts/check-crate-graph.py, but cargo resolves "
        "no such crate in crates/",
    },
    "a_layer_crate_outside_crates": {
        "folders": {"kelva-model": "tools/kelva-model"},
        "refused": "kelva-model: in a layer of scripts/check-crate-graph.py, but cargo resolves "
        "no such crate in crates/",
    },
    "the_clock_under_dependencies": {
        "entries": {("kelva-faults", "kelva-base", None): ["store", "simulated-clock"]},
        "refused": "kelva-faults: [dependencies] kelva-base turns on simulated-clock",
    },
    "the_clock_under_dev_dependencies": {
        "entries": {("kelva-cli", "kelva-base", "dev"): CLOCK_ON},
    },
    "the_clock_under_build_dependencies": {
        "entries": {("kelva-node", "kelva-base", "build"): CLOCK_ON},
        "refused": "kelva-node: [build-dependencies] kelva-base turns on simulated-clock",
    },
    "the_clock_for_one_target": {
        "entries": {
            ("kelva-cli", "kelva-base", None): {"features": CLOCK_ON, "target": "cfg(unix)"}
        },
        "refused": "kelva-cli: [target.'cfg(unix)'.dependencies] kelva-base turns on "
        "simulated-clock",
    },
    "the_clock_in_a_crate_no_binary_builds_with_yet": {
        "entries": {("kelva-history", "kelva-base", None): CLOCK_ON},
        "refused": "kelva-history: [dependencies] kelva-base turns on simulated-clock",
    },
    "the_clock_in_a_bench_crate": {
        "entries": {("kelva-bench-device", "kelva-base", None): CLOCK_ON},
    },
    "the_clock_through_a_feature": {
        "features": {"kelva-points": {"test-support": ["kelva-base/simulated-clock"]}},
        "refused": "kelva-points: feature test-support turns on kelva-base/simulated-clock",
    },
    "the_clock_through_a_weak_feature": {
        "features": {"kelva-runtime": {"steppable": ["tokio/time", "kelva-base?/simulated-clock"]}},
        "refused": "kelva-runtime: feature steppable turns on kelva-base?/simulated-clock",
    },
    "the_clock_through_a_renamed_dependency": {
        "entries": {
            ("kelva-points", "kelva-base", None): {"features": ["store"], "rename": "base"}
        },
        "features": {"kelva-points": {"steppable": ["base/simulated-clock"]}},
        "refused": "kelva-points: feature steppable turns on base/simulated-clock",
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
        "refused": "kelva-points: [dependencies] kelva-base turns on test-clock, which turns on "
        "simulated-clock",
    },
    "the_clock_two_features_deep_in_kelva_base": {
        "features": {"kelva-base": {"test-clock": ["simulated-clock"], "store": ["test-clock"]}},
        "refused": "kelva-faults: [dependencies] kelva-base turns on store, which turns on "
        "simulated-clock",
    },
    "the_clock_in_the_default_features_of_kelva_base": {
        "features": {"kelva-base": {"default": ["simulated-clock"]}},
        "refused": "kelva-base: its default features turn on simulated-clock",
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
        for key, value in (TODAY | case.get("entries", {})).items()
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
            f"id of {name}" for name, folder in folders.items() if not folder.startswith("..")
        ],
        "packages": [
            {
                "id": f"id of {name}",
                "name": name,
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

        def run(printed: dict | None, *arguments: str) -> subprocess.CompletedProcess:
            """Runs this script on what cargo printed. A graph of None is a cargo that fails."""
            file = tree / "graph.json"
            file.unlink(missing_ok=True)
            if printed is not None:
                file.write_text(json.dumps(printed), encoding="utf-8")
            script = [sys.executable, os.path.abspath(__file__), *arguments]
            return subprocess.run(script, cwd=tree, env=environment, capture_output=True, text=True)

        def expect(name: str, done: subprocess.CompletedProcess, refused: str | None) -> None:
            passed = (
                done.returncode == 0
                if refused is None
                else done.returncode == 1 and f"\n{refused}\n" in f"\n{done.stderr}\n"
            )
            if not passed:
                want = "accepted" if refused is None else f"refused with {refused!r}"
                failures.append(
                    f"FAIL: check-crate-graph {name}: want it {want}, got status "
                    f"{done.returncode}: {done.stdout}{done.stderr}"
                )

        for name, case in CASES.items():
            expect(name, run(graph(str(tree), case)), case.get("refused"))
        unread = "FAIL: the crate graph cannot be read: cargo metadata failed"
        expect("a_cargo_that_fails", run(None), unread)
        expect("a_cargo_that_fails_to_list_the_members", run(None, "--members"), unread)
        unchecked = "FAIL: cargo resolves no package under crates/, so nothing was checked"
        bench_only = {"folders": {name: None for name in FOLDERS if name != "kelva-bench-device"}}
        expect("a_tree_without_node_crates", run(graph(str(tree), bench_only)), unchecked)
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
