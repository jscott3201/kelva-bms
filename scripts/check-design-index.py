#!/usr/bin/env python3
"""Keep the design index and the links into the design notes whole.

`docs/design/README.md` is how a person or an agent finds a note, and the path rules in
`.claude/rules/` point each crate at the notes they restate. This check refuses a note in
`docs/design/` that the index does not link, and a relative link in the index, in a note or in a
path rule that leads to no file. A note that is added or renamed therefore cannot drop out of the
index, and a rule cannot keep pointing at a note that moved.

It also refuses a path rule over 12 KiB. An agent loads every rule whose paths match before it has
read a line of the note, so a rule holds what binds the code that is there or about to be, and the
detail of a later release waits in its note.

It reads inline links and images. Reference-style links, anchors inside a file and angle-bracket
targets with spaces are not checked. Links in fenced code and in inline code are quoted text, not
links.

Run with no argument it checks its own cases first, then the tree.
"""

from __future__ import annotations

import re
import sys
import tempfile
from pathlib import Path

# An inline Markdown link or image: the target runs to the first closing parenthesis or space.
LINK = re.compile(r"\]\(\s*<?([^)\s>]+)>?(?:\s+\"[^\"]*\")?\s*\)")
# Fenced code and inline code are quoted text, not links. A fence closes on the same run of marks.
FENCE = re.compile(r"^(`{3,}|~{3,}).*?^\1", re.S | re.M)
INLINE_CODE = re.compile(r"`[^`\n]*`")
# The most bytes one path rule may hold.
RULE_LIMIT = 12 * 1024


def targets(text: str) -> list[str]:
    """The relative link targets in one Markdown text, without their anchors."""
    found = []
    for target in LINK.findall(INLINE_CODE.sub("", FENCE.sub("", text))):
        if re.match(r"^[a-z][a-z0-9+.-]*:", target, re.I) or target.startswith("#"):
            continue  # a URL, a mail address or an anchor in the same file
        found.append(target.split("#", 1)[0])
    return found


def problems(root: Path) -> list[str]:
    """Every way the tree under `root` breaks the rules above, as one line each."""
    design = root / "docs" / "design"
    index = design / "README.md"
    if not index.is_file():
        return ["docs/design/README.md: the design index is missing"]
    found: list[str] = []
    linked: set[Path] = set()
    notes = [note for note in sorted(design.glob("*.md")) if note.is_file()]
    rules = [rule for rule in sorted((root / ".claude" / "rules").glob("*.md")) if rule.is_file()]
    for source in dict.fromkeys([index, *notes, *rules]):
        try:
            text = source.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:
            found.append(f"{source.relative_to(root)}: cannot be read ({type(error).__name__})")
            continue
        for target in targets(text):
            path = (source.parent / target).resolve()
            if source == index:
                linked.add(path)
            if not path.exists():
                found.append(f"{source.relative_to(root)}: the link to {target} leads to no file")
    for rule in rules:
        size = rule.stat().st_size
        if size > RULE_LIMIT:
            found.append(
                f"{rule.relative_to(root)}: {size} bytes, over the limit of {RULE_LIMIT}; "
                "leave the detail of a later release in its note"
            )
    for note in notes:
        if note != index and note.resolve() not in linked:
            found.append(f"docs/design/{note.name}: the design index does not link this note")
    return found


def self_test() -> None:
    """Check the cases this script must refuse and the tree it must pass."""
    with tempfile.TemporaryDirectory() as scratch:
        root = Path(scratch)
        design = root / "docs" / "design"
        rules = root / ".claude" / "rules"
        design.mkdir(parents=True)
        rules.mkdir(parents=True)
        (design / "README.md").write_text(
            "| [A](a.md) | [Gone](gone.md) | [Site](https://example.org/x.md) | [Up](#top) |\n"
            "```\n[quoted](nowhere.md)\n```\n````\n```\n[deeper](nowhere.md)\n````\n"
            "Inline `[code](nowhere.md)` is quoted too.\n",
            encoding="utf-8",
        )
        (design / "folder.md").mkdir()
        (design / "latin.md").write_bytes(b"caf\xe9 [a](a.md)\n")
        (design / "a.md").write_text("See [b](b.md#part) and [c](c.md).\n", encoding="utf-8")
        (design / "b.md").write_text("Back to [a](a.md).\n", encoding="utf-8")
        (rules / "x.md").write_text(
            "Source: [a](../../docs/design/a.md), [old](../../docs/design/old.md).\n",
            encoding="utf-8",
        )
        (rules / "full.md").write_text("x" * RULE_LIMIT, encoding="utf-8")
        (rules / "long.md").write_text("x" * (RULE_LIMIT + 1), encoding="utf-8")
        # Fewer characters than the limit, and more bytes: the limit counts bytes.
        wide = "\u00e9" * (RULE_LIMIT // 2 + 1)
        (rules / "wide.md").write_text(wide, encoding="utf-8")
        expected = [
            "docs/design/README.md: the link to gone.md leads to no file",
            "docs/design/a.md: the link to c.md leads to no file",
            "docs/design/latin.md: cannot be read (UnicodeDecodeError)",
            ".claude/rules/x.md: the link to ../../docs/design/old.md leads to no file",
            f".claude/rules/long.md: {RULE_LIMIT + 1} bytes, over the limit of {RULE_LIMIT}; "
            "leave the detail of a later release in its note",
            f".claude/rules/wide.md: {RULE_LIMIT + 2} bytes, over the limit of {RULE_LIMIT}; "
            "leave the detail of a later release in its note",
            "docs/design/b.md: the design index does not link this note",
            "docs/design/latin.md: the design index does not link this note",
        ]
        got = problems(root)
        if got != expected:
            sys.exit("check-design-index self-test failed:\n  got " + "\n      ".join(got))
        (design / "latin.md").unlink()
        (rules / "long.md").unlink()
        (rules / "wide.md").unlink()
        (design / "README.md").write_text("[A](a.md) and [B](b.md)\n", encoding="utf-8")
        (design / "a.md").write_text("See [b](b.md#part).\n", encoding="utf-8")
        (rules / "x.md").write_text("Source: [a](../../docs/design/a.md).\n", encoding="utf-8")
        if problems(root):
            sys.exit("check-design-index self-test failed on a whole tree: " + "; ".join(problems(root)))


def main() -> None:
    self_test()
    found = problems(Path(__file__).resolve().parent.parent)
    if found:
        print("\n".join(found), file=sys.stderr)
        sys.exit(f"The design index, a link into the notes or a path rule is broken ({len(found)} found).")
    print("Design index, links into the notes and the size of the path rules hold.")


if __name__ == "__main__":
    main()
