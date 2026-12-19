#!/usr/bin/env python3
"""Refuse a source file with more than 700 lines of code.

A file that long holds more than one subject and is hard to review, and this code commands equipment.

    python3 scripts/check-file-size.py               check this repository (gate hygiene)
    python3 scripts/check-file-size.py --self-test   check the rules below against fixed cases
                                                     (gate hygiene)

Every line counts except blank lines, comments and documentation: a doc comment, a block comment that
begins its line, a Python docstring. Tests count like any other code. It reads what git tracks and new
files that git does not ignore, so a file fails before it is staged.

It reads Python with Python's own tokenizer and every other language line by line. There, a line of a
multi-line string that starts like a comment is not counted, and a block comment that begins after code
or never ends counts as code.
"""

from __future__ import annotations

import ast
import io
import os
import subprocess
import sys
import tempfile
import tokenize
from pathlib import Path

CAP = 700


def counted(text: str, line_comment: str | None, has_blocks: bool) -> int:
    """The lines of code, with `/* */` as a comment if the language has it."""
    lines = 0
    in_block = False
    # Not `splitlines`: it also splits at a form feed or a Unicode separator inside a comment.
    for line in text.split("\n"):
        rest = line.strip()
        while in_block or (has_blocks and rest.startswith("/*")):
            inside = rest if in_block else rest[2:]
            _, end, after = inside.partition("*/")
            in_block, rest = not end, after.strip()
            if in_block:
                break
        if rest and not (line_comment and rest.startswith(line_comment)):
            lines += 1
    # A block that never ends is no comment. Its first line must not hide the rest of the file.
    return counted(text, line_comment, has_blocks=False) if in_block else lines


def counted_python(text: str) -> int:
    """The lines that hold a part of a statement, without docstrings."""
    docstrings = []
    for node in ast.walk(ast.parse(text)):
        documented = (ast.Module, ast.ClassDef, ast.FunctionDef, ast.AsyncFunctionDef)
        if isinstance(node, documented) and ast.get_docstring(node, clean=False) is not None:
            at = node.body[0]
            docstrings.append(((at.lineno, at.col_offset), (at.end_lineno, at.end_col_offset)))
    layout = (tokenize.COMMENT, tokenize.NL, tokenize.NEWLINE, tokenize.INDENT, tokenize.DEDENT)
    code = set()
    for token in tokenize.generate_tokens(io.StringIO(text).readline):
        if token.type in layout or any(start <= token.start < end for start, end in docstrings):
            continue
        for offset, part in enumerate(token.string.split("\n")):
            if part.strip():
                code.add(token.start[0] + offset)
    return len(code)


def counted_slashes(text: str) -> int:
    return counted(text, "//", has_blocks=True)


SLASHES = (".rs", ".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs")
LANGUAGES = {
    ".css": lambda text: counted(text, None, has_blocks=True),
    ".py": counted_python,
    ".sh": lambda text: counted(text, "#", has_blocks=False),
    **dict.fromkeys(SLASHES, counted_slashes),
}


def failures_in(root: Path) -> list[str]:
    """What is wrong with the source files of the repository at `root`."""
    patterns = [f"*{suffix}" for suffix in LANGUAGES]
    listing = ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", *patterns]
    # Names are bytes: the locale must not decide which files are found.
    listed = subprocess.run(listing, cwd=root, check=True, stdout=subprocess.PIPE).stdout
    names = [os.fsdecode(name) for name in sorted(listed.split(b"\0")) if name]
    # A file that was deleted and not staged is still listed.
    names = [name for name in names if (root / name).is_file()]
    if not names:
        return ["FAIL: git lists no source file, so nothing was checked"]
    failures = []
    for name in names:
        suffix = "." + name.rpartition(".")[2]
        try:
            lines = LANGUAGES[suffix]((root / name).read_text(encoding="utf-8-sig"))
        except (SyntaxError, ValueError) as error:
            failures.append(f"FAIL: {name} cannot be read: {error}")
            continue
        if lines > CAP:
            failures.append(
                f"FAIL: {name} has {lines} lines of code, the most is {CAP}: split it by subject"
            )
    return failures


def self_test() -> None:
    full = "x();\n" * CAP
    python = "x()\n" * (CAP - 2)
    # What each case writes, and the file that must be refused, if any.
    cases: dict[str, tuple[dict[str, str], str | None]] = {
        "as_many_lines_as_allowed": ({"a.rs": full}, None),
        "one_line_more": ({"a.rs": full + "x();\n"}, "a.rs"),
        "a_last_line_without_a_newline": ({"a.rs": full + "x();"}, "a.rs"),
        "windows_line_ends": ({"a.rs": (full + "\n// a\nx();").replace("\n", "\r\n")}, "a.rs"),
        "one_long_file_among_short_ones": ({"a.rs": "x();", "b/c.ts": full + "x();"}, "b/c.ts"),
        "a_name_with_spaces_and_accents": ({"b c/é ü.rs": full + "x();"}, "b c/é ü.rs"),
        "a_name_that_is_only_a_suffix": ({"b/.rs": full + "x();"}, "b/.rs"),
        "tests_count": ({"tests/a.rs": full + "#[test]"}, "tests/a.rs"),
        "comments_docs_and_blank_lines": (
            {"a.rs": full + "\n   \n//! a\n/// b\n  // c\n/* d\n   e\n*/\n/** f */\n"},
            None,
        ),
        "a_separator_inside_a_comment": ({"a.rs": full + "// a\u2028b\fc\x85d\n"}, None),
        "code_before_a_comment": ({"a.rs": full + "x(); // why\n"}, "a.rs"),
        "code_after_a_block_comment": ({"a.ts": full + "/* a\n b */ x();\n"}, "a.ts"),
        "a_block_comment_that_never_ends": ({"a.ts": "/*\n" + full}, "a.ts"),
        "a_doc_block_in_typescript": ({"a.tsx": "/**\n * What it is.\n */\n" + full}, None),
        "css_has_no_line_comment": ({"a.css": full + "/* a */\n// b\n"}, "a.css"),
        "shell_comments": ({"a.sh": "#!/bin/sh\n# a\n" + full}, None),
        "python_docstrings_and_comments": (
            {
                "a.py": f'\ufeff"""a\n\nb\n"""\n# c\n'
                f'def f():\n    """d\f\u2028\n    e"""\n    x()\n{python}'
            },
            None,
        ),
        "a_docstring_of_a_class_or_coroutine": (
            {"a.py": f'class A:\n    """a""" """b\n    c"""\nasync def f():\n    """d"""\n{python}'},
            None,
        ),
        "python_text_that_is_no_docstring": (
            {"a.py": f'def f():\n    y = """e\n# f"""\n{python}'},
            "a.py",
        ),
        "code_after_a_python_docstring": ({"a.py": f'def f(): "a"; x()\n{python}x()\nx()\n'}, "a.py"),
        "a_file_that_git_ignores": ({".gitignore": "a.rs\n", "a.rs": full * 2, "b.rs": "x();"}, None),
        "other_files": ({"a.md": full * 2, "a.json": full * 2, "b.rs": "x();"}, None),
    }
    suffixes = ".css .py .sh .rs .ts .tsx .mts .cts .js .jsx .mjs .cjs".split()
    for suffix in suffixes:
        text = full.replace(";", "") + "x()\n"
        cases[f"a_long_file_{suffix}"] = ({f"a{suffix}": text}, f"a{suffix}")

    failures = []

    def expect(case: str, got: list[str], want: list[str]) -> None:
        if got != want:
            failures.append(f"FAIL: check-file-size {case}: want {want}, got {got}")

    def too_long(name: str) -> str:
        return f"FAIL: {name} has 701 lines of code, the most is 700: split it by subject"

    with tempfile.TemporaryDirectory() as folder:
        # The caller's git settings, ignore file and repository have no say in the cases.
        for name in [name for name in os.environ if name.startswith("GIT_")]:
            del os.environ[name]
        os.environ.update(
            GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1", XDG_CONFIG_HOME=folder
        )

        def git(tree: Path, *arguments: str) -> None:
            subprocess.run(["git", *arguments], cwd=tree, check=True)

        def tree_with(case: str, files: dict[str, str]) -> Path:
            tree = Path(folder, case)
            for path, text in files.items():
                file = tree / path
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_bytes(text.encode())
            tree.mkdir(exist_ok=True)
            git(tree, "init", "-q", "--template=")
            return tree

        for case, (files, refused) in cases.items():
            tree = tree_with(case, files)
            want = [] if refused is None else [too_long(refused)]
            expect(f"{case}, new", failures_in(tree), want)
            git(tree, "add", "--all")
            expect(f"{case}, tracked", failures_in(tree), want)

        tree = tree_with("tracked_and_ignored", {".gitignore": "*.rs\n", "a.rs": full + "x();"})
        git(tree, "add", "--force", "a.rs")
        expect("a_tracked_file_that_git_ignores", failures_in(tree), [too_long("a.rs")])

        tree = tree_with("deleted", {"a.rs": full + "x();", "b.rs": "x();"})
        git(tree, "add", "--all")
        (tree / "a.rs").unlink()
        expect("a_file_deleted_and_not_staged", failures_in(tree), [])

        nothing = ["FAIL: git lists no source file, so nothing was checked"]
        expect("a_tree_without_a_source_file", failures_in(tree_with("empty", {"a.md": "a"})), nothing)

        tree = tree_with("unreadable", {"b.py": "def\n", "c.rs": full + "x();"})
        (tree / "a.rs").write_bytes(b"\xff")
        got = [failure.partition(":")[2].split(" ")[1:4] for failure in failures_in(tree)]
        want = [["a.rs", "cannot", "be"], ["b.py", "cannot", "be"], ["c.rs", "has", "701"]]
        expect("a_file_that_cannot_be_read_is_named", got, want)

        # The whole program, started in another folder than the root of its repository.
        tree = tree_with("program", {"a.rs": full + "x();", "scripts/b.rs": "x();"})
        program = tree / "scripts" / "check-file-size.py"
        program.write_bytes(Path(__file__).read_bytes())
        command = [sys.executable, program]
        run = subprocess.run(command, cwd=program.parent, capture_output=True, text=True)
        expect("started_in_another_folder", [run.returncode, run.stderr], [1, too_long("a.rs") + "\n"])
    if failures:
        sys.exit("\n".join(failures))
    print("File size rules hold.")


def check() -> None:
    failures = failures_in(Path(__file__).resolve().parents[1])
    if failures:
        sys.exit("\n".join(failures))
    print(f"No source file has more than {CAP} lines of code.")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif not sys.argv[1:]:
        check()
    else:
        sys.exit("usage: python3 scripts/check-file-size.py [--self-test]")
