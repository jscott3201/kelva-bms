#!/usr/bin/env python3
"""Rust source without its comments, strings and characters, for the checks that look for code in it.

    python3 scripts/rust_text.py    check its cases (gate hygiene)

check-clock-exceptions.py, check-journal-kinds.py, check-raw-values.py, check-test-modules.py and
check-unsafe-code.py import `blanked`. The last three import `sources_of` too, and check-test-modules.py checks it.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
from pathlib import Path

# A comment, or what can hold a quote or a bracket that means nothing: a raw string, a string, a character. A
# block comment can hold others, so only its beginning is here.
PIECE = re.compile(
    r"""//[^\n]*|/\*|\b[bc]?r(#*)".*?"\1|"(?:[^"\\]|\\.)*"|'(?:\\.[^']*|[^\\'])'""", re.DOTALL
)
BLOCK_EDGE = re.compile(r"/\*|\*/")


def blanked(text: str) -> str:
    """The source with its comments, strings and characters as spaces, so that all else stays in its place."""
    code, at = [], 0
    while piece := PIECE.search(text, at):
        end, depth = piece.end(), int(piece[0] == "/*")
        while depth and (edge := BLOCK_EDGE.search(text, end)):
            end, depth = edge.end(), depth + (1 if edge[0] == "/*" else -1)
        code += [text[at : piece.start()], re.sub(r"[^\n]", " ", text[piece.start() : end])]
        at = end
    return "".join(code) + text[at:]


def sources_of(root: Path, environment: dict[str, str] | None = None) -> dict[str, str]:
    """The Rust files of the repository at `root`, by name."""
    listing = ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "*.rs"]
    run = subprocess.run(listing, cwd=root, env=environment, check=True, stdout=subprocess.PIPE)
    names = [os.fsdecode(name) for name in sorted(run.stdout.split(b"\0")) if name]
    # A file that was deleted and not staged is still listed.
    return {name: (root / name).read_text(encoding="utf-8") for name in names if (root / name).is_file()}


# Each case: a source, and the words that are left of it. A quote that is taken for the beginning or the end of a
# string hides the code up to the next one, so a case with a quote has another string after the code.
CASES = {
    "a_comment_to_the_end_of_its_line": ('a // "b\nc "d"', "a c"),
    "a_comment_in_a_comment": ('/* /* */ " */ a "b"', "a"),
    "a_comment_of_more_lines": ("/* a\n b */\nc", "c"),
    "a_comment_in_a_string": ('a("see //x") b', "a( ) b"),
    "one_after_an_escaped_quote": (
        'const Q: &str = "\\"";\n#[cfg(test)]\nmod a;\nconst R: &str = "";',
        "const Q: &str = ; #[cfg(test)] mod a; const R: &str = ;",
    ),
    "one_after_a_string_of_more_lines": (
        'const Q: &str = r#"\n" \n"#;\n#[cfg(test)]\nmod a;\nconst R: &str = "";',
        "const Q: &str = ; #[cfg(test)] mod a; const R: &str = ;",
    ),
    "a_quote_in_a_raw_string": ('r#"a " b"# c "d"', "c"),
    "a_quote_in_a_raw_string_of_bytes": ('br#"a " b"# c "d"', "c"),
    "a_quote_in_a_raw_string_for_c": ('cr#"a " b"# c "d"', "c"),
    "a_quote_in_a_character": ("'\"' a '\"'", "a"),
    "a_character_with_an_escape": ("'\\'' a '\\u{22}' b", "a b"),
    "a_lifetime": ("fn f<'a>(x: &'a str) {}", "fn f<'a>(x: &'a str) {}"),
}


def main() -> None:
    failures = []
    for name, (text, want) in CASES.items():
        got = blanked(text)
        in_place = len(got) == len(text) and all(
            now == was or (now == " " and was != "\n") for now, was in zip(got, text)
        )
        if got.split() != want.split() or not in_place:
            failures.append(f"FAIL: rust_text {name}: want {want!r} in its place, got {got!r}")
    if failures:
        sys.exit("\n".join(failures))
    print("The reader of Rust text holds.")


if __name__ == "__main__":
    main()
