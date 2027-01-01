"""The graph that the cases of scripts/check-crate-graph.py change, and the stub of cargo that prints it.

Each case is the graph a stub cargo prints, so no case needs a toolchain or the network.
DEVELOPMENT_GRAPH is development's graph when this check was written, as far as the rules read
it: each entry is (crate, dependency, kind) with the features it turns on, or a dict that also
gives a rename or a target. A case changes entries (None removes one), feature tables, folders
and the lints of a manifest, then names what is refused: each rule broken, with every line it must
print and no other, or a list with those lines and the hints in their order. A case that names nothing is accepted.
"""

from __future__ import annotations

from pathlib import Path

from crate_graph_for_tests import SHUTTLE
from crate_graph_kernel_clock import LINTS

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
TAKES_THEM = "[lints]\nworkspace = true\n"
STUB_CARGO = """#!/usr/bin/env bash
[[ " $* " == *' --locked '* && " $* " == *' --all-features '* ]] || exit 101
cat graph.json 2>/dev/null || exit 101
"""


def folders_of(layers: tuple) -> dict[str, str]:
    """Where each package of the graph is: the crates of the table of the layers, one of the bench, and libraries."""
    return {name: f"crates/{name}" for _, names, _ in layers for name in names} | {
        "kelva-bench-device": "bench/crates/kelva-bench-device",
    } | {n: f"../registry/{n}" for n in (*SHUTTLE, "tokio")}


def graph(root: str, layers: tuple, case: dict) -> dict:
    """What cargo metadata prints for the workspace of a case, as far as this check reads it."""
    folders = {
        name: folder
        for name, folder in (folders_of(layers) | case.get("folders", {})).items()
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


def write_manifests(tree: Path, layers: tuple, case: dict) -> None:
    """Writes what this check reads of each manifest itself, which is the lints."""
    folders = {"": ""} | folders_of(layers) | {k: v for k, v in case.get("folders", {}).items() if v}
    for name, folder in folders.items():
        if not folder.startswith(".."):
            manifest = tree / folder / "Cargo.toml"
            manifest.parent.mkdir(parents=True, exist_ok=True)
            lints = LINTS | case.get("lints", {})
            manifest.write_text(lints.get(name, TAKES_THEM), encoding="utf-8")
