#!/usr/bin/env python3
"""Refuse a source file with more than 700 lines of code.

A file that long holds more than one subject and is hard to review, and this code commands equipment.

    python3 scripts/check-file-size.py               check this tree (gate hygiene)
    python3 scripts/check-file-size.py --self-test   check the rules below against fixed cases
                                                     (gate hygiene)

Every line counts except blank lines, comments and documentation: a doc comment, a block comment that
begins its line, a Python docstring. Tests count like any other code. It reads what git tracks and new
files that git does not ignore, so a file fails before it is staged.

It works line by line and does not parse Rust, TypeScript or CSS. A line inside a text that looks like a
comment is not counted.
"""

from __future__ import annotations

import ast
import os
import subprocess
import sys
import tempfile
from pathlib import Path

CAP = 700


def counted(text: str, line_comment: str | None, has_blocks: bool) -> int:
    """The lines of code, with `/* */` as a comment if the language has it."""
    lines = 0
    in_block = False
    for line in text.splitlines():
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
    """The lines of code, without docstrings."""
    lines = text.splitlines()
    for node in ast.walk(ast.parse(text)):
        documented = (ast.Module, ast.ClassDef, ast.FunctionDef, ast.AsyncFunctionDef)
        if isinstance(node, documented) and ast.get_docstring(node, clean=False) is not None:
            docstring = node.body[0]
            for at in range(docstring.lineno - 1, docstring.end_lineno):
                lines[at] = ""
    return counted("\n".join(lines), "#", has_blocks=False)


def counted_slashes(text: str) -> int:
    return counted(text, "//", has_blocks=True)


LANGUAGES = {
    ".css": lambda text: counted(text, None, has_blocks=True),
    ".py": counted_python,
    ".sh": lambda text: counted(text, "#", has_blocks=False),
    **dict.fromkeys((".rs", ".ts", ".tsx", ".mts", ".js", ".jsx", ".mjs"), counted_slashes),
}


def check() -> None:
    patterns = [f"*{suffix}" for suffix in LANGUAGES]
    listing = ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", *patterns]
    names = subprocess.run(listing, check=True, capture_output=True, text=True).stdout.split("\0")
    # A file that was deleted and not staged is still listed.
    files = [Path(name) for name in sorted(set(names)) if name and Path(name).is_file()]
    if not files:
        sys.exit("FAIL: git lists no source file, so nothing was checked")
    failures = []
    for file in files:
        lines = LANGUAGES[file.suffix](file.read_text(encoding="utf-8"))
        if lines > CAP:
            failures.append(f"FAIL: {file} has {lines} lines of code, the most is {CAP}")
    if failures:
        sys.exit("\n".join([*failures, "Split each file by subject, and its tests with it."]))
    print(f"No source file has more than {CAP} lines of code.")


def self_test() -> None:
    full = "x();\n" * CAP
    python = "x()\n" * (CAP - 2)
    too_long = "FAIL: {} has 701 lines of code, the most is 700"
    # What each case writes, and the file that must be refused, if any.
    cases: dict[str, tuple[dict[str, str], str | None]] = {
        "as_many_lines_as_allowed": ({"a.rs": full}, None),
        "one_line_more": ({"a.rs": full + "x();\n"}, "a.rs"),
        "a_last_line_without_a_newline": ({"a.rs": full + "x();"}, "a.rs"),
        "one_long_file_among_short_ones": ({"a.rs": "x();", "b/c.ts": full + "x();"}, "b/c.ts"),
        "tests_count": ({"tests/a.rs": full + "#[test]"}, "tests/a.rs"),
        "comments_docs_and_blank_lines": (
            {"a.rs": full + "\n   \n//! a\n/// b\n  // c\n/* d\n   e\n*/\n/** f */\n"},
            None,
        ),
        "code_before_a_comment": ({"a.rs": full + "x(); // why\n"}, "a.rs"),
        "code_after_a_block_comment": ({"a.ts": full + "/* a\n b */ x();\n"}, "a.ts"),
        "a_block_comment_that_never_ends": ({"a.ts": "/*\n" + full}, "a.ts"),
        "a_doc_block_in_typescript": ({"a.tsx": "/**\n * What it is.\n */\n" + full}, None),
        "css_has_no_line_comment": ({"a.css": full + "/* a */\n// b\n"}, "a.css"),
        "shell_comments": ({"a.sh": "#!/bin/sh\n# a\n" + full}, None),
        "a_long_shell_script": ({"a.sh": "# a\n" + full + "x\n"}, "a.sh"),
        "python_docstrings_and_comments": (
            {"a.py": f'"""a\n\nb\n"""\n# c\ndef f():\n    """d\n    e"""\n    x()\n{python}'},
            None,
        ),
        "python_text_that_is_no_docstring": (
            {"a.py": f'def f():\n    """d"""\n    y = """e\nf"""\n{python}'},
            "a.py",
        ),
        "a_file_that_git_ignores": ({".gitignore": "a.rs\n", "a.rs": full * 2, "b.rs": "x();"}, None),
        "other_files": ({"a.md": full * 2, "a.json": full * 2, "b.rs": "x();"}, None),
    }
    failures = []
    for name, (files, refused) in cases.items():
        with tempfile.TemporaryDirectory() as folder:
            tree = Path(folder)
            subprocess.run(["git", "init", "-q", folder], check=True)
            for path, text in files.items():
                file = tree / path
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text(text, encoding="utf-8")
            script = [sys.executable, os.path.abspath(__file__)]
            run = subprocess.run(script, cwd=tree, capture_output=True, text=True)
        first = run.stderr.splitlines()[:1]
        passed = run.returncode == 0 if refused is None else first == [too_long.format(refused)]
        if not passed:
            want = "accepted" if refused is None else f"{refused} refused"
            failures.append(
                f"FAIL: check-file-size {name}: want {want}, got status {run.returncode}: "
                f"{run.stdout}{run.stderr}"
            )
    with tempfile.TemporaryDirectory() as folder:
        subprocess.run(["git", "init", "-q", folder], check=True)
        script = [sys.executable, os.path.abspath(__file__)]
        if subprocess.run(script, cwd=folder, capture_output=True).returncode == 0:
            failures.append("FAIL: check-file-size accepts a tree without a source file")
    if failures:
        sys.exit("\n".join(failures))
    print("File size rules hold.")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif not sys.argv[1:]:
        check()
    else:
        sys.exit("usage: python3 scripts/check-file-size.py [--self-test]")
