#!/usr/bin/env python3
"""Refuse a file that only tests use when it has none of the places that this repository takes for tests.

    python3 scripts/check-test-modules.py    check its own cases, then this repository (gate hygiene)

Those places are a folder named tests and the name tests.rs, and the coverage tool leaves both out. In most
others such a file counts, and the numbers of its crate are not those of its own code (docs/testing.md,
"Coverage"). So this looks at each `mod name;` that only tests have, and at the file that it means:

- one under a cfg that nothing but a test turns on: cfg(test), cfg(all(test, unix));
- one inside a module, or in a file, that only tests have. The file of a module inside `mod tests` lies in
  tests/ by itself, so this finds a #[path] that leads out of there;
- one that a cfg_attr with a path gives another file in a test, or in every build but a test;
- a file that says #![cfg(test)] of itself.

A file that a build has too passes, and a bench or an example is no build. What a feature can turn on passes
as well, cfg(any(test, feature = "x")), and it counts: four files of kelva-base do, three under
simulated-clock and one under fault-injection. A `mod` line of the tests whose file is not found is refused,
because nobody could say where it counts. It reads what git tracks and new files that git does not ignore.

It does not see:

- a file that an include! takes in, and what a macro writes, a cfg_select! too;
- a cfg inside a cfg_attr, and two cfgs that only together leave nothing but tests: each is taken for itself,
  and every condition but `test`, `true` and `false` as one that can be on or off;
- a file with nothing in it but items that are each under a cfg(test);
- a #[path] on a `mod name { ... }`, which moves the files of the modules in it;
- the reverse, code of the crate in a folder named tests, which no coverage counts.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
import tempfile
from collections.abc import Iterator
from pathlib import Path, PurePosixPath

from rust_text import blanked

ROOT = Path(__file__).resolve().parent.parent
# The beginning of an attribute, a module, or the end of whatever an attribute stands on.
TOKEN = re.compile(r"#\s*(!?)\s*\[|\bmod\s+(?:r#)?(\w+)\s*([;{])|[{};]")
CFG = re.compile(r"\s*cfg\s*\((.*)\)\s*", re.DOTALL)
# A path, with the condition of the cfg_attr that it is in. Its file stands behind, and only in the text itself.
PATH = re.compile(r"\s*(?:cfg_attr\s*\((.*),\s*)?path\s*=", re.DOTALL)
STRING = re.compile(r'\s*r?#*"([^"]*)"')


def values(words: list[str], test: bool) -> set[bool]:
    """What the condition at the front of `words` can be, with `test` as given. Takes it off."""
    word = words.pop(0)
    if words[:1] != ["("]:
        return {"test": {test}, "true": {True}, "false": {False}}.get(word, {True, False})
    words.pop(0)
    parts = []
    while words[0] != ")":
        parts.append(values(words, test))
    words.pop(0)
    if word == "not":
        return {not value for value in parts[0]}
    if word in ("all", "any"):
        # One part decides, false for all and true for any, or every part is the other.
        for_all, for_one = (True, False) if word == "all" else (False, True)
        can = {for_all} if all(for_all in part for part in parts) else set()
        return can | {for_one} if any(for_one in part for part in parts) else can
    return {True, False}


def only_in_tests(condition: str) -> bool:
    """Whether nothing but a test turns the condition on that the text begins with."""
    words = re.findall(r"\w+|[()]", condition)
    return True in values(words[:], test=True) and True not in values(words, test=False)


def end_of_attribute(code: str, at: int) -> int:
    depth = 1
    while depth and at < len(code):
        depth += {"[": 1, "]": -1}.get(code[at], 0)
        at += 1
    return at - 1


def is_for_tests(name: str) -> bool:
    """Whether the file has one of the two places."""
    *folders, file = PurePosixPath(name).parts
    return "tests" in folders or file == "tests.rs"


def files_of(name: str, opened: tuple[str, ...], module: str, path: str | None) -> list[str]:
    """Where the file of a module can be, inside the modules `opened` of the file `name`: the first that is there."""
    folder, stem = PurePosixPath(name).parent, PurePosixPath(name).stem
    # A module of lib.rs lies beside it, one of rule.rs in rule/. The root of a binary, src/bin/tool.rs, looks
    # like rule.rs and has its modules beside it, and so has a file that a #[path] names.
    homes = [folder] if stem in ("lib", "main", "mod") or (path and not opened) else [folder / stem, folder]
    ends = [path] if path else [f"{module}.rs", f"{module}/mod.rs"]
    return [os.path.normpath(home.joinpath(*opened, end)) for home in homes for end in ends]


def modules(name: str, text: str) -> Iterator[tuple[int, bool, list[list[str]]]]:
    """Each `mod name;` of a file: its line, whether only tests have it so, and where each of its files can be.

    It has more than one file when a cfg_attr has a path, and comes twice when only some of them are for tests.
    A file that says #![cfg(test)] comes as such a line that means the file itself.
    """
    code = blanked(text)
    # The blocks around the place, the file first: the modules that are open, and whether only tests have it.
    around: list[tuple[tuple[str, ...], bool]] = [((), is_for_tests(name))]
    # What the attributes say of the next item: the path, and each other one with its condition.
    for_tests, own, others, at = False, None, [], 0
    while token := TOKEN.search(code, at):
        at = token.end()
        line = code.count("\n", 0, token.start()) + 1
        opened, inherited = around[-1]
        if token[1] is not None:
            end = end_of_attribute(code, at)
            cfg, path = CFG.fullmatch(code[at:end]), PATH.match(code[at:end])
            if cfg and only_in_tests(cfg[1]):
                if token[1]:
                    around[-1] = (opened, True)
                    if len(around) == 1:
                        yield line, True, [[name]]
                else:
                    for_tests = True
            elif path and (file := STRING.match(text, at + path.end())):
                if path[1] is None:
                    own = file[1]
                else:
                    others.append((file[1], path[1]))
            at = end
            continue
        only = inherited or for_tests
        if token[3] == ";":
            found = [(path, only or only_in_tests(condition)) for path, condition in others]
            # Its own file is for tests alone too when every build but a test has another.
            found.append((own, only or any(only_in_tests(f"not({condition})") for _, condition in others)))
            for in_tests in (True, False):
                files = [files_of(name, opened, token[2], path) for path, those in found if those == in_tests]
                if files:
                    yield line, in_tests, files
        elif token[0].endswith("{"):
            around.append((opened + ((token[2],) if token[2] else ()), only))
        elif token[0] == "}" and len(around) > 1:
            around.pop()
        for_tests, own, others = False, None, []


def refused(sources: dict[str, str]) -> tuple[list[str], list[str]]:
    """The modules of these source files, by name, that have another place, and those that have no file."""
    in_tests, in_a_build = [], set()
    for name, text in sources.items():
        # What a bench or an example takes in is not the crate's own for that.
        is_a_build = not {"benches", "examples"} & set(PurePosixPath(name).parts[:-1])
        for line, only, places in modules(name, text):
            files = [next((file for file in place if file in sources), None) for place in places]
            if only:
                in_tests.append((name, line, [file for file in files if file], places))
            elif is_a_build:
                in_a_build.update(files)
    misplaced, not_found = [], []
    for name, line, files, places in in_tests:
        if not files:
            looked = " or ".join(file for place in places for file in place)
            not_found.append(f"{name}:{line}: only tests have this module, and there is no {looked}")
        for file in files:
            if not is_for_tests(file) and (file == name or file not in in_a_build):
                misplaced.append(f"{name}:{line}: only tests use {file}")
    return misplaced, not_found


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
    "tests_or_never": (LIB, "#[cfg(any(test, false, not(true)))]\nmod a;", {"src/a.rs": ""}, (2, "src/a.rs")),
    "every_build_but_a_test": (LIB, "#[cfg(not(test))]\nmod a;", {"src/a.rs": ""}, None),
    "nothing_at_all": (LIB, "#[cfg(any())]\nmod a;", {"src/a.rs": ""}, None),
    "what_a_build_can_turn_on": (LIB, '#[cfg(any(test, feature = "x"))]\nmod a;', {"src/a.rs": ""}, None),
    "one_of_many_things": (
        LIB,
        f"#[cfg(any({', '.join(f'x{number}' for number in range(40))}, test))]\nmod a;",
        {"src/a.rs": ""},
        None,
    ),
    "a_word_for_the_documentation": (LIB, "#[doc(cfg(test))]\nmod a;", {"src/a.rs": ""}, None),
    "a_feature_with_the_name_of_tests": (LIB, '#[cfg(feature = "test")]\nmod a;', {"src/a.rs": ""}, None),
    "a_condition_with_brackets_of_its_own": (LIB, "#[cfg(version(test))]\nmod a;", {"src/a.rs": ""}, None),
    "text_about_it": (
        LIB,
        '// #[cfg(test)]\n/* /* */ #[cfg(test)] */\n#[doc = "#[cfg(test)]"]\n#[doc = r"#[cfg(test)]"]\nmod a;',
        {"src/a.rs": ""},
        None,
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
    "a_path_counts_from_the_folder_of_the_file": (
        RULE,
        '#[cfg(test)]\n#[path = "b/c.rs"]\nmod a;',
        {"src/b/c.rs": "", "src/rule/b/c.rs": ""},
        (3, "src/b/c.rs"),
    ),
    "a_path_with_a_comment_in_it": (
        LIB,
        '#[cfg(test)]\n#[path /* */ = "b.rs"]\nmod a;',
        {"src/b.rs": ""},
        (3, "src/b.rs"),
    ),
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
    "another_path_in_a_test": (
        LIB,
        '#[cfg_attr(test, allow(x), path = "b.rs")]\nmod a;',
        {"src/a.rs": "", "src/b.rs": ""},
        (2, "src/b.rs"),
    ),
    "another_path_in_every_build_but_a_test": (
        LIB,
        '#[cfg_attr(not(test), path = "b.rs")]\nmod a;',
        {"src/a.rs": "", "src/b.rs": ""},
        (2, "src/a.rs"),
    ),
    "a_path_for_a_test_and_one_for_a_build": (
        LIB,
        '#[cfg_attr(test, path = "b.rs")]\n#[cfg_attr(not(test), path = "c.rs")]\nmod a;',
        {"src/b.rs": "", "src/c.rs": ""},
        (3, "src/b.rs"),
    ),
    "another_path_on_the_module_before": (
        LIB,
        '#[cfg_attr(not(test), path = "c.rs")]\nmod tests;\nmod a;',
        {"src/tests.rs": "", "src/c.rs": "", "src/a.rs": ""},
        None,
    ),
    "a_path_into_tests_on_one_system": (
        LIB,
        '#[cfg(test)]\n#[cfg_attr(unix, path = "tests/unix.rs")]\nmod a;',
        {"src/tests/unix.rs": ""},
        None,
    ),
    "a_second_file_of_one_line": (
        LIB,
        '#[cfg(test)]\n#[cfg_attr(unix, path = "tests/u.rs")]\n#[cfg_attr(not(unix), path = "w.rs")]\nmod a;',
        {"src/tests/u.rs": "", "src/w.rs": ""},
        (4, "src/w.rs"),
    ),
    "code_that_a_line_has_beside_a_fake": (
        MAIN,
        '#[path = "../../src/a.rs"]\nmod a;',
        {"src/a.rs": "", "src/tests/fake.rs": "", LIB: '#[cfg_attr(test, path = "tests/fake.rs")]\nmod a;'},
        None,
    ),
    "a_path_for_a_build_before_one_for_a_test": (
        LIB,
        '#[cfg_attr(not(test), path = "c.rs")]\n#[cfg_attr(test, path = "tests/b.rs")]\nmod a;',
        {"src/a.rs": "", "src/c.rs": "", "src/tests/b.rs": ""},
        (3, "src/a.rs"),
    ),
    "an_attribute_without_a_path_in_a_test": (LIB, "#[cfg_attr(test, allow(x))]\nmod a;", {"src/a.rs": ""}, None),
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
    "code_that_the_crate_has_on_one_system": (
        MAIN,
        '#[path = "../../src/b.rs"]\nmod a;',
        {"src/a.rs": "", "src/b.rs": "", LIB: '#[cfg_attr(unix, path = "b.rs")]\nmod a;'},
        None,
    ),
    "tests_that_a_bench_has_too": (
        LIB,
        "#[cfg(test)]\nmod a;",
        {"src/a.rs": "", "benches/scan.rs": '#[path = "../src/a.rs"]\nmod a;'},
        (2, "src/a.rs"),
    ),
    "tests_that_an_example_has_too": (
        LIB,
        "#[cfg(test)]\nmod a;",
        {"src/a.rs": "", "examples/demo.rs": '#[path = "../src/a.rs"]\nmod a;'},
        (2, "src/a.rs"),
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
        expect(case, refused({name: text, **others}), (said, []))
    said = "src/lib.rs:2: only tests have this module, and there is no src/a.rs or src/a/mod.rs"
    expect("a_file_that_is_not_there", refused({LIB: "#[cfg(test)]\nmod a;\nmod b;"}), ([], [said]))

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
    misplaced, not_found = refused(sources)
    if misplaced:
        print(
            "FAIL: a file that only tests use has none of the places that this repository takes for tests:\n"
            + "\n".join(misplaced)
            + "\nPut it in a folder named tests, as a module of the tests that use it, or of the crate's own"
            + " src/tests.rs when several do (docs/testing.md, Coverage).",
            file=sys.stderr,
        )
    if not_found:
        print(
            "FAIL: this check finds no file for a module that only tests have:\n"
            + "\n".join(not_found)
            + "\nDeclare it in a way that the check can follow. Its header names what it does not see.",
            file=sys.stderr,
        )
    if misplaced or not_found:
        sys.exit(1)
    print("Every file that only tests can have has a place that no coverage counts.")


if __name__ == "__main__":
    main()
