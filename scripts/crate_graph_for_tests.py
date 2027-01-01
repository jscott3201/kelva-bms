"""What is for tests only, and where it may be turned on or named.

scripts/check-crate-graph.py runs these rules on what cargo resolved, and the cases below in its self-test. They
refuse:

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
"""

from __future__ import annotations

# The features that are for tests only, each under the key of its rule in HINTS.
BASE, FOR_TESTS = "kelva-base", {
    "clock": "simulated-clock",
    "faults": "fault-injection",
    "schemas": "journal-schemas",
}
# The library that is for tests only, and its parts, as Cargo.lock has them. Nothing compares the names: whoever
# moves the pin of shuttle looks at them again.
TEST_LIBRARIES = {"shuttle", "shuttle-engine", "shuttle-schedulers", "shuttle-std"}
SECTIONS = {None: "dependencies", "build": "build-dependencies"}
# What to do about each rule, in the order in which the check prints them.
HINTS = {
    rule: f"To fix: turn {feature} on under [dev-dependencies] only (docs/testing.md, Keeping tests "
    "fast and independent)."
    for rule, feature in FOR_TESTS.items()
} | {
    "library": "To fix: name shuttle under [dev-dependencies] only (docs/testing.md, Thread orders).",
}


def features_for_tests(packages: dict, base: str, in_bench) -> list[tuple[str, str]]:
    """Each place that turns one of FOR_TESTS on and may not, feature by feature."""
    found = []
    for rule, feature in FOR_TESTS.items():
        lines = places_of(feature, packages, base, in_bench)
        found += [(rule, line) for line in lines]
    return found


def libraries_for_tests(name: str, deps: list, packages: dict) -> list[tuple[str, str]]:
    """Each of TEST_LIBRARIES among these resolved dependencies of the package with this name, but for those
    under [dev-dependencies]. None for a package that is one of TEST_LIBRARIES itself: they name each other."""
    if name in TEST_LIBRARIES:
        return []
    built = {packages[d["pkg"]]["name"] for d in deps if any(k["kind"] != "dev" for k in d["dep_kinds"])}
    return [("library", f"{name} -> {part}: for tests only") for part in sorted(built & TEST_LIBRARIES)]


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


CLOCK_ON = ["simulated-clock"]
# Written out again and not taken from TEST_LIBRARIES, so that a name which that one loses is a red case.
SHUTTLE = ("shuttle", "shuttle-engine", "shuttle-schedulers", "shuttle-std")
CASES = {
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
        "entries": {("kelva-base", part, None): [] for part in SHUTTLE},
        "refused": {"library": [f"kelva-base -> {part}: for tests only" for part in SHUTTLE]},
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
}
