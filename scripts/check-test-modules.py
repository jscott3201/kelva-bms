#!/usr/bin/env python3
"""Refuse a file that only tests use where the coverage of its crate counts it as code.

    python3 scripts/check-test-modules.py    check its own cases, then this repository (gate hygiene)

The coverage tool leaves out a file in a folder named tests and a file named tests.rs. In another place
such a file counts, and the numbers of its crate are not those of its own code (docs/testing.md,
"Coverage"). So this looks at each `mod name;` that only tests have, and refuses it when its file has
another place than those two, also one of the few others that the tool leaves out, such as more_tests.rs:

- one under a cfg that nothing but a test turns on: cfg(test), cfg(all(test, unix)). One that a build can
  turn on, such as cfg(any(test, feature = "x")), passes;
- one inside a module, or in a file, that only tests have. The file of a module inside `mod tests` lies in
  tests/ by itself, so this finds a #[path] that leads out of there. A file that the crate has too passes.

A file that says #![cfg(test)] of itself is refused in the same way. So is a `mod name;` of the tests whose
file is not found, because nobody could say where it counts. It reads what git tracks and new files that git
does not ignore.

It does not see a file that an include! takes in, a `mod` line or a cfg that a macro writes, and a cfg inside
a cfg_attr. It takes each cfg for itself and every condition but `test` as one that can be on or off, so it
passes two that only together leave nothing but tests. Nor does it look for the reverse, code of the crate in
a folder named tests, which no coverage counts.
"""

from __future__ import annotations

import itertools
import os
import re
import subprocess
import sys
import tempfile
from collections.abc import Iterator
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parent.parent
# A comment, or what can hold a quote or a bracket that means nothing: a raw string, a string, a character. A
# block comment can hold others, so only its beginning is here.
PIECE = re.compile(
    r"""//[^\n]*|/\*|\b[bc]?r(#*)".*?"\1|"(?:[^"\\]|\\.)*"|'(?:\\.[^']*|[^\\'])'""", re.DOTALL
)
BLOCK_EDGE = re.compile(r"/\*|\*/")
# The beginning of an attribute, a module, or the end of whatever an attribute stands on.
TOKEN = re.compile(r"#\s*(!?)\s*\[|\bmod\s+(?:r#)?(\w+)\s*([;{])|[{};]")
CFG = re.compile(r"\s*cfg\s*\((.*)\)\s*", re.DOTALL)
PATH = re.compile(r'\s*path\s*=\s*r?#*"([^"]*)"')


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


def values(words: list[str], test: bool) -> set[bool]:
    """What the condition at the front of `words` can be, with `test` as given. Takes it off."""
    word = words.pop(0)
    if words[:1] != ["("]:
        return {test} if word == "test" else {True, False}
    words.pop(0)
    parts = []
    while words[0] != ")":
        parts.append(values(words, test))
    words.pop(0)
    if word == "not":
        return {not value for value in parts[0]}
    if word in ("all", "any"):
        return {(all if word == "all" else any)(row) for row in itertools.product(*parts)}
    return {True, False}


def only_in_tests(attribute: str) -> bool:
    """Whether this is a cfg that nothing but a test turns on."""
    if not (condition := CFG.fullmatch(attribute)):
        return False
    words = re.findall(r"\w+|[()]", condition[1])
    return True in values(words[:], test=True) and True not in values(words, test=False)


def end_of_attribute(code: str, at: int) -> int:
    depth = 1
    while depth and at < len(code):
        depth += {"[": 1, "]": -1}.get(code[at], 0)
        at += 1
    return at - 1


def is_left_out(name: str) -> bool:
    """Whether the file has a place that no coverage counts."""
    *folders, file = PurePosixPath(name).parts
    return "tests" in folders or file == "tests.rs"


def modules(name: str, text: str) -> Iterator[tuple[int, bool, list[str]]]:
    """Each `mod name;` of a file: its line, whether only tests have it, and the files that it can mean.

    A file that says #![cfg(test)] comes as such a line that means the file itself.
    """
    code = blanked(text)
    folder, stem = PurePosixPath(name).parent, PurePosixPath(name).stem
    # A module of lib.rs lies beside it, one of rule.rs in rule/. The root of a binary, src/bin/tool.rs, looks
    # like rule.rs and has its modules beside it, and so has a file that a #[path] names.
    homes = [folder] if stem in ("lib", "main", "mod") else [folder / stem, folder]
    # The blocks around the place, the file first: the modules that are open, and whether only tests have it.
    around: list[tuple[tuple[str, ...], bool]] = [((), is_left_out(name))]
    for_tests, path, at = False, None, 0
    while token := TOKEN.search(code, at):
        at = token.end()
        line = code.count("\n", 0, token.start()) + 1
        opened, inherited = around[-1]
        if token[1] is not None:
            end = end_of_attribute(code, at)
            if only_in_tests(code[at:end]):
                if token[1]:
                    around[-1] = (opened, True)
                    if len(around) == 1:
                        yield line, True, [name]
                else:
                    for_tests = True
            elif named := PATH.match(text, at, end):
                path = named[1]
            at = end
            continue
        only = inherited or for_tests
        if token[3] == ";":
            ends = [path] if path else [f"{token[2]}.rs", f"{token[2]}/mod.rs"]
            places = [folder] if path and not opened else homes
            files = [place.joinpath(*opened, end) for place in places for end in ends]
            yield line, only, [os.path.normpath(file) for file in files]
        elif token[0].endswith("{"):
            around.append((opened + ((token[2],) if token[2] else ()), only))
        elif token[0] == "}" and len(around) > 1:
            around.pop()
        for_tests, path = False, None


def refused(sources: dict[str, str]) -> list[str]:
    """What is wrong with the modules of these source files, given by their names."""
    in_tests, in_a_build = [], set()
    for name, text in sources.items():
        for line, only, files in modules(name, text):
            file = next((file for file in files if file in sources), None)
            if only:
                in_tests.append((name, line, file, files))
            else:
                in_a_build.add(file)
    found = []
    for name, line, file, files in in_tests:
        if file is None:
            found.append(f"{name}:{line}: only tests have this module, and there is no {' or '.join(files)}")
        elif not is_left_out(file) and (file == name or file not in in_a_build):
            found.append(f"{name}:{line}: only tests use {file}")
    return found


def sources_of(root: Path, environment: dict[str, str] | None = None) -> dict[str, str]:
    """The Rust files of the repository at `root`, by name."""
    listing = ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "*.rs"]
    run = subprocess.run(listing, cwd=root, env=environment, check=True, stdout=subprocess.PIPE)
    names = [os.fsdecode(name) for name in sorted(run.stdout.split(b"\0")) if name]
    # A file that was deleted and not staged is still listed.
    return {name: (root / name).read_text(encoding="utf-8") for name in names if (root / name).is_file()}


LIB, RULE, MAIN = "src/lib.rs", "src/rule.rs", "tests/it/main.rs"
# Each case: a file and its text, the other files with theirs, and the line that is refused with the file that
# it means, or None.
Case = tuple[str, str, dict[str, str], tuple[int, str] | None]
CASES: dict[str, Case] = {
    "the_plain_form": (LIB, "#[cfg(test)]\nmod a;", {"src/a.rs": ""}, (2, "src/a.rs")),
    "on_one_line": (LIB, "mod b;\n#[cfg(test)] mod a;", {"src/a.rs": "", "src/b.rs": ""}, (2, "src/a.rs")),
    "one_that_the_crate_sees": (LIB, "#[cfg(test)]\npub(crate) mod a;", {"src/a.rs": ""}, (2, "src/a.rs")),
    "one_with_other_things_between": (
        LIB,
        '#[cfg(test)]\n// Why; not {.\n\n/* a\n; */\n#[allow(x, reason = "a ] ; b")]\n#[x([1], { 2 })]\nmod a;',
        {"src/a.rs": ""},
        (8, "src/a.rs"),
    ),
    "one_with_the_cfg_last": (LIB, "/// It.\n#[x]\n#[cfg(test)]\nmod a;", {"src/a.rs": ""}, (4, "src/a.rs")),
    "tests_on_one_system": (LIB, "#[cfg(all(test, unix))]\nmod a;", {"src/a.rs": ""}, (2, "src/a.rs")),
    "tests_in_a_nested_condition": (
        LIB,
        '#[cfg(all(not(windows), any(test, all(test, feature = "x"))))]\nmod a;',
        {"src/a.rs": ""},
        (2, "src/a.rs"),
    ),
    "not_the_opposite_of_tests": (LIB, "#[cfg(not(not(test)))]\nmod a;", {"src/a.rs": ""}, (2, "src/a.rs")),
    "a_cfg_beside_another": (LIB, "#[cfg(test)]\n#[cfg(unix)]\nmod a;", {"src/a.rs": ""}, (3, "src/a.rs")),
    "every_build_but_a_test": (LIB, "#[cfg(not(test))]\nmod a;", {"src/a.rs": ""}, None),
    "nothing_at_all": (LIB, "#[cfg(any())]\nmod a;", {"src/a.rs": ""}, None),
    "what_a_build_can_turn_on": (LIB, '#[cfg(any(test, feature = "x"))]\nmod a;', {"src/a.rs": ""}, None),
    "a_feature_with_the_name_of_tests": (LIB, '#[cfg(feature = "test")]\nmod a;', {"src/a.rs": ""}, None),
    "a_condition_with_brackets_of_its_own": (LIB, "#[cfg(version(test))]\nmod a;", {"src/a.rs": ""}, None),
    "text_about_it": (
        LIB,
        '// #[cfg(test)]\n/* /* */ #[cfg(test)] */\n#[doc = "#[cfg(test)]"]\n#[doc = r"#[cfg(test)]"]\nmod a;',
        {"src/a.rs": ""},
        None,
    ),
    "one_after_a_quote_in_a_character": (
        LIB,
        "const Q: char = '\"';\n#[cfg(test)]\nmod a;\nconst R: char = '\"';",
        {"src/a.rs": ""},
        (3, "src/a.rs"),
    ),
    "one_after_a_quote_in_a_raw_string": (
        LIB,
        'const Q: &str = r#"a " b"#;\n#[cfg(test)]\nmod a;\nconst R: &str = "";',
        {"src/a.rs": ""},
        (3, "src/a.rs"),
    ),
    "a_cfg_on_the_item_before": (
        LIB,
        "#[cfg(test)]\nuse b::c;\nmod a;\n#[cfg(test)]\nfn f() {}\nmod d;",
        {"src/a.rs": "", "src/d.rs": ""},
        None,
    ),
    "a_module_in_the_same_file": (LIB, "#[cfg(test)]\nmod a { fn f() {} }\nmod b;", {"src/b.rs": ""}, None),
    "one_in_a_module_in_the_same_file": (
        LIB,
        "#[cfg(test)]\nmod b {\n    fn f() {}\n    mod a;\n}",
        {"src/b/a.rs": ""},
        (4, "src/b/a.rs"),
    ),
    "one_in_a_module_that_says_so_inside": (
        LIB,
        "mod b {\n    #![cfg(test)]\n    mod a;\n}",
        {"src/b/a.rs": ""},
        (3, "src/b/a.rs"),
    ),
    "one_in_tests_in_the_same_file": (
        RULE,
        "#[cfg(test)]\nmod tests { mod a; }",
        {"src/rule/tests/a.rs": ""},
        None,
    ),
    "the_tests_themselves": (LIB, "#[cfg(test)]\nmod tests;", {"src/tests.rs": ""}, None),
    "the_tests_as_a_folder": (LIB, "#[cfg(test)]\nmod tests;", {"src/tests/mod.rs": ""}, None),
    "a_name_that_only_ends_in_tests": (
        LIB,
        "#[cfg(test)]\nmod more_tests;",
        {"src/more_tests.rs": ""},
        (2, "src/more_tests.rs"),
    ),
    "a_folder_that_only_ends_in_tests": (
        "src/contests.rs",
        "#[cfg(test)]\nmod a;",
        {"src/contests/a.rs": ""},
        (2, "src/contests/a.rs"),
    ),
    "a_module_of_a_module": (
        RULE,
        "#[cfg(test)]\nmod a;",
        {"src/rule/a.rs": "", "src/a.rs": ""},
        (2, "src/rule/a.rs"),
    ),
    "a_module_of_a_binary": ("src/bin/tool.rs", "#[cfg(test)]\nmod a;", {"src/bin/a.rs": ""}, (2, "src/bin/a.rs")),
    "a_module_of_a_program": (
        "src/main.rs",
        "#[cfg(test)]\nmod a;",
        {"src/a.rs": "", "src/main/a.rs": ""},
        (2, "src/a.rs"),
    ),
    "a_module_of_a_folder": (
        "src/b/mod.rs",
        "#[cfg(test)]\nmod a;",
        {"src/b/a/mod.rs": "", "src/b/mod/a.rs": ""},
        (2, "src/b/a/mod.rs"),
    ),
    "a_name_that_is_a_keyword": (LIB, "#[cfg(test)]\nmod r#type;", {"src/type.rs": ""}, (2, "src/type.rs")),
    "a_path": (RULE, '#[cfg(test)]\n#[path = "b/c.rs"]\nmod a;', {"src/b/c.rs": ""}, (3, "src/b/c.rs")),
    "a_path_into_tests": (RULE, '#[cfg(test)]\n#[path = "tests/c.rs"]\nmod a;', {"src/tests/c.rs": ""}, None),
    "a_path_in_a_module_in_the_same_file": (
        RULE,
        '#[cfg(test)]\nmod b { #[path = "../c.rs"] mod a; }',
        {"src/rule/c.rs": ""},
        (2, "src/rule/c.rs"),
    ),
    "a_path_on_the_module_before": (
        LIB,
        '#[path = "tests/c.rs"]\nmod b;\n#[cfg(test)]\nmod a;',
        {"src/tests/c.rs": "", "src/a.rs": ""},
        (4, "src/a.rs"),
    ),
    "a_path_out_of_the_tests": (
        "src/tests.rs",
        '#[path = "a.rs"]\nmod a;',
        {"src/a.rs": ""},
        (2, "src/a.rs"),
    ),
    "a_module_of_an_integration_test": (MAIN, "mod a;", {"tests/it/a.rs": ""}, None),
    "code_that_only_an_integration_test_has": (
        MAIN,
        '#[path = "../../src/a.rs"]\nmod a;',
        {"src/a.rs": "", LIB: "mod b;", "src/b.rs": ""},
        (2, "src/a.rs"),
    ),
    "code_of_the_crate_in_an_integration_test": (
        MAIN,
        '#[path = "../../src/a.rs"]\nmod a;',
        {"src/a.rs": "", LIB: "mod a;"},
        None,
    ),
    "a_file_that_says_it_of_itself": ("src/a.rs", "//! It.\n#![cfg(test)]", {LIB: "mod a;"}, (2, "src/a.rs")),
    "tests_that_say_it_of_themselves": ("src/tests.rs", "#![cfg(test)]", {LIB: "mod tests;"}, None),
}


def failures_of_the_cases() -> list[str]:
    failures = []

    def expect(case: str, got: object, want: object) -> None:
        if got != want:
            failures.append(f"FAIL: check-test-modules {case}: want {want}, got {got}")

    for case, (name, text, others, want) in CASES.items():
        said = [] if want is None else [f"{name}:{want[0]}: only tests use {want[1]}"]
        expect(case, refused({name: text, **others}), said)
    said = "src/lib.rs:2: only tests have this module, and there is no src/a.rs or src/a/mod.rs"
    expect("a_file_that_is_not_there", refused({LIB: "#[cfg(test)]\nmod a;\nmod b;"}), [said])

    with tempfile.TemporaryDirectory() as folder:
        # The caller's git settings, ignore file and repository have no say in the case.
        ours = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
        ours |= {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1", "XDG_CONFIG_HOME": folder}
        tree = Path(folder, "tree")
        (tree / "é b").mkdir(parents=True)
        for name in ("tracked.rs", "deleted.rs", "é b/new.rs", "ignored.rs", "other.txt"):
            (tree / name).write_text("mod é;", encoding="utf-8")
        (tree / ".gitignore").write_text("ignored.rs\n", encoding="utf-8")
        subprocess.run(["git", "init", "-q", "--template="], cwd=tree, env=ours, check=True)
        subprocess.run(["git", "add", "tracked.rs", "deleted.rs"], cwd=tree, env=ours, check=True)
        (tree / "deleted.rs").unlink()
        read = {"tracked.rs": "mod é;", "é b/new.rs": "mod é;"}
        expect("the_files_that_are_read", sources_of(tree, ours), read)
    return failures


def main() -> None:
    if failures := failures_of_the_cases():
        sys.exit("\n".join(failures))
    sources = sources_of(ROOT)
    if not sources:
        sys.exit("FAIL: git lists no Rust file, so nothing was checked")
    if found := refused(sources):
        sys.exit(
            "FAIL: a file that only tests use counts as code in the coverage of its crate:\n"
            + "\n".join(found)
            + "\nPut it in a folder named tests, as a module of the tests that use it, or of the crate's own"
            + " src/tests.rs when several do (docs/testing.md, Coverage)."
        )
    print("Every file that only tests use has a place that no coverage counts.")


if __name__ == "__main__":
    main()
