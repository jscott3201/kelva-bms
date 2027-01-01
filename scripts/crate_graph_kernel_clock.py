"""The one crate that may have unsafe code, kelva-kernel-clock: the lints that keep it the only one, and who asks it.

scripts/check-crate-graph.py runs these rules on what cargo resolved, and the cases below in its self-test. They
refuse:

- A crate of this repository, the bench's and one that the workspace excludes too, that does not take
  the workspace's lints, which forbid unsafe code. The one exception is kelva-kernel-clock, which has a
  list of its own: it says "deny" there, so that its one call can be allowed where it stands, and has
  everything else as the workspace has it (AGENTS.md, rule 3). scripts/check-unsafe-code.py holds the
  code to that one place.
- Any crate but kelva-node that names kelva-kernel-clock, for its tests too. What the kernel says of
  its clock is not yet an answer: kelva-node alone decides whether the time can be trusted.
"""

from __future__ import annotations

import os

# The one crate that may have unsafe code.
WITH_UNSAFE = "kelva-kernel-clock"
# The one crate that decides whether the clock is trusted, and so the only one that asks the kernel.
DECIDES = "kelva-node"
# What to do about each rule, in the order in which the check prints them.
HINTS = {
    "lints": "To fix: [lints] is workspace = true in every crate, and the workspace forbids unsafe_code "
    f"(AGENTS.md, rule 3). {WITH_UNSAFE} alone has a list of its own: the workspace's, with unsafe_code "
    'at "deny".',
    "trust": f"To fix: ask kelva_base::clock::trust. Only {DECIDES} names {WITH_UNSAFE}.",
}


def asks_the_kernel(name: str, deps: list, kernel_clock: str) -> list[tuple[str, str]]:
    """The package with this name, if it may not name the crate with the id `kernel_clock` and does."""
    if name in (DECIDES, WITH_UNSAFE) or all(d["pkg"] != kernel_clock for d in deps):
        return []
    return [("trust", f"{name} -> {WITH_UNSAFE}: only {DECIDES} asks the kernel about its clock")]


def without_the_lints(root: str, ours: list, manifest) -> list[tuple[str, str]]:
    """Each of our crates that does not take the workspace's lints, and the workspace if it allows unsafe code.

    `manifest` reads the one at a path."""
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
    return [("lints", line) for line in found]


# The lints as each manifest has them; "" is the one of the workspace.
LINTS = {
    "": '[workspace.lints]\nrust = { unsafe_code = "forbid", missing_docs = "deny" }\nclippy.todo = "deny"\n',
    WITH_UNSAFE: '[lints]\nrust = { unsafe_code = "deny", missing_docs = "deny" }\nclippy.todo = "deny"\n',
}
NO_LINTS = "does not take the workspace's lints"
OTHER_LINTS = f"{WITH_UNSAFE}: its own lints differ from the workspace's in more than unsafe_code"
ASKS = f"{WITH_UNSAFE}: only {DECIDES} asks the kernel about its clock"
CASES = {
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
}
