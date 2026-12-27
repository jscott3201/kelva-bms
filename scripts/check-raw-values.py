#!/usr/bin/env python3
"""Hold the raw value of a secret or a personal value to the files that may have it.

    python3 scripts/check-raw-values.py    check its own cases, then crates/ (gate hygiene)

kelva_base::redacted has a type for each, which prints a marker and gives its value only by one call:
Secret::reveal_secret and Personal::reveal_personal. A type that holds one gives it out by a call of the same
name. So the name of a call in the code is a place that has the raw value, however it is written: over two
lines, by its path, or handed on as a function. This refuses, in the files under crates/:

- such a name in a file that ALLOWED does not list for that call;
- a file that ALLOWED lists for a call and that has none, so that the list says what is there.

A new file belongs in the list only when it writes the value where it has to be: a row, an answer, a request
to another machine. Never for the log, an error, a panic, or what a command prints: when a service runs it, that
is in the system journal.

Tests may call them: a file in a folder named tests or with the name tests.rs, and in any file a module that is
written #[cfg(test)] mod name { }. Other code under a cfg(test) counts as code of the node, also a test module
that is written in another way, such as pub(crate) mod tests { }: a call there is refused.

It does not see:

- what a listed file does with the value, such as giving it out by a function with another name, or writing it
  into a log line there: that is for a reviewer of the file;
- a value that nobody has wrapped, such as a text of a request or of the store before it is a name;
- a call whose name a macro puts together from pieces, and code that an include! takes in;
- code of the node in a folder named tests or in a file named tests.rs.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path, PurePosixPath

from rust_text import blanked, sources_of

ROOT = Path(__file__).resolve().parent.parent
# The files that may have each call, and what for.
ALLOWED = {
    "reveal_personal": {
        "crates/kelva-api/src/answer/claim.rs": "the answer says who wrote and who released",
        "crates/kelva-api/src/request.rs": "the name in a request is checked and becomes a PersonName",
        "crates/kelva-base/src/journal/actor.rs": "the columns of an entry, and the text of an actor in a table",
        "crates/kelva-base/src/redacted.rs": "it defines the call",
        "crates/kelva-model/src/draft/table.rs": "the rows of a draft say who opened, changed and discarded it",
        "crates/kelva-model/src/revision.rs": "a publisher that does not fit the row is refused",
        "crates/kelva-model/src/revision/row.rs": "the row of a revision and its digest have the publisher",
        "crates/kelva-node/src/node/file_authority.rs": "the digest of the level table covers who confirmed it",
        "crates/kelva-points/src/command/ledger/row.rs": "the row of a claim says who wrote and who released",
        "crates/kelva-points/src/command/request.rs": "PersonName has the call under the same name",
        "crates/kelva-runtime/src/record/binding.rs": "the row of a rule's input says who chose its point",
    },
    "reveal_secret": {
        "crates/kelva-base/src/redacted.rs": "it defines the call",
    },
}
TEST_MODULE = re.compile(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\](?:\s*#\s*\[[^\[\]]*\])*\s*mod\s+\w+\s*\{")
BRACKET = re.compile(r"[{}]")


def is_for_tests(name: str) -> bool:
    *folders, file = PurePosixPath(name).parts
    return "tests" in folders or file == "tests.rs"


def code_of_the_node(text: str) -> str:
    """The code of a file with its modules for tests as spaces, so that all else stays in its place."""
    code = blanked(text)
    while module := TEST_MODULE.search(code):
        end, depth = module.end(), 1
        while depth and (bracket := BRACKET.search(code, end)):
            end, depth = bracket.end(), depth + (1 if bracket[0] == "{" else -1)
        code = code[: module.start()] + re.sub(r"[^\n]", " ", code[module.start() : end]) + code[end:]
    return code


def refused(sources: dict[str, str], allowed: dict[str, dict[str, str]]) -> list[str]:
    """Each call in these files, by name, that is not allowed, and each file that is allowed one and has none."""
    nodes = {
        name: code_of_the_node(text)
        for name, text in sorted(sources.items())
        if name.startswith("crates/") and not is_for_tests(name)
    }
    found = []
    for call, files in allowed.items():
        has_one = set()
        for name, code in nodes.items():
            for at in re.finditer(rf"\b{call}\b", code):
                has_one.add(name)
                if name not in files:
                    line = code.count("\n", 0, at.start()) + 1
                    found.append(f"{name}:{line}: {call} in a file that the list does not have for it")
        found += [f"{name}: the list has it for {call}, and it has none" for name in files if name not in has_one]
    return found


ROW, KEY, LOG = "crates/a/src/row.rs", "crates/a/src/key.rs", "crates/a/src/log.rs"
PERSONAL, SECRET = "reveal_personal", "reveal_secret"
CALL = "fn put(name: &Name) {\n    store(name.reveal_personal());\n}\n"
OPEN = "fn open(key: &Key) { door(key.reveal_secret()); }"
LISTED = {PERSONAL: {ROW: "a row"}, SECRET: {KEY: "a door"}}
NOT_LISTED = LOG + ":{}: {} in a file that the list does not have for it"
QUOTES = "const A: char = '\"';\nconst B: &str = \"}\";\n"
# Each case: the text of a file by its name, beside the two listed ones or in place of one, and what is refused.
CASES: dict[str, tuple[str, str, list[str]]] = {
    "a_file_without_a_call": (LOG, "fn a() {}", []),
    "a_call": (LOG, CALL, [NOT_LISTED.format(2, PERSONAL)]),
    "a_call_over_two_lines": (
        LOG,
        "fn a() {\n    b\n        .reveal_personal\n        ();\n}",
        [NOT_LISTED.format(3, PERSONAL)],
    ),
    "a_call_by_its_path": (LOG, "fn a() { Personal::<Name>::reveal_personal(&b); }", [NOT_LISTED.format(1, PERSONAL)]),
    "a_call_handed_on": (LOG, "fn a() { b.map(PersonName::reveal_personal); }", [NOT_LISTED.format(1, PERSONAL)]),
    "a_call_by_its_raw_name": (LOG, "fn a() { b.r#reveal_personal(); }", [NOT_LISTED.format(1, PERSONAL)]),
    "a_call_in_a_macro": (LOG, "fn a() { info!(name = b.reveal_personal()); }", [NOT_LISTED.format(1, PERSONAL)]),
    "two_calls": (LOG, f"{CALL}{CALL}", [NOT_LISTED.format(line, PERSONAL) for line in (2, 5)]),
    "a_call_of_the_other_type": (LOG, "fn a() { b.reveal_secret(); }", [NOT_LISTED.format(1, SECRET)]),
    "another_word": (LOG, "fn a() { b.reveal_personal_id(); c.not_reveal_personal(); }", []),
    "text_about_it": (LOG, '/// [`reveal_personal`]\n// reveal_secret\nconst A: &str = "reveal_personal";', []),
    "a_test_in_the_same_file": (
        LOG,
        f'fn a() {{}}\n#[cfg(test)]\n#[allow(x, reason = "a ] b")]\nmod tests {{\n{QUOTES}{CALL}}}',
        [],
    ),
    "tests_in_two_modules": (LOG, f"#[cfg(test)]\nmod a {{ {CALL}}}\n#[cfg(test)]\nmod b {{ {CALL}}}", []),
    "a_test_module_written_in_another_way": (
        LOG,
        f"#[cfg(test)]\npub(crate) mod tests {{\n{CALL}}}",
        [NOT_LISTED.format(4, PERSONAL)],
    ),
    "a_call_after_the_tests": (
        LOG,
        f"#[cfg(test)]\nmod tests {{ {QUOTES}}}\n{CALL}",
        [NOT_LISTED.format(6, PERSONAL)],
    ),
    "a_call_in_a_module_that_a_build_has": (
        LOG,
        f'#[cfg(any(test, feature = "x"))]\nmod a {{\n{CALL}}}\nmod b {{\n{CALL}}}',
        [NOT_LISTED.format(line, PERSONAL) for line in (4, 9)],
    ),
    "a_file_of_tests": ("crates/a/src/log/tests.rs", CALL, []),
    "a_file_in_a_folder_of_tests": ("crates/a/tests/log/main.rs", CALL, []),
    "a_name_that_only_ends_in_tests": (
        "crates/a/src/contests.rs",
        CALL,
        [f"crates/a/src/contests.rs:2: {PERSONAL} in a file that the list does not have for it"],
    ),
    "a_file_of_the_bench": ("bench/crates/a/src/lib.rs", CALL, []),
}
NONE = ROW + f": the list has it for {PERSONAL}, and it has none"
CASES |= {
    "a_listed_file_without_a_call": (ROW, "fn put() {}", [NONE]),
    "a_listed_file_with_a_call_in_a_comment": (ROW, "// reveal_personal\nfn put() {}", [NONE]),
    "a_listed_file_with_a_call_in_its_tests_alone": (ROW, f"#[cfg(test)]\nmod tests {{\n{CALL}}}", [NONE]),
    "a_listed_file_with_the_other_call": (
        ROW,
        OPEN,
        [NONE, f"{ROW}:1: {SECRET} in a file that the list does not have for it"],
    ),
    "a_file_listed_for_the_other_call": (
        KEY,
        CALL,
        [
            f"{KEY}:2: {PERSONAL} in a file that the list does not have for it",
            f"{KEY}: the list has it for {SECRET}, and it has none",
        ],
    ),
}


def failures_of_the_cases() -> list[str]:
    failures = []

    def expect(case: str, got: list[str], want: list[str]) -> None:
        if got != want:
            failures.append(f"FAIL: check-raw-values {case}: want {want}, got {got}")

    for case, (name, text, want) in CASES.items():
        expect(case, refused({ROW: CALL, KEY: OPEN, name: text}, LISTED), want)
    expect("a_listed_file_that_is_gone", refused({KEY: OPEN}, LISTED), [NONE])
    return failures


def main() -> None:
    if failures := failures_of_the_cases():
        sys.exit("\n".join(failures))
    if found := refused(sources_of(ROOT), ALLOWED):
        sys.exit(
            "FAIL: the raw value of a secret or a personal value is not where the list says:\n"
            + "\n".join(found)
            + "\nTo fix: hand on the wrapper, which prints a marker. A place that has to have the value goes into"
            + " ALLOWED in scripts/check-raw-values.py with its reason."
        )
    print("Only the listed files have the raw value of a secret or a personal value.")


if __name__ == "__main__":
    main()
