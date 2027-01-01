"""Which crate of the node may use which: the layers, and what kelva-cli builds with.

scripts/check-crate-graph.py has the table of the layers, LAYERS, runs these rules on what cargo resolved, and
runs the cases below in its self-test. They refuse:

- An edge against the layer order. Every crate in crates/ sits in one layer of LAYERS, and names
  only crates in a layer below its own, or in its own layer when that layer lets its crates share.
  Every kind of dependency counts, dev-dependencies too: a test that builds a crate above its own
  builds a second copy of its own crate. Cargo refuses a cycle, not an upward edge. A crate may name
  itself under [dev-dependencies], as cargo allows, to turn on features for its own tests.
- A crate of the node that kelva-cli builds with, other than kelva-base. Its own tests may build
  with others: the rule reads normal and build dependencies only.

A crate in crates/ that no layer names, and a crate a layer names that cargo does not resolve in
crates/, are failures too, so the table and the tree cannot drift apart. The bench is outside the
layers.
"""

from __future__ import annotations

TOOL, TOOL_BUILDS_WITH = "kelva-cli", ("kelva-base",)
KINDS = {None: "normal", "build": "build", "dev": "dev"}
# What to do about each rule, in the order in which the check prints them.
HINTS = {
    "table": "To fix: place each crate in LAYERS in scripts/check-crate-graph.py and in AGENTS.md.",
    "layer": "To fix: a crate uses only crates below it, or beside it in the core; kelva-node "
    "wires the rest together.",
    "tool": f"To fix: {TOOL} builds with {', '.join(TOOL_BUILDS_WITH)} alone; its tests may name "
    "other crates of the node under [dev-dependencies].",
}


def layer_of(layers: tuple) -> dict[str, int]:
    """The place of each crate in the table, counted from the top."""
    return {name: index for index, (_, names, _) in enumerate(layers) for name in names}


def misplaced(layers: tuple, crates: dict[str, str]) -> list[tuple[str, str]]:
    """Each crate that the table and crates/ do not both have. The other rules need a table without one."""
    layer = layer_of(layers)
    return [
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


def against_the_order(layers: tuple, packages: dict, crates: dict[str, str], deps: dict) -> list[tuple[str, str]]:
    """Each edge between two crates of the node that a layer or the tool may not have, crate by crate."""
    layer = layer_of(layers)
    found = []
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
                    f"{name} -> {target} ({kinds}): {layers[mine][0]} may not use "
                    f"{layers[theirs][0]}, a layer above",
                ))
            elif theirs == mine and not layers[mine][2]:
                found.append((
                    "layer",
                    f"{name} -> {target} ({kinds}): {layers[mine][0]} do not use each other",
                ))
            built = sorted({KINDS[kind["kind"]] for kind in dependency["dep_kinds"]} - {"dev"})
            if name == TOOL and target not in TOOL_BUILDS_WITH and built:
                found.append((
                    "tool",
                    f"{name} -> {target} ({', '.join(built)}): {TOOL} builds with no crate of the "
                    f"node but {', '.join(TOOL_BUILDS_WITH)}",
                ))
    return found


NO_LAYER = "in crates/, but in no layer of scripts/check-crate-graph.py"
GONE = "in a layer of scripts/check-crate-graph.py, but cargo resolves no such crate in crates/"
ONLY_BASE = "kelva-cli builds with no crate of the node but kelva-base"
CASES = {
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
}
