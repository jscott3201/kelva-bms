#!/usr/bin/env python3
"""Keep each CI lane's inputs inside the paths that turn the lane on.

scripts/ci-lanes.sh lets a change confined to prose (docs/, changelog.d/, root Markdown) skip the
Rust and web lanes. That is safe only while no crate and no web module reads a file that such a
change touches: a crate that includes ../../README.md as its rustdoc would otherwise go unchecked
when that file changes. So that the lane rules and the tree cannot drift apart silently, this check
refuses:

- An include or a module path that leaves its crate.
- An import in web/ or guide/, or a new URL("../x", ...) there, of a file outside both, unless
  ci-lanes.sh says that a change to that file turns the web lane on.
- A string in a crate that climbs ("../../docs/x.md") to a path whose change skips the Rust lane.
  That is how a test or a build script names a file it reads when it runs. The path counts from the
  crate's folder, which is CARGO_MANIFEST_DIR and the folder a test runs in, and ci-lanes.sh itself
  says whether it turns the lane on. A doc comment counts too, because its examples run as tests.
- A symbolic link in a crate to such a path.

It does not see these reads of a crate, so a reviewer looks for them:

- a path put together from pieces, such as join("..").join(".."), parent() or ancestors(), and one
  joined to another folder than the crate's;
- a path from a variable, and one inside a longer text, such as a command line;
- a file read by a program that the test starts;
- a string that follows a block comment with another one inside it;
- an include with other brackets than round ones, include_str!["../x.md"];
- anything a source file in a folder named target reads.

Nor does it look for files that web/ and guide/ read when they run, or reach through a link.

Run with no argument it checks its own cases first, then the tree.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
import tempfile
from collections.abc import Iterator
from pathlib import Path

LANES = Path(__file__).resolve().with_name("ci-lanes.sh")
ADVICE = """\
Move the file under the crate, web/ or guide/, or give its path a rule and a self-test case in
scripts/ci-lanes.sh. A string that names no file to read, such as a path that a test wants refused,
can climb out of the repository instead ("../../../x" in crates/): no change here touches that."""

RUST_INCLUDE = re.compile(r"\binclude(?:_str|_bytes)?!\s*\(")
# A module path in an attribute of its own or under cfg_attr. Inside an inline module rustc counts from
# a deeper folder than this check does, which can only make the check stricter.
RUST_MODULE_PATH = re.compile(
    r'#\s*\[\s*(?:cfg_attr\s*\([^\]]*?)?\bpath\s*=\s*(?:r#*)?"((?:[^"\\]|\\.)*)"'
)
STRING = re.compile(r'"((?:[^"\\]|\\.)*)"')
# Whatever can hold a quote in Rust source, so that each string is read from its own first quote: a
# comment, a character, the string of an include or a module path (the checks above count those from
# the source file), a raw string and a plain one. A byte string is one of the last two. The empty
# comment /**/ is no doc comment.
RUST_PIECE = re.compile(
    r"(?P<doc>//[/!][^\n]*|/\*[*!](?!/).*?\*/)|//[^\n]*|/\*.*?\*/"
    r"|'(?:[^'\\]|\\.[^']*)'"
    rf"|{RUST_MODULE_PATH.pattern}"
    rf"|{RUST_INCLUDE.pattern}\s*(?:concat!\s*\(\s*)?"
    r'(?:env!\s*\(\s*"CARGO_MANIFEST_DIR"\s*\)\s*,\s*)?(?:r#*)?"[^"]*"'
    r'|\b[bc]?r(?P<hashes>#*)"(?P<raw>.*?)"(?P=hashes)'
    r'|"(?P<plain>(?:[^"\\]|\\.)*)"',
    re.DOTALL,
)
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


class NoLaneAnswer(SystemExit):
    """The lane script failed, or did not say whether a path turns the lane on.

    Nobody catches it but the self-test: it ends the check with its message and exit code 1.
    """


def turns_lane_on(lane: str, path: str, lanes: Path) -> bool:
    """What the lane script says of a change to this one path, counted from the repository's root."""
    run = subprocess.run(
        ["bash", str(lanes), "--paths"], input=path + "\n", capture_output=True, encoding="utf-8"
    )
    answer = [line for line in run.stdout.splitlines() if line.startswith(f"{lane}=")]
    if run.returncode != 0 or answer not in ([f"{lane}=true"], [f"{lane}=false"]):
        raise NoLaneAnswer(
            f"FAIL: {lanes.name} --paths does not say whether {path} turns the {lane} lane on: "
            f"exit code {run.returncode}, output {run.stdout + run.stderr!r}"
        )
    return answer == [f"{lane}=true"]


def rust_strings(text: str) -> Iterator[tuple[int, str]]:
    """Each string of a Rust source that no include or module path takes, and where it begins."""
    for piece in RUST_PIECE.finditer(text):
        if piece["doc"]:
            # Line by line: a lone quote in the prose hides no more than the rest of its own line.
            for line in re.finditer(r".+", piece["doc"]):
                for match in STRING.finditer(line.group()):
                    yield piece.start() + line.start() + match.start(), match.group(1)
        elif literal := piece["raw"] or piece["plain"]:
            yield piece.start(), literal


def skipped_input(target: Path, folder: bool, repo: Path, lanes: Path, lane: str = "rust") -> str | None:
    """What target is, if a change there skips the lane. No change here alters a path outside."""
    if target == repo:
        return "the repository's own root, which hides what is read there: name the file or its folder"
    if not inside(target, repo):
        return None
    name = target.relative_to(repo).as_posix()
    # The lane rules name files, so a folder is asked about with a file in it.
    if turns_lane_on(lane, f"{name}/x" if folder or os.path.isdir(target) else name, lanes):
        return None
    return f"{name}, and a change there skips the {lane.capitalize()} lane"


def run_time_findings(repo: Path, crate: Path, source: Path, text: str, lanes: Path) -> list[str]:
    found = []
    for start, literal in rust_strings(text):
        # A string goes on over a line's end without the indentation. What stands for the crate's
        # folder goes: the variable, or the placeholder of format!. In concat! only the "/" is left.
        path = re.sub(r"\\?\n\s*", "", literal)
        path = re.sub(r"^(?:\$\{?CARGO_MANIFEST_DIR\}?|\{[^{}]*\})?/*", "", path)
        if ".." not in path.split("/"):
            continue
        # A pattern or a placeholder after the last ".." can be any name in the folder before it.
        named = re.sub(r"/(?!.*/\.\.(?:/|$))[^/]*[*?\[{].*", "", path)
        target = Path(os.path.normpath(crate / named))
        if reached := skipped_input(target, named != path, repo, lanes):
            line = text.count("\n", 0, start) + 1
            found.append(f"{source.relative_to(repo)}:{line}: names {literal!r}, which reaches {reached}")
    return found


def link_findings(repo: Path, crate: Path, lanes: Path) -> list[str]:
    found = []
    for link in sorted(path for path in crate.rglob("*") if path.is_symlink()):
        target = Path(os.path.normpath(link.parent / os.readlink(link)))
        if reached := skipped_input(target, False, repo, lanes):
            found.append(f"{link.relative_to(repo)}: links to {reached}")
    return found


def rust_findings(repo: Path, lanes: Path) -> list[str]:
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
            found += run_time_findings(repo, crate, source, text, lanes)
        found += link_findings(repo, crate, lanes)
    return found


# The web lane builds two Node trees, the web workspace and the user guide. Each may read the other,
# because a change to either turns the same lane on, and outside them only what turns it on too.
WEB_LANE = ("web", "guide")


def web_findings(repo: Path, lanes: Path) -> list[str]:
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
                # Vite takes a query or a fragment after the name of the file. No lane rule knows them, and
                # a name that no rule knows turns every lane on.
                named = re.split(r"[?#]", match.group(1))[0]
                target = Path(os.path.normpath(source.parent / named))
                if any(inside(target, root) for root in roots):
                    continue
                outside = target != repo and not inside(target, repo)
                if outside or skipped_input(target, named.endswith("/"), repo, lanes, "web"):
                    line = text.count("\n", 0, match.start()) + 1
                    found.append(
                        f"{source.relative_to(repo)}:{line}: imports {match.group(1)!r}, "
                        f"outside {' and '.join(name + '/' for name in WEB_LANE)}"
                    )
    return found


def self_test() -> list[str]:
    gates = "../../docs/design/fault-gates.json"
    long_name = "n" * 300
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
        "guide/scripts/document.mjs": (
            "new URL('../../crates/kelva-api/openapi.json', import.meta.url);\n",
            False,
        ),
        "guide/scripts/source.mjs": (
            "new URL('../../crates/kelva-api/src/openapi.rs', import.meta.url);\n",
            True,
        ),
        "guide/scripts/query.mjs": ("import text from '../../README.md?raw';\n", True),
        "guide/scripts/query_allowed.mjs": (
            "import text from '../../crates/kelva-api/openapi.json?raw';\n",
            False,
        ),
        "guide/scripts/fragment.mjs": ("import text from '../../README.md#top';\n", True),
        "guide/scripts/folder.mjs": ("import text from '../../docs';\n", True),
        "guide/scripts/folder_with_slash.mjs": ("new URL('../../docs/', import.meta.url);\n", True),
        "guide/scripts/absent_folder.mjs": ("new URL('../../changelog.d/', import.meta.url);\n", True),
        "guide/scripts/crate.mjs": ("new URL('../../crates/a/', import.meta.url);\n", True),
        "guide/scripts/repository.mjs": ("new URL('../../', import.meta.url);\n", True),
        "guide/scripts/web_folder.mjs": ("new URL('../../web', import.meta.url);\n", False),
        "guide/scripts/outside.mjs": ("new URL('../../../openapi.json', import.meta.url);\n", True),
        # Strings that climb in the crates today: files whose lane is on, and texts that are no file.
        "crates/kelva-node/tests/configuration/guide.rs": (
            'const PAGE: &str = "../../guide/src/content/docs/configure/write-the-configuration-file.md";\n',
            False,
        ),
        "crates/kelva-node/tests/configuration/simulated.rs": (
            'const FILE: &str = "../../bench/crates/kelva-bench-device/node.toml";\n',
            False,
        ),
        "crates/kelva-node/tests/end_to_end/failure_outlasts_delay.rs": (
            'const FILE: &str = "../../bench/crates/kelva-bench-device/node.toml";\n',
            False,
        ),
        "crates/kelva-node/tests/configuration/refused_fields.rs": (
            '["../node.db", "/var/lib/kelva/.."]\n',
            False,
        ),
        "crates/kelva-node/tests/end_to_end/as_root.rs": ('temporary.join("..")\n', False),
        "crates/kelva-node/tests/node_user/mod.rs": ('matches!(name, b"." | b"..")\n', False),
        "crates/kelva-api/src/tests/document.rs": ('"/api/v0/points/../points".to_owned()\n', False),
        "crates/kelva-api/src/tests/guide/page.rs": (
            'const FOLDER: &str = "../../guide/src/content/docs/api";\n',
            False,
        ),
        # Files that a change of prose touches, read when a test or a build script runs.
        "crates/j/tests/gates.rs": (f'fs::read("{gates}")\n', True),
        "crates/j/src/gates.rs": (f'Path::new(env!("CARGO_MANIFEST_DIR")).join("{gates}")\n', True),
        "crates/j/build.rs": (f'fn main() {{\n    fs::read("{gates}");\n}}\n', True),
        "crates/j/tests/root_markdown.rs": ('fs::read("../../README.md")\n', True),
        "crates/j/tests/fragment.rs": ('fs::read("../../changelog.d/AIO-1-x.md")\n', True),
        "crates/j/tests/agent_kit.rs": ('fs::read("../../.claude/rules/node.md")\n', True),
        "crates/j/tests/folder.rs": ('fs::read_dir("../../docs")\n', True),
        "crates/j/tests/repository.rs": ('Path::new("../..").join(name)\n', True),
        "crates/j/tests/outside.rs": ('fs::read("../../../docs/x.md")\n', False),
        "crates/j/tests/concat.rs": (
            'fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/x.md"))\n',
            True,
        ),
        "crates/j/tests/format.rs": (
            'fs::read(format!("{}/../../docs/x.md", env!("CARGO_MANIFEST_DIR")))\n',
            True,
        ),
        "bench/crates/j/tests/concat.rs": (
            'fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../docs/x.md"))\n',
            True,
        ),
        "crates/j/src/embedded.rs": ('include_dir!("$CARGO_MANIFEST_DIR/../../docs")\n', True),
        "crates/j/src/embedded_folder.rs": (
            '#[folder = "${CARGO_MANIFEST_DIR}/../../docs"]\nstruct Notes;\n',
            True,
        ),
        "crates/j/tests/pattern.rs": ('glob("../../**/*.md")\n', True),
        "crates/j/tests/one_letter.rs": ('glob("../../README.m?")\n', True),
        "crates/j/tests/some_letters.rs": ('glob("../../README.[am]d")\n', True),
        "crates/j/tests/placeholder.rs": ('format!("../../{name}")\n', True),
        "crates/j/tests/pattern_in_absent_folder.rs": ('glob("../../changelog.d/*.md")\n', True),
        "crates/j/tests/pattern_in_lane.rs": ('glob("../../guide/src/content/docs/api/*.md")\n', False),
        "crates/j/tests/climb_after_pattern.rs": ('format!("tests/{name}/../../../../docs/x.md")\n', True),
        "crates/j/tests/long_name.rs": (f'fs::read("../../docs/{long_name}")\n', True),
        # How Rust writes a string, and what only looks like one.
        "crates/k/tests/raw.rs": ('fs::read(r#"../../docs/x.md"#)\n', True),
        "crates/k/tests/raw_quote.rs": ('(r#"a " b"#, "../../docs/x.md")\n', True),
        "crates/k/tests/bytes.rs": ('open(b"../../docs/x.md")\n', True),
        "crates/k/tests/character.rs": ("(b'\"', '\\'', \"../../docs/x.md\")\n", True),
        "crates/k/tests/escaped_quote.rs": ('("a \\" b", "../../docs/x.md")\n', True),
        "crates/k/tests/escaped_character.rs": ("('\\\"', \"../../docs/x.md\")\n", True),
        "crates/k/tests/raw_bytes.rs": ('(br"\\", "../../docs/x.md")\n', True),
        "crates/k/tests/two_lines.rs": ('fs::read("../..\\\n    /docs/x.md")\n', True),
        "crates/k/tests/after_comments.rs": (
            '// 5" wide\n/* 5" high */\nfs::read("../../docs/x.md")\n',
            True,
        ),
        "crates/k/tests/comment.rs": ('// Not "../../docs/x.md".\n', False),
        "crates/k/tests/empty_comment.rs": ("/**/ ('\"', \"../../docs/x.md\") /* */\n", True),
        "crates/k/src/example.rs": ('/// let page = fs::read("../../docs/x.md")?;\n', True),
        "crates/k/src/block_example.rs": ('/** 5" wide\nfs::read("../../docs/x.md")?; */\n', True),
        "crates/k/src/inner_block_example.rs": ('/*! fs::read("../../docs/x.md")?; */\n', True),
        # The other checks count these from the source file, and find them inside the crate.
        "crates/k/tests/a/b/include.rs": ('include_str!(r"../../docs/x.md")\n', False),
        "crates/k/tests/a/b/module.rs": ('#[path = "../../docs/x.rs"]\nmod x;\n', False),
    }
    links = {
        # path: (target, refused)
        "crates/l/notes.md": ("../../docs/x.md", True),
        "crates/l/tests/notes": ("../../../docs", True),
        "crates/l/tests/pages": ("../../../guide/src/content/docs/api", False),
    }
    failures = []
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        for path, (content, _) in cases.items():
            file = root / path
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(content, encoding="utf-8")
        for folder in ("docs", "guide/src/content/docs/api"):
            (root / folder).mkdir(parents=True, exist_ok=True)
        for path, (target, _) in links.items():
            link = root / path
            link.parent.mkdir(parents=True, exist_ok=True)
            link.symlink_to(target)
        findings = rust_findings(root, LANES) + web_findings(root, LANES)
        for path, (_, refused) in (cases | links).items():
            hits = [f for f in findings if f.startswith(path + ":")]
            if len(hits) != int(refused):
                want = "refused once" if refused else "allowed"
                failures.append(f"FAIL: check-lane-inputs case {path}: want {want}, found:")
                failures += hits or ["nothing"]
        if failures:
            failures.append(f"If a lane rule or a file moved, change the case too.\n{ADVICE}")
        want = (
            f"crates/j/build.rs:2: names '{gates}', which reaches docs/design/fault-gates.json, "
            "and a change there skips the Rust lane"
        )
        if want not in findings:
            failures.append(f"FAIL: check-lane-inputs has no finding that says: {want}")
        lanes = root / "lanes.sh"
        for lane, other, check in (("rust", "web", rust_findings), ("web", "rust", web_findings)):
            for script in ("exit 1", "", f"echo {other}=true", f"echo {lane}=", f"echo {lane}=true; exit 1"):
                lanes.write_text(script + "\n", encoding="utf-8")
                try:
                    check(root, lanes)
                except NoLaneAnswer:
                    continue
                failures.append(f"FAIL: check-lane-inputs takes {script!r} for an answer about the {lane} lane")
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
    findings = rust_findings(repo, LANES) + web_findings(repo, LANES)
    if findings:
        print("FAIL: a lane reads a file outside the paths that turn it on:", file=sys.stderr)
        print("\n".join(findings), file=sys.stderr)
        print(ADVICE, file=sys.stderr)
        return 1
    print("Lane inputs stay inside their lanes.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
