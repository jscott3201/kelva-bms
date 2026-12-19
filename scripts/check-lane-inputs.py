#!/usr/bin/env python3
"""Keep each CI lane's inputs inside the paths that turn the lane on.

scripts/ci-lanes.sh lets a change confined to prose (docs/, changelog.d/, root Markdown) skip the
Rust and web lanes. That is safe only while no crate and no web module reads a file from outside
its own directory: a crate that includes ../../README.md as its rustdoc would otherwise go
unchecked when that file changes. This check refuses such an include, and a module path that leaves
its crate, so the lane rules and the tree cannot drift apart silently.

Run with no argument it checks its own cases first, then the tree.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

RUST_INCLUDE = re.compile(r"\binclude(?:_str|_bytes)?!\s*\(")
# A module path in an attribute of its own or under cfg_attr. Inside an inline module rustc counts from
# a deeper folder than this check does, which can only make the check stricter.
RUST_MODULE_PATH = re.compile(
    r'#\s*\[\s*(?:cfg_attr\s*\([^\]]*?)?\bpath\s*=\s*(?:r#*)?"((?:[^"\\]|\\.)*)"'
)
STRING = re.compile(r'"((?:[^"\\]|\\.)*)"')
WEB_IMPORT = re.compile(
    r"""(?:\bfrom\s*|\bimport\s*\(\s*|\bimport\s+|\bnew\s+URL\s*\(\s*)['"](\.{1,2}/[^'"]*)['"]"""
)
WEB_SUFFIXES = {
    ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".cts", ".css", ".html", ".astro", ".mdx",
}


def macro_arguments(text: str, open_paren: int) -> str:
    """The text between the parenthesis at open_paren and its matching close."""
    depth = 0
    for index in range(open_paren, len(text)):
        if text[index] == "(":
            depth += 1
        elif text[index] == ")":
            depth -= 1
            if depth == 0:
                return text[open_paren + 1 : index]
    return text[open_paren + 1 :]


def inside(path: Path, root: Path) -> bool:
    return os.path.normpath(path).startswith(os.path.normpath(root) + os.sep)


def rust_findings(repo: Path) -> list[str]:
    found = []
    for crate in sorted([*repo.glob("crates/*/"), *repo.glob("bench/crates/*/")]):
        for source in sorted(crate.rglob("*.rs")):
            if "target" in source.relative_to(crate).parts:
                continue
            text = source.read_text(encoding="utf-8", errors="replace")
            for match in RUST_INCLUDE.finditer(text):
                args = macro_arguments(text, match.end() - 1)
                from_manifest = "CARGO_MANIFEST_DIR" in args
                for literal in STRING.findall(args):
                    if literal == "CARGO_MANIFEST_DIR" or ".." not in literal:
                        continue
                    base = crate if from_manifest else source.parent
                    target = Path(os.path.normpath(base / literal.lstrip("/")))
                    if not inside(target, crate):
                        line = text.count("\n", 0, match.start()) + 1
                        found.append(
                            f"{source.relative_to(repo)}:{line}: includes {literal!r}, "
                            f"outside {crate.relative_to(repo)}/"
                        )
            for match in RUST_MODULE_PATH.finditer(text):
                if not inside(source.parent / match.group(1), crate):
                    line = text.count("\n", 0, match.start()) + 1
                    found.append(
                        f"{source.relative_to(repo)}:{line}: takes a module from "
                        f"{match.group(1)!r}, outside {crate.relative_to(repo)}/"
                    )
    return found


# The web lane builds two Node trees, the web workspace and the user guide. Each may read the other,
# because a change to either turns the same lane on, but nothing outside them.
WEB_LANE = ("web", "guide")


def web_findings(repo: Path) -> list[str]:
    found = []
    roots = [repo / name for name in WEB_LANE]
    for tree in roots:
        if not tree.is_dir():
            continue
        for source in sorted(tree.rglob("*")):
            parts = source.relative_to(tree).parts
            if source.suffix not in WEB_SUFFIXES or not source.is_file():
                continue
            if parts[0] in {"node_modules", "dist", ".astro"}:
                continue
            text = source.read_text(encoding="utf-8", errors="replace")
            for match in WEB_IMPORT.finditer(text):
                target = Path(os.path.normpath(source.parent / match.group(1)))
                if not any(inside(target, root) for root in roots):
                    line = text.count("\n", 0, match.start()) + 1
                    found.append(
                        f"{source.relative_to(repo)}:{line}: imports {match.group(1)!r}, "
                        f"outside {' and '.join(name + '/' for name in WEB_LANE)}"
                    )
    return found


def self_test() -> list[str]:
    cases = {
        # path: (content, refused)
        "crates/a/src/lib.rs": ('#![doc = include_str!("../../../README.md")]\n', True),
        "crates/b/src/lib.rs": ('#![doc = include_str!("../README.md")]\n', False),
        "crates/c/src/lib.rs": (
            'const S: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/x.md"));\n',
            True,
        ),
        "crates/d/src/lib.rs": ('const B: &[u8] = include_bytes!("fixtures/frame.bin");\n', False),
        "crates/e/tests/flows/main.rs": ('include!("../../../../docs/x.rs");\n', True),
        "bench/crates/a/src/lib.rs": ('#![doc = include_str!("../../../../README.md")]\n', True),
        "bench/crates/b/tests/flows/main.rs": ('include!("../../src/points.rs");\n', False),
        "crates/f/src/lib.rs": (
            '#[path = "../../../bench/crates/a/src/points.rs"]\nmod points;\n',
            True,
        ),
        "crates/g/src/lib.rs": (
            '#[cfg_attr(any(unix, test), path = r"../../a/src/lib.rs")]\nmod a;\n',
            True,
        ),
        "crates/h/src/lib.rs": ('#[path = "/etc/points.rs"]\nmod points;\n', True),
        "crates/i/src/lib.rs": (
            '#[cfg(test)]\n#[path = "tests/input.rs"]\nmod input_tests;\n',
            False,
        ),
        "bench/crates/c/tests/flows/main.rs": ('#[path = "../support.rs"]\nmod support;\n', False),
        "bench/crates/d/src/lib.rs": ('#[path = "../../a/src/lib.rs"]\nmod a;\n', True),
        "web/src/a.ts": ("import notes from '../../docs/notes.md?raw';\n", True),
        "web/src/b.ts": ("import { x } from './x';\nimport y from '../vite.config';\n", False),
        "guide/src/a.ts": ("import notes from '../../docs/notes.md?raw';\n", True),
        "guide/src/content/docs/b.mdx": ("import Tag from '../../../../web/src/Tag.tsx';\n", False),
        "guide/astro.config.mjs": ("import design from '../docs/design/README.md';\n", True),
    }
    failures = []
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        for path, (content, _) in cases.items():
            file = root / path
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(content, encoding="utf-8")
        findings = rust_findings(root) + web_findings(root)
        for path, (_, refused) in cases.items():
            hit = any(f.startswith(path + ":") for f in findings)
            if hit != refused:
                want = "refused" if refused else "allowed"
                failures.append(f"FAIL: check-lane-inputs case {path}: want {want}")
    return failures


def main() -> int:
    failures = self_test()
    if failures:
        print("\n".join(failures), file=sys.stderr)
        return 1
    repo = Path(
        subprocess.run(
            ["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True, check=True
        ).stdout.strip()
    )
    findings = rust_findings(repo) + web_findings(repo)
    if findings:
        print("FAIL: a lane reads a file outside the paths that turn it on:", file=sys.stderr)
        print("\n".join(findings), file=sys.stderr)
        print(
            "Move the file under the crate, web/ or guide/, or add its path to scripts/ci-lanes.sh.",
            file=sys.stderr,
        )
        return 1
    print("Lane inputs stay inside their lanes.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
