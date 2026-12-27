#!/usr/bin/env python3
"""Refuse a kind of journal entry that a crate's one list does not have.

    python3 scripts/check-journal-kinds.py    check its own cases, then crates/ (gate hygiene)

A crate lists the kinds that it writes in journal_kinds!, and the list has a test that holds the schema of each
(docs/testing.md, "Journal kinds"). What the macro writes needs a constructor that every crate can call, so the
compiler refuses no kind that somebody makes by hand, and nothing would hold its schema. This looks in the text
under crates/ for a call of that constructor, `EntryKind::listed`, for a type that says itself which kind it has,
`const KIND: EntryKind`, and for another name for `EntryKind`, which would hide both.

Tests may make kinds, in a folder named tests or a file named tests.rs: no node writes them.

It does not see what a macro puts together from pieces.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

from rust_text import blanked

ROOT = Path(__file__).resolve().parent.parent
# The one place that makes them: the trait, the constructor and the macro.
LISTS = "crates/kelva-base/src/journal/kinds.rs"
BY_HAND = re.compile(
    r"::\s*listed\b|\bEntryKind\s+as\b"
    r"|\bconst\s+KIND\s*:\s*(?:::\s*)?(?:\$?\w+\s*::\s*)*EntryKind\b"
    r"|=\s*(?:::\s*)?(?:\w+\s*::\s*)*EntryKind\s*;"
)


def refused(name: str, text: str) -> list[int]:
    """The lines of a source file that make a kind outside of a list."""
    *folders, file = Path(name).parts
    if name == LISTS or "tests" in folders or file == "tests.rs":
        return []
    code = blanked(text)
    return sorted({code.count("\n", 0, at.start()) + 1 for at in BY_HAND.finditer(code)})


LIB = "crates/kelva-x/src/lib.rs"
HAND = 'impl Body for A {\n    const KIND: EntryKind = EntryKind::listed("x.y.z");\n}'
# Each case: a file, its text, and the lines that are refused.
CASES: dict[str, tuple[str, str, list[int]]] = {
    "a_list": (LIB, 'journal_kinds! {\n    A = "x.y.z";\n}', []),
    "a_kind_that_is_only_read": (LIB, "let kind: EntryKind = A::KIND;\nkind.name()", []),
    "a_kind_by_hand": (LIB, HAND, [2]),
    "a_kind_by_its_whole_path": (
        LIB,
        'const A: B = kelva_base::journal::EntryKind\n    ::listed("x.y.z");',
        [2],
    ),
    "a_kind_of_another_type": (LIB, "impl Body for A {\n    const KIND: journal::EntryKind = B::KIND;\n}", [2]),
    "a_kind_of_another_type_by_its_path_from_the_root": (
        LIB,
        "impl Body for A {\n    const KIND: ::kelva_base::journal::EntryKind = B::KIND;\n}",
        [2],
    ),
    "a_constructor_that_is_handed_on": (LIB, "names.map(EntryKind::listed)", [1]),
    "another_name_for_the_type": (LIB, "use kelva_base::journal::{Body, EntryKind as Kind};", [1]),
    "another_type_for_the_type": (LIB, "type Kind = kelva_base::journal::EntryKind;", [1]),
    "another_type_for_the_type_by_its_path_from_the_root": (LIB, "type Kind = ::kelva_base::journal::EntryKind;", [1]),
    "text_about_it": (LIB, '//! EntryKind::listed\nconst A: &str = "EntryKind::listed";', []),
    "a_kind_of_something_else": (LIB, "const KIND: EntityKind = EntityKind::Point;\nfn listed() {}\nlisted();", []),
    "the_lists_themselves": (LISTS, HAND, []),
    "a_test": ("crates/kelva-x/src/a/tests.rs", HAND, []),
    "a_module_of_the_tests": ("crates/kelva-x/src/a/tests/b.rs", HAND, []),
    "a_file_whose_name_only_ends_in_tests": ("crates/kelva-x/src/more_tests.rs", HAND, [2]),
}


def main() -> None:
    failures = [
        f"FAIL: check-journal-kinds {case}: want {want}, got {got}"
        for case, (name, text, want) in CASES.items()
        if (got := refused(name, text)) != want
    ]
    if failures:
        sys.exit("\n".join(failures))
    sources = {
        path.relative_to(ROOT).as_posix(): path.read_text(encoding="utf-8")
        for path in sorted((ROOT / "crates").rglob("*.rs"))
    }
    # The same text under another name is refused, so the words that this looks for are still those of the code.
    if len(refused(LIB, sources.get(LISTS, ""))) < 2:
        sys.exit(f"FAIL: {LISTS} makes no kind that this check knows, so nothing was checked")
    found = [f"{name}:{line}" for name, text in sources.items() for line in refused(name, text)]
    if found:
        sys.exit(
            "FAIL: a kind of journal entry is made outside of a list, so nothing holds its schema:\n"
            + "\n".join(found)
            + "\nPut the type of its body into the crate's journal_kinds! (docs/testing.md, Journal kinds)."
        )
    print("Every kind of journal entry is in the list of its crate.")


if __name__ == "__main__":
    main()
