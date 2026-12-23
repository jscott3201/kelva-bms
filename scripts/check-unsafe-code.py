#!/usr/bin/env python3
"""Hold the repository to its one place with unsafe code (AGENTS.md, rule 3).

    python3 scripts/check-unsafe-code.py    check its own cases, then every Rust file (gate hygiene)

The compiler refuses unsafe code everywhere but in kelva-kernel-clock, and scripts/check-crate-graph.py
holds each crate to those lints. In that crate an attribute can still let more of it in. So this refuses,
in the tests and the bench too:

- a second `unsafe`, or a second #[expect] of the lint, wherever the first one is;
- the lint in any other attribute than an outer #[expect], unless that denies or forbids it.

It does not see what a macro puts together from pieces.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

from rust_text import blanked, sources_of

ROOT = Path(__file__).resolve().parent.parent
UNSAFE = re.compile(r"\bunsafe\b")
LINT = re.compile(r"\bunsafe_code\b")
# The word with the bracket that the lint is in, and whether an outer attribute begins right before it.
LEVEL = re.compile(r"(#\s*\[\s*)?\b(\w+)\s*\([^()]*\Z")


def refused(sources: dict[str, str]) -> list[str]:
    """Each place in these files, by name, that is one too many or takes the lint away."""
    found, unsafe, exceptions = [], [], []
    for name, text in sorted(sources.items()):
        code = blanked(text)

        def place(at: int) -> str:
            return f"{name}:{code.count(chr(10), 0, at) + 1}"

        unsafe += [place(at.start()) for at in UNSAFE.finditer(code)]
        for lint in LINT.finditer(code):
            level = LEVEL.search(code[: lint.start()])
            if level and level[1] and level[2] == "expect":
                exceptions.append(place(lint.start()))
            elif not level or level[2] not in ("deny", "forbid"):
                found.append(f"{place(lint.start())}: the lint is in no outer #[expect]")
    for what, places in (("`unsafe`", unsafe), ("#[expect] of the lint", exceptions)):
        if len(places) > 1:
            found.append(f"more than one {what}: {', '.join(places)}")
    return found


ONE = '#[expect(\n    unsafe_code,\n    reason = "one call (see there)"\n)]\nfn ask() { unsafe { call() } }\n'
OTHER = "a.rs:{}: the lint is in no outer #[expect]"
CASES = {
    "the_one_place": ({"a.rs": ONE, "b.rs": "fn b() {}"}, []),
    "no_place": ({"a.rs": "fn a() {}"}, []),
    "text_about_it": ({"a.rs": f'{ONE}// unsafe\n/// `#[allow(unsafe_code)]`\nconst A: &str = "unsafe";'}, []),
    "the_lint_denied": ({"a.rs": f"#![deny(missing_docs, unsafe_code)]\n#![forbid(unsafe_code)]\n{ONE}"}, []),
    "a_second_block_in_the_one_place": (
        {"a.rs": ONE.replace("call() }", "call() }; unsafe { call() }")},
        ["more than one `unsafe`: a.rs:5, a.rs:5"],
    ),
    "a_second_place_in_another_file": (
        {"a.rs": ONE, "tests/b.rs": ONE},
        [
            "more than one `unsafe`: a.rs:5, tests/b.rs:5",
            "more than one #[expect] of the lint: a.rs:2, tests/b.rs:2",
        ],
    ),
    "an_unsafe_function_and_attribute": (
        {"a.rs": "unsafe fn a() {}\n#[unsafe(no_mangle)]\nfn b() {}"},
        ["more than one `unsafe`: a.rs:1, a.rs:2"],
    ),
    "an_allow": ({"a.rs": '\n#[allow(dead_code, unsafe_code, reason = "x")]\nfn a() {}'}, [OTHER.format(2)]),
    "a_warning": ({"a.rs": "#[warn(unsafe_code)]\nfn a() {}"}, [OTHER.format(1)]),
    "the_lint_handed_to_a_macro": ({"a.rs": "level!{unsafe_code}\nfn a() {}"}, [OTHER.format(1)]),
    "an_exception_for_the_whole_file": ({"a.rs": "#![expect(unsafe_code)]"}, [OTHER.format(1)]),
    "an_exception_under_a_condition": (
        {"a.rs": "#[cfg_attr(unix, expect(unsafe_code))]\nfn a() {}"},
        [OTHER.format(1)],
    ),
    "an_allow_beside_a_deny": (
        {"a.rs": "#[cfg_attr(unix, deny(missing_docs), allow(unsafe_code))]\nfn a() {}"},
        [OTHER.format(1)],
    ),
}


def main() -> None:
    failures = [
        f"FAIL: check-unsafe-code {name}: want {want}, got {got}"
        for name, (sources, want) in CASES.items()
        if (got := refused(sources)) != want
    ]
    if failures:
        sys.exit("\n".join(failures))
    sources = sources_of(ROOT)
    if not sources:
        sys.exit("FAIL: git lists no Rust file, so nothing was checked")
    if found := refused(sources):
        sys.exit(
            "FAIL: unsafe code has one place in this repository (AGENTS.md, rule 3):\n"
            + "\n".join(found)
            + "\nTo fix: use what is safe. A second place needs the owner's decision first."
        )
    print("Unsafe code has at most the one place that it may have.")


if __name__ == "__main__":
    main()
