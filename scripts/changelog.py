#!/usr/bin/env python3
"""Checks the changelog fragments in changelog.d/ (see changelog.d/README.md)."""

import pathlib
import re
import sys

SECTIONS = ("Migration notes", "Security", "Added", "Changed", "Deprecated", "Removed", "Fixed")
NAME = re.compile(r"^(?:(AIO-\d+)-)?[a-z0-9]+(?:-[a-z0-9]+)*\.md$")
FRONT = re.compile(r"\A---\nsection: (.+)\n---\n(- .+(?:\n  .+)*)\n\Z")


def check(root: pathlib.Path) -> list[str]:
    """Returns one message per broken rule."""
    errors = []
    for path in sorted((root / "changelog.d").iterdir()):
        if path.name == "README.md":
            continue
        name = NAME.match(path.name)
        if not name:
            errors.append(f"{path.name}: name must be [AIO-<n>-]<lowercase-slug>.md")
            continue
        body = FRONT.match(path.read_text(encoding="utf-8"))
        if not body:
            errors.append(f"{path.name}: needs a `section:` front matter and exactly one bullet")
            continue
        if body.group(1) not in SECTIONS:
            errors.append(f"{path.name}: section must be one of {', '.join(SECTIONS)}")
        if name.group(1) and f"({name.group(1)})" not in body.group(2):
            errors.append(f"{path.name}: the bullet must cite ({name.group(1)})")
        if path.name.endswith("-migration.md") != (body.group(1) == "Migration notes"):
            errors.append(f"{path.name}: `-migration.md` files and `Migration notes` go together")
    return errors


def main() -> int:
    if sys.argv[1:] != ["check"]:
        print("usage: python3 scripts/changelog.py check", file=sys.stderr)
        return 2
    errors = check(pathlib.Path(__file__).resolve().parent.parent)
    for error in errors:
        print(f"FAIL: {error}", file=sys.stderr)
    if not errors:
        print("Changelog fragments OK.")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
