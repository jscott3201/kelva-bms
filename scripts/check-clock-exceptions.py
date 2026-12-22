#!/usr/bin/env python3
"""Refuse an attribute in the node's code that takes more than one place out of the check of clock reads.

    python3 scripts/check-clock-exceptions.py    check its own cases, then crates/ (gate hygiene)

The gate has clippy refuse a read of a clock around the node's clock port (docs/testing.md, "Clock
reads"). A place that has to stay carries #[expect(clippy::disallowed_methods, reason = "...")], and
clippy refuses an #[allow] and an #[expect] without a reason. What it does not refuse is what this
looks for in the text under crates/:

- the lint in anything but an outer #[expect], or in one on a module, an impl or a trait, which hides
  every read that comes later, or on a static or a const, which can hand the clock to every caller;
- a group that holds the lint, and what turns off the refusal of #[allow], in any attribute;
- code that is there, or not there, only while clippy looks: cfg(clippy).

An attribute that only makes a lint stricter (deny, forbid, warn) passes. An exception for one platform is a
#[cfg] on a statement with an #[expect] of its own: one in a cfg_attr is refused.

It does not see an attribute that a macro puts together from pieces. Nor does it look at what a function
with an exception hands to its callers: that is for a reviewer.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# A comment, or what can hold a quote or a bracket that means nothing: a raw string, a string, a character. A
# block comment can hold others, so only its beginning is here.
PIECE = re.compile(
    r"""//[^\n]*|/\*|\b[bc]?r(#*)".*?"\1|"(?:[^"\\]|\\.)*"|'(?:\\.[^']*|[^\\'])'""", re.DOTALL
)
BLOCK_EDGE = re.compile(r"/\*|\*/")
ATTRIBUTE = re.compile(r"#\s*!?\s*\[[^\[\]]*\]")
# The lint by its old name too.
LINT = re.compile(r"\bdisallowed_methods?\b")
WIDER = re.compile(r"\bclippy\s*::\s*(?:all|style|restriction|allow_attributes\w*)\b")
STRICTER = re.compile(r"#\s*!?\s*\[\s*(?:deny|forbid|warn)\s*\(")
EXCEPTION = re.compile(r"#\s*\[\s*expect\s*\(")
MANY_PLACES = re.compile(
    rf"(?:\s*{ATTRIBUTE.pattern})*\s*(?:pub\s*(?:\([^)]*\)\s*)?)?(?:mod|impl|trait|static|const(?!\s+fn))\b"
)
ONLY_FOR_CLIPPY = re.compile(r"\bclippy\b(?!\s*::)")


def bare(text: str) -> str:
    """The source without its comments, strings and characters, each line where it was."""
    code, at = "", 0
    while piece := PIECE.search(text, at):
        end, depth = piece.end(), int(piece[0] == "/*")
        while depth and (edge := BLOCK_EDGE.search(text, end)):
            end, depth = edge.end(), depth + (1 if edge[0] == "/*" else -1)
        code += text[at : piece.start()] + ("\n" * text.count("\n", piece.start(), end) or " ")
        at = end
    return code + text[at:]


def refused(text: str) -> list[tuple[int, str]]:
    """Each line of a source file with such an attribute, and what is wrong with it."""
    code = bare(text)
    found = []
    for attribute in ATTRIBUTE.finditer(code):
        if STRICTER.match(attribute[0]):
            continue
        if WIDER.search(attribute[0]):
            found.append((attribute.start(), "the attribute names more than the one lint"))
        elif LINT.search(attribute[0]):
            if not EXCEPTION.match(attribute[0]):
                found.append((attribute.start(), "the attribute is no outer #[expect]"))
            elif MANY_PLACES.match(code, attribute.end()):
                found.append((attribute.start(), "the attribute is on a mod, impl, trait, static or const"))
    found += [(at.start(), "the code asks whether clippy looks") for at in ONLY_FOR_CLIPPY.finditer(code)]
    return [(code.count("\n", 0, at) + 1, why) for at, why in sorted(found)]


GOOD = '#[expect(clippy::disallowed_methods, reason = "a wait")]'
MANY, WIDE, OTHER = "is on a mod, impl", "names more than", "is no outer #[expect]"
CASES = {
    "an_exception_on_a_function": (f"{GOOD}\nfn read() {{}}", None),
    "an_exception_on_a_statement": (f"fn a() {{ {GOOD} let now = Instant::now(); }}", None),
    "an_exception_before_a_module_that_it_is_not_on": (f"{GOOD}\nfn a() {{}}\nmod m {{}}", None),
    "another_lint_on_a_module": ('#[allow(clippy::unwrap_used, reason = "a test")]\nmod m {}', None),
    "another_lint_in_a_crate": ('#![allow(clippy::unwrap_used, reason = "a test")]', None),
    "text_about_it": ('//! `#![allow(clippy::all)]`\n/* #![allow(clippy::all)] */\nconst A: &str = "clippy";', None),
    "an_exception_on_a_module": (f"{GOOD}\nmod m {{}}", MANY),
    "one_on_a_module_that_is_seen_outside": (f"{GOOD}\n// Why.\n#[cfg(unix)]\npub(crate) mod m;", MANY),
    "one_whose_reason_looks_like_a_comment": (
        '#[expect(clippy::disallowed_methods, reason = "see //x")] mod m {}',
        MANY,
    ),
    "one_after_a_quote_in_a_character": (f"const Q: char = '\"';\n{GOOD}\nmod m {{}}", MANY),
    "one_after_a_quote_in_a_raw_string": (f'const Q: &str = r#"a " b"#;\n{GOOD}\nmod m {{}}', MANY),
    "one_on_an_impl": (f"{GOOD}\nimpl A {{}}", MANY),
    "one_on_a_trait": (f"{GOOD}\npub trait A {{}}", MANY),
    "one_on_a_static": (f"{GOOD}\npub static NOW: fn() -> Instant = Instant::now;", MANY),
    "one_on_a_const": (f"{GOOD}\nconst CLOCK: Clock = Clock::system();", MANY),
    "one_on_a_function_that_is_const": (f"{GOOD}\npub const fn clock() -> Clock {{ Clock::system() }}", None),
    "an_allow_after_a_comment_in_a_comment": (
        '/* /* */ " */\n#![allow(clippy::disallowed_methods)]\nconst A: &str = "x";',
        OTHER,
    ),
    "the_lint_denied": ("#![deny(clippy::disallowed_methods)]\n#[warn(clippy::all)]\nmod m {}", None),
    "an_allow_beside_a_deny": (
        "#[cfg_attr(unix, deny(clippy::panic), allow(clippy::disallowed_methods))]\nfn a() {}",
        OTHER,
    ),
    "an_inner_exception": ('mod m { #![expect(clippy::disallowed_methods, reason = "x")] }', OTHER),
    "an_inner_allow": ('#![allow(clippy::disallowed_methods, reason = "x")]', OTHER),
    "an_allow_under_a_condition": ("#[cfg_attr(unix, allow(clippy::disallowed_methods))]\nfn a() {}", OTHER),
    "the_old_name_of_the_lint": ("#![allow(clippy::disallowed_method)]", OTHER),
    "every_lint_of_clippy": ("#![allow(clippy::all)]", WIDE),
    "the_group_of_the_lint_on_a_module": ('#[expect(clippy::style, reason = "x")]\nmod m {}', WIDE),
    "the_lints_that_refuse_an_allow": (
        "#[allow(clippy::allow_attributes, clippy::disallowed_methods)]\nfn a() {}",
        WIDE,
    ),
    "the_group_of_those": ("#[allow(\n    clippy::restriction,\n    clippy::disallowed_methods\n)]\nfn a() {}", WIDE),
    "code_that_clippy_does_not_see": ("#[cfg(not(clippy))]\nfn a() {}", "asks whether"),
}


def main() -> None:
    failures = []
    for name, (text, want) in CASES.items():
        got = refused(text)
        if not (got == [] if want is None else len(got) == 1 and want in got[0][1]):
            failures.append(f"FAIL: check-clock-exceptions {name}: want {want or 'nothing'!r}, got {got}")
    if refused(f"\n/*\n*/{GOOD}\nmod m {{}}")[0][0] != 3:
        failures.append("FAIL: check-clock-exceptions: it names another line than the one")
    if failures:
        sys.exit("\n".join(failures))
    sources = sorted((ROOT / "crates").rglob("*.rs"))
    if not sources:
        sys.exit("FAIL: there is no source file under crates/, so nothing was checked")
    found = [
        f"{path.relative_to(ROOT)}:{line}: {why}"
        for path in sources
        for line, why in refused(path.read_text(encoding="utf-8"))
    ]
    if found:
        sys.exit(
            "FAIL: the check of clock reads would pass over code here:\n"
            + "\n".join(found)
            + "\nPut #[expect(clippy::disallowed_methods, reason = \"...\")] on the function or the statement"
            + " that reads, and for one platform a #[cfg] beside it, no cfg_attr (docs/testing.md, Clock reads)."
        )
    print("Every exception from the check of clock reads is for one place.")


if __name__ == "__main__":
    main()
