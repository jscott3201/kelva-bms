#!/usr/bin/env python3
"""Keep the simulation bench out of the node.

The crates in bench/crates/ share the workspace with the node's own in crates/. A node crate may use
one for its tests, as a dev-dependency. It never builds with one: a simulated device or plant has no
place in a binary that commands a real one.

    python3 scripts/check-bench-containment.py               check this tree; needs cargo (gate lint)
    python3 scripts/check-bench-containment.py --self-test   check the rules below against fixed cases
                                                             (gate hygiene)

It reads what cargo resolved and not the manifests, so it also sees a [patch], an entry the
workspace declares, and a bench crate that arrives through another crate. From every package under
crates/ it follows the normal and build dependencies, for every target and with every feature on. A
dependency graph that cannot be read is a failure.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path


def bench_chains(metadata: dict) -> list[str]:
    """Each way a node crate builds with the bench, as the chain of packages that leads there."""
    root = os.path.realpath(metadata["workspace_root"])
    packages = {package["id"]: package for package in metadata["packages"]}

    def under(package: str, folder: str) -> bool:
        manifest = os.path.realpath(packages[package]["manifest_path"])
        return manifest.startswith(os.path.join(root, folder) + os.sep)

    builds_with = {
        node["id"]: [
            dependency["pkg"]
            for dependency in node["deps"]
            # A dependency can be of several kinds. Any kind but dev is built into the crate.
            if any(kind["kind"] != "dev" for kind in dependency["dep_kinds"])
        ]
        for node in metadata["resolve"]["nodes"]
    }
    node_crates = sorted(package for package in packages if under(package, "crates"))
    if not node_crates:
        sys.exit("FAIL: cargo resolves no package under crates/, so nothing was checked")
    found = []
    for crate in node_crates:
        chains, seen = [(crate,)], {crate}
        for chain in chains:
            if under(chain[-1], "bench"):
                found.append(" -> ".join(packages[package]["name"] for package in chain))
                continue
            for dependency in builds_with[chain[-1]]:
                if dependency not in seen:
                    seen.add(dependency)
                    chains.append((*chain, dependency))
    return found


def check() -> None:
    try:
        run = subprocess.run(
            ["cargo", "metadata", "--locked", "--all-features", "--format-version", "1"],
            stdout=subprocess.PIPE,
        )
    except OSError as error:
        sys.exit(f"FAIL: the node's dependencies cannot be read without cargo: {error}")
    if run.returncode != 0:
        sys.exit("FAIL: the node's dependencies cannot be read: cargo metadata failed")
    found = bench_chains(json.loads(run.stdout))
    if found:
        sys.exit(
            "FAIL: a node crate builds with a crate of the bench:\n"
            + "\n".join(found)
            + "\nUse it for tests only, under [dev-dependencies]."
        )
    print("No node crate builds with the bench.")


# Each case is the graph a stub cargo prints, so no case needs a toolchain or the network. The first
# table names a folder for each package. A case says who depends on whom and how (None is a normal
# dependency), then the chain that is refused, or None.
FOLDERS = {
    "node": "crates/node",
    "points": "crates/points",
    "nested": "crates/node/nested",
    "tool": "tools/tool",
    "serde": "../registry/serde",
    "device": "bench/crates/device",
    "plant": "bench/crates/plant",
    "lookalike": "bench-notes/lookalike",
}
CASES = {
    "a_tree_with_no_use_of_the_bench": ([("node", "points", [None])], None),
    "a_direct_dependency": ([("node", "device", [None])], "node -> device"),
    "a_build_dependency": ([("node", "device", ["build"])], "node -> device"),
    "a_dev_dependency": ([("node", "device", ["dev"])], None),
    "a_dev_dependency_that_is_also_a_normal_one": (
        [("node", "device", ["dev", None])],
        "node -> device",
    ),
    "a_crate_outside_both_folders_between": (
        [("node", "tool", [None]), ("tool", "device", [None])],
        "node -> tool -> device",
    ),
    # What a [patch] of a registry crate resolves to: the package is the bench's.
    "a_registry_crate_whose_dependency_is_patched": (
        [("points", "serde", [None]), ("serde", "device", [None])],
        "points -> serde -> device",
    ),
    "a_crate_nested_in_a_node_crate": ([("nested", "device", [None])], "nested -> device"),
    "a_dev_dependency_of_a_crate_that_the_node_builds_with": (
        [("node", "points", [None]), ("points", "device", ["dev"])],
        None,
    ),
    "a_bench_crate_that_builds_with_the_node": ([("device", "points", [None])], None),
    "a_cycle_through_a_dev_dependency": (
        [("points", "device", ["dev"]), ("device", "points", [None])],
        None,
    ),
    "two_bench_crates_that_use_each_other": ([("plant", "device", [None])], None),
    "a_folder_whose_name_only_starts_like_the_bench": ([("node", "lookalike", [None])], None),
}
STUB_CARGO = """#!/usr/bin/env bash
[[ " $* " == *' --locked '* && " $* " == *' --all-features '* ]] || exit 101
cat graph.json 2>/dev/null || exit 101
"""
# The check runs in the Rust lane, so each file that can break the rule turns that lane on.
INPUTS = (
    "Cargo.toml",
    "Cargo.lock",
    ".cargo/config.toml",
    "crates/kelva-node/Cargo.toml",
    "bench/crates/kelva-bench-device/Cargo.toml",
    "scripts/check-bench-containment.py",
    ".agents/gate.sh",
)


def graph(root: str, folders: dict, dependencies: list) -> dict:
    """What cargo metadata prints for a workspace at root, as far as this check reads it."""
    return {
        "workspace_root": root,
        "packages": [
            {"id": f"id of {name}", "name": name, "manifest_path": f"{root}/{folder}/Cargo.toml"}
            for name, folder in folders.items()
        ],
        "resolve": {
            "nodes": [
                {
                    "id": f"id of {name}",
                    "deps": [
                        {"pkg": f"id of {to}", "dep_kinds": [{"kind": kind} for kind in kinds]}
                        for user, to, kinds in dependencies
                        if user == name
                    ],
                }
                for name in folders
            ]
        },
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

        def case(name: str, printed: dict | None, refused: str | None) -> None:
            """Runs this script on what cargo printed. A graph of None is a cargo that fails."""
            file = tree / "graph.json"
            file.unlink(missing_ok=True)
            if printed is not None:
                file.write_text(json.dumps(printed), encoding="utf-8")
            script = [sys.executable, os.path.abspath(__file__)]
            run = subprocess.run(script, cwd=tree, env=environment, capture_output=True, text=True)
            passed = (
                run.returncode == 0
                if refused is None
                else run.returncode == 1 and f"\n{refused}\n" in f"\n{run.stderr}\n"
            )
            if not passed:
                want = "accepted" if refused is None else f"refused with {refused!r}"
                failures.append(
                    f"FAIL: check-bench-containment {name}: want it {want}, got status "
                    f"{run.returncode}: {run.stdout}{run.stderr}"
                )

        for name, (dependencies, refused) in CASES.items():
            case(name, graph(str(tree), FOLDERS, dependencies), refused)
        unread = "FAIL: the node's dependencies cannot be read: cargo metadata failed"
        case("a_cargo_that_fails", None, unread)
        unchecked = "FAIL: cargo resolves no package under crates/, so nothing was checked"
        case("a_tree_without_node_crates", graph(str(tree), {"device": "bench/a"}, []), unchecked)

    lanes = Path(__file__).resolve().parent / "ci-lanes.sh"
    for path in INPUTS:
        run = subprocess.run(
            ["bash", str(lanes), "--paths"], input=f"{path}\n", capture_output=True, text=True
        )
        if "rust=true" not in run.stdout:
            failures.append(f"FAIL: check-bench-containment: a change to {path} skips its lane")
    if failures:
        sys.exit("\n".join(failures))
    print("Bench containment rules hold.")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif not sys.argv[1:]:
        check()
    else:
        sys.exit("usage: python3 scripts/check-bench-containment.py [--self-test]")
