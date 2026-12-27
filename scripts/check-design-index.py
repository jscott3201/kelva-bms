#!/usr/bin/env python3
"""Keep the list of the design notes, the mentions of a note and the size of the path rules whole.

The design notes are pages in Linear. `docs/design/README.md` lists them by layer, each with the short
name that also stands in the first line of its page: a row of a table whose first cell ends with the name,
as in "| Site model (`site-model`) |". Code, path rules and documents name a note as
`docs/design/<name>.md`, and a path rule also as `<name>.md` in a code span. This check refuses

- a mention of a note that the list does not have, in any file that git tracks;
- a name that stands in the list twice, and a list without a name;
- a note that is a file beside the list or in a folder there, because the page in Linear is the note;
- a relative link in any tracked Markdown file that leads to no file;
- a path rule that is not UTF-8, or is over 12 KiB. An agent loads every rule whose paths match before it
  has read a line of the note, so a rule holds what binds the code that is there or about to be, and the
  detail of a later release waits in its note.

It reads inline links and images. Reference-style links, anchors inside a file and angle-bracket targets
with spaces are not checked, nor are links from the root of the guide's site. Links in fenced code and in
inline code are quoted text, not links.

`CHANGELOG.md` tells what was, and the scripts name notes in cases of their own: a mention in either is
not checked. It does not see the notes themselves: whether a page has the short name that the list
gives it, whether a section that a file cites is on the page, or whether a case of the threat model that
a rule cites, "(F7)", exists.

Run with no argument it checks its own cases first, then the tree.
"""

from __future__ import annotations

import re
import subprocess
import sys
import tempfile
from pathlib import Path

INDEX = "docs/design/README.md"
RULES = ".claude/rules/"
# An inline Markdown link or image: the target runs to the first closing parenthesis or space.
LINK = re.compile(r"\]\(\s*<?([^)\s>]+)>?(?:\s+\"[^\"]*\")?\s*\)")
# Fenced code and inline code are quoted text, not links. A fence closes on the same run of marks.
FENCE = re.compile(r"^(`{3,}|~{3,}).*?^\1", re.S | re.M)
INLINE_CODE = re.compile(r"`[^`\n]*`")
# A row of the list: its first cell ends with the short name.
NOTE = re.compile(r"^\| [^|]*\(`([a-z0-9-]+)`\) \|", re.M)
MENTION = re.compile(r"docs/design/([A-Za-z0-9_-]+)\.md")
IN_A_RULE = re.compile(r"`([a-z0-9-]+)\.md`")
# The most bytes one path rule may hold.
RULE_LIMIT = 12 * 1024


def targets(text: str) -> list[str]:
    """The relative link targets in one Markdown text, without their anchors."""
    found = []
    for target in LINK.findall(INLINE_CODE.sub("", FENCE.sub("", text))):
        if re.match(r"^[a-z][a-z0-9+.-]*:", target, re.I) or target.startswith(("#", "/")):
            continue  # a URL, a mail address, an anchor in the same file or a page of the guide's site
        found.append(target.split("#", 1)[0])
    return found


def problems(root: Path, files: list[str]) -> list[str]:
    """Every way the `files` under `root` break the rules above, as one line each."""
    if INDEX not in files:
        return [f"{INDEX}: the list of the design notes is missing"]
    names = NOTE.findall((root / INDEX).read_text(encoding="utf-8"))
    if not names:
        return [f"{INDEX}: no row of a table has the short name of a note"]
    found = [f"{INDEX}: {name} stands in the list twice" for name in dict.fromkeys(names) if names.count(name) > 1]
    rules = {Path(name).stem for name in files if name.startswith(RULES)}
    for name in files:
        path = root / name
        if re.fullmatch(r"docs/design/.+\.md", name) and name != INDEX:
            found.append(f"{name}: the note is a page in Linear, so keep no file of it here")
            continue
        if not path.is_file():
            continue
        data = path.read_bytes()
        text = data.decode("utf-8", errors="replace")
        if name.endswith(".md"):
            for target in targets(text):
                if not (path.parent / target).exists():
                    found.append(f"{name}: the link to {target} leads to no file")
        if name == "CHANGELOG.md" or name.startswith("scripts/"):
            continue
        known = {*names, "README"}
        cited = [one for one in MENTION.findall(text) if one not in known]
        if name.startswith(RULES):
            cited += [one for one in IN_A_RULE.findall(text) if one not in known | rules]
            if text.encode("utf-8") != data:
                found.append(f"{name}: is not UTF-8")
            if len(data) > RULE_LIMIT:
                found.append(
                    f"{name}: {len(data)} bytes, over the limit of {RULE_LIMIT}; "
                    "leave the detail of a later release in its note"
                )
        found += [f"{name}: names the design note {one}, which {INDEX} does not list" for one in dict.fromkeys(cited)]
    return found


def self_test() -> None:
    """Check the cases this script must refuse and the tree it must pass."""
    whole = {
        INDEX: "| Note | Issue |\n| --- | --- |\n| Doors (`doors`) | none |\n| The wait (`wait-time`) | none |\n"
        "\n[Rule](../../.claude/rules/x.md), [site](https://example.org/x.md), [up](#top).\n"
        "```\n[quoted](nowhere.md)\n```\nInline `[code](nowhere.md)` is quoted too.\n",
        ".claude/rules/x.md": "Source: `doors.md`, `docs/design/wait-time.md`, and `y.md` beside it.\n",
        ".claude/rules/y.md": "x" * RULE_LIMIT,
        "crates/a.rs": "//! See `docs/design/doors.md` and `docs/design/README.md`, and `other.md`.\n",
        "crates/picture.png": "\udcff",
        "CHANGELOG.md": "docs/design/gone.md\n",
        "guide/a.md": "[a page](/product/), [a file](../crates/a.rs)\n",
        "scripts/a.py": "docs/design/gone.md\n",
    }
    unlisted = f"names the design note gone, which {INDEX} does not list"
    # Each case: the file, its text, and what is found. The file has more bytes than characters in "wide".
    cases = [
        ("crates/picture.png", whole["crates/picture.png"], []),
        ("crates/a.rs", "docs/design/gone.md, docs/design/gone.md", [f"crates/a.rs: {unlisted}"]),
        (".claude/rules/x.md", "Source: `gone.md`.", [f".claude/rules/x.md: {unlisted}"]),
        (".claude/rules/x.md", "[a](old.md)", [".claude/rules/x.md: the link to old.md leads to no file"]),
        (".claude/rules/x.md", "\udcff", [".claude/rules/x.md: is not UTF-8"]),
        ("guide/a.md", "[a](old.md#part)", ["guide/a.md: the link to old.md leads to no file"]),
        ("CHANGELOG.md", "[a](old.md)", ["CHANGELOG.md: the link to old.md leads to no file"]),
        (
            "docs/design/more/doors.md",
            "Text.\n",
            ["docs/design/more/doors.md: the note is a page in Linear, so keep no file of it here"],
        ),
        (INDEX, whole[INDEX] + "[a](old.md)\n", [f"{INDEX}: the link to old.md leads to no file"]),
        (INDEX, whole[INDEX] + "\n| Doors again (`doors`) | none |\n", [f"{INDEX}: doors stands in the list twice"]),
        (INDEX, "# Design notes\n", [f"{INDEX}: no row of a table has the short name of a note"]),
        (INDEX, None, [f"{INDEX}: the list of the design notes is missing"]),
        ("docs/design/doors.md", "Text.\n", ["docs/design/doors.md: the note is a page in Linear, so keep no file of it here"]),
        *(
            (
                ".claude/rules/y.md",
                text,
                [
                    f".claude/rules/y.md: {RULE_LIMIT + over} bytes, over the limit of {RULE_LIMIT}; "
                    "leave the detail of a later release in its note"
                ],
            )
            for text, over in (("x" * (RULE_LIMIT + 1), 1), ("\u00e9" * (RULE_LIMIT // 2 + 1), 2))
        ),
    ]
    for changed, text, expected in cases:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            tree = {name: body for name, body in {**whole, changed: text}.items() if body is not None}
            for name, body in tree.items():
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_bytes(body.encode("utf-8", errors="surrogateescape"))
            got = problems(root, sorted(tree))
        if got != expected:
            sys.exit(f"check-design-index self-test failed on a changed {changed}: got {got}, not {expected}")


def main() -> None:
    self_test()
    root = Path(__file__).resolve().parent.parent
    tracked = subprocess.run(["git", "-C", root, "ls-files", "-z"], capture_output=True, check=True, encoding="utf-8")
    found = problems(root, sorted(name for name in tracked.stdout.split("\0") if name))
    if found:
        print("\n".join(found), file=sys.stderr)
        sys.exit(f"The list of the design notes, a mention of one or a path rule is broken ({len(found)} found).")
    print("The list of the design notes, the mentions of them and the size of the path rules hold.")


if __name__ == "__main__":
    main()
