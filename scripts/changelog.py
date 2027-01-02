#!/usr/bin/env python3
"""Check the changelog fragments in changelog.d/, and assemble them into CHANGELOG.md for a release.

    python3 scripts/changelog.py check                 every fragment keeps the rules of
                                                       changelog.d/README.md (gate hygiene)
    python3 scripts/changelog.py check --no-fragments  the same, and no fragment is left
    python3 scripts/changelog.py check --no-fragments --version X.Y.Z
                                                       the same, and Cargo.toml's workspace version
                                                       and the newest section of CHANGELOG.md are
                                                       both X.Y.Z, and the clone lines name
                                                       vX.Y.Z: the last check before it is tagged
    python3 scripts/changelog.py assemble --version X.Y.Z [--date YYYY-MM-DD] [--output PATH]
                                                       write the release's section from the
                                                       fragments and delete them; with --output,
                                                       write the whole new changelog to PATH and
                                                       change nothing else
    python3 scripts/changelog.py --self-test           the rules below against fixed cases
                                                       (gate hygiene)

The release procedure is docs/release.md. `assemble` writes `## [X.Y.Z] - YYYY-MM-DD` right under an
empty `## [Unreleased]`: one `### <section>` for each section that has fragments, in the order of
SECTIONS, and in each the bullets by issue number, then those without an issue by file name. The
date is today's in UTC unless --date names one. It refuses, and writes nothing, when:

- the version is not X.Y.Z or X.Y.Z-rc.N (no `v`), or is not the workspace version in Cargo.toml;
- in README.md or the guide's page "Build from source", a line that begins with `git clone` is not
  `git clone --branch vX.Y.Z https://github.com/jscott3201/kelva-bms.git` for that version (spaces
  before it and what follows a `#` aside), or a page has no such line (`check --version` refuses
  both too);
- CHANGELOG.md already has a section for that version or a newer one, in semantic version order (a
  candidate comes before its release, and `## [0.1]`, from before tags took this form, is 0.1.0);
- a fragment breaks a rule, or there is none;
- `## [Unreleased]` is missing, is there twice, is not the first `## ` heading, or holds text, which
  nobody writes by hand;
- a `## ` heading below it names no version;
- --output names CHANGELOG.md itself, which would keep the fragments beside their section.

It writes the new changelog to a temporary file beside its target and renames that over the target
in one step, so a write that fails leaves the target as it was. Only then does it delete the
fragments it took: one that is already gone counts as deleted, and one it cannot delete is named, so
that `check --no-fragments` finds it.

Exit status: 0 done, 1 refused or not all done, 2 a command line it does not take.
"""

from __future__ import annotations

import argparse
import datetime
import os
import re
import stat
import subprocess
import sys
import tempfile
import tomllib
from dataclasses import dataclass
from pathlib import Path

SECTIONS = ("Migration notes", "Security", "Added", "Changed", "Deprecated", "Removed", "Fixed")
NAME = re.compile(r"^(?:(AIO-\d+)-)?[a-z0-9]+(?:-[a-z0-9]+)*\.md$")
FRONT = re.compile(r"\A---\nsection: (.+)\n---\n(- .+(?:\n  .+)*)\n\Z")
NUMBER = r"(0|[1-9][0-9]*)"
VERSION = re.compile(rf"{NUMBER}\.{NUMBER}\.{NUMBER}(?:-rc\.{NUMBER})?")
# The heading of the first release, `## [0.1]`, tagged `v0.1` before tags took the form above.
SHORT = re.compile(rf"{NUMBER}\.{NUMBER}")
HEADING = re.compile(r"## \[([^\]]*)\]")
DATE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")
UNRELEASED = "## [Unreleased]"
# The pages whose `git clone` line a person copies to get the release that they describe.
GUIDE_PAGE = "guide/src/content/docs/develop/build-from-source.md"
CLONE_PAGES = ("README.md", GUIDE_PAGE)
REPOSITORY = "https://github.com/jscott3201/kelva-bms.git"
FORM = "X.Y.Z or X.Y.Z-rc.N, without a `v` (docs/release.md)"

Order = tuple[int, int, int, int, int]


@dataclass(frozen=True)
class Fragment:
    """A fragment that keeps every rule: its file, the issue number its name carries, its section
    and its bullet, continuation lines included."""

    path: Path
    issue: int | None
    section: str
    bullet: str


def read_fragments(root: Path) -> tuple[list[Fragment], list[str]]:
    """The fragments in changelog.d/ that keep every rule, and one message per broken rule."""
    fragments, errors = [], []
    for path in sorted((root / "changelog.d").iterdir()):
        if path.name == "README.md":
            continue
        name = NAME.match(path.name)
        if not name:
            errors.append(f"{path.name}: name must be [AIO-<n>-]<lowercase-slug>.md")
            continue
        try:
            body = FRONT.match(path.read_text(encoding="utf-8"))
        except (OSError, UnicodeDecodeError) as error:
            errors.append(f"{path.name}: cannot be read as text: {error}")
            continue
        if not body:
            errors.append(f"{path.name}: needs a `section:` front matter and exactly one bullet")
            continue
        broken = len(errors)
        if body.group(1) not in SECTIONS:
            errors.append(f"{path.name}: section must be one of {', '.join(SECTIONS)}")
        if name.group(1) and f"({name.group(1)})" not in body.group(2):
            errors.append(f"{path.name}: the bullet must cite ({name.group(1)})")
        if path.name.endswith("-migration.md") != (body.group(1) == "Migration notes"):
            errors.append(f"{path.name}: `-migration.md` files and `Migration notes` go together")
        if len(errors) == broken:
            issue = int(name.group(1).removeprefix("AIO-")) if name.group(1) else None
            fragments.append(Fragment(path, issue, body.group(1), body.group(2)))
    return fragments, errors


def check(root: Path, no_fragments: bool = False, version: str | None = None) -> list[str]:
    """One message per broken rule; with no_fragments, also one when any fragment is left; with a
    version, also one for each place that does not name it (`agrees`)."""
    _, errors = read_fragments(root)
    left = [path.name for path in (root / "changelog.d").iterdir() if path.name != "README.md"]
    if no_fragments and left:
        errors.append(
            f"{len(left)} fragment(s) left in changelog.d/, such as {min(left)}: assemble them "
            "into the release's section before it is tagged (docs/release.md)"
        )
    return errors + (agrees(root, version) if version is not None else [])


def agrees(root: Path, version: str) -> list[str]:
    """One message for each place that does not name the version a tag is about to name: the
    workspace version in Cargo.toml, the clone lines and the newest section of CHANGELOG.md."""
    if not VERSION.fullmatch(version):
        return [f"--version {version!r} is not {FORM}"]
    failures = clone_lines(root, version)
    cargo, unread = workspace_version(root)
    if unread:
        failures.append(unread)
    elif cargo != version:
        failures.append(f"the workspace version in Cargo.toml is {cargo}, not {version}")
    try:
        text = (root / "CHANGELOG.md").read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError) as error:
        return [*failures, f"CHANGELOG.md cannot be read: {error}"]
    _, _, released, shape = split(text)
    failures += shape
    if released:
        newest, _ = max(released, key=lambda heading: heading[1])
        named = HEADING.match(newest)
        if named is None or named.group(1) != version:
            failures.append(f"the newest section of CHANGELOG.md is `{newest}`, not {version}")
    elif not shape:
        failures.append(f"CHANGELOG.md has no section, so none for {version}")
    return failures


def clone_lines(root: Path, version: str) -> list[str]:
    """One message for each way a page of CLONE_PAGES does not fetch the tag of the version. A line
    that begins with `git clone`, after spaces, has to be the one command, without what follows a
    `#`; each other such line is refused, and so is a page that has none or cannot be read."""
    wanted = f"git clone --branch v{version} {REPOSITORY}"
    failures = []
    for page in CLONE_PAGES:
        try:
            lines = (root / page).read_text(encoding="utf-8").split("\n")
        except (OSError, UnicodeDecodeError) as error:
            failures.append(f"{page} cannot be read, so not compared with `{wanted}`: {error}")
            continue
        found = False
        for number, line in enumerate(lines, 1):
            if not line.lstrip().startswith("git clone"):
                continue
            found = True
            command = line.split("#", 1)[0].strip()
            if command != wanted:
                failures.append(f"{page} line {number}: has `{command}`, not `{wanted}`")
        if not found:
            failures.append(f"{page} has no `git clone` line, so none is `{wanted}`")
    return failures


def order(version: str, short: bool = False) -> Order | None:
    """Where a version sorts in semantic version order, or None when it is no version: a candidate
    before its release, candidate numbers as numbers. With short, `X.Y` is read as `X.Y.0`."""
    full = VERSION.fullmatch(version)
    if full:
        major, minor, patch, candidate = full.groups()
        last = (0, int(candidate)) if candidate is not None else (1, 0)
        return (int(major), int(minor), int(patch), *last)
    brief = SHORT.fullmatch(version) if short else None
    if brief:
        return (int(brief.group(1)), int(brief.group(2)), 0, 1, 0)
    return None


def workspace_version(root: Path) -> tuple[str | None, str | None]:
    """The `version` of `[workspace.package]` in the root Cargo.toml, or why it cannot be read."""
    try:
        found: object = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError) as error:
        return None, f"Cargo.toml cannot be read, so the version was not compared: {error}"
    for key in ("workspace", "package", "version"):
        found = found.get(key) if isinstance(found, dict) else None
    if not isinstance(found, str):
        return None, "Cargo.toml has no text `version` in `[workspace.package]`"
    return found, None


def is_date(text: str) -> bool:
    """Whether the text is a real day written YYYY-MM-DD."""
    if not DATE.fullmatch(text):
        return False
    try:
        datetime.date.fromisoformat(text)
    except ValueError:
        return False
    return True


def split(text: str) -> tuple[str, str, list[tuple[str, Order]], list[str]]:
    """The changelog up to an empty `## [Unreleased]` and the blank line after it, the rest from
    the first release heading on, each release heading with its version's order, and one message
    per broken rule."""
    lines = text.split("\n")
    headings = [(at, line) for at, line in enumerate(lines) if line.startswith("## ")]
    unreleased = [at for at, line in headings if line == UNRELEASED]
    if len(unreleased) != 1:
        found = len(unreleased)
        return "", "", [], [f"CHANGELOG.md needs exactly one `{UNRELEASED}` line, not {found}"]
    start = unreleased[0]
    if headings[0][0] != start:
        return "", "", [], [f"CHANGELOG.md: `{UNRELEASED}` must be the first `## ` heading"]
    end = headings[1][0] if len(headings) > 1 else len(lines)
    errors = []
    if any(line.strip() for line in lines[start + 1 : end]):
        errors.append(
            f"CHANGELOG.md: `{UNRELEASED}` holds text, but nobody writes there by hand: put it in "
            "a fragment in changelog.d/"
        )
    released = []
    for at, line in headings[1:]:
        heading = HEADING.match(line)
        place = order(heading.group(1), short=True) if heading else None
        if place is None:
            errors.append(f"CHANGELOG.md line {at + 1}: `{line}` names no version")
        else:
            released.append((line, place))
    head = "\n".join(lines[: start + 1]) + "\n\n"
    return head, "\n".join(lines[end:]), released, errors


def section(version: str, date: str, fragments: list[Fragment]) -> str:
    """The release's section, from its heading to the line break after its last bullet."""
    lines = [f"## [{version}] - {date}", ""]
    ordered = sorted(fragments, key=lambda f: (f.issue is None, f.issue or 0, f.path.name))
    for name in SECTIONS:
        bullets = [fragment.bullet for fragment in ordered if fragment.section == name]
        if bullets:
            lines += [f"### {name}", "", *bullets, ""]
    return "\n".join(lines)


def assembled(root: Path, version: str, date: str) -> tuple[str, list[Fragment], list[str]]:
    """The whole new changelog and the fragments it takes, or one message per reason to refuse."""
    failures = []
    if not VERSION.fullmatch(version):
        failures.append(f"--version {version!r} is not {FORM}")
    if not is_date(date):
        failures.append(f"--date {date!r} is not a day written YYYY-MM-DD")
    if VERSION.fullmatch(version):
        failures += clone_lines(root, version)
    cargo, unread = workspace_version(root)
    if unread:
        failures.append(unread)
    elif VERSION.fullmatch(version) and cargo != version:
        failures.append(
            f"--version {version} is not the workspace version in Cargo.toml, {cargo}: the tag, "
            "Cargo.toml and the heading name one version, so set it in Cargo.toml first"
        )
    fragments, broken = read_fragments(root)
    failures += broken
    if not fragments and not broken:
        failures.append("changelog.d/ holds no fragment, and a release says what changed")
    try:
        text = (root / "CHANGELOG.md").read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError) as error:
        return "", [], [*failures, f"CHANGELOG.md cannot be read: {error}"]
    head, rest, released, shape = split(text)
    failures += shape
    mine = order(version)
    if mine is not None and released:
        newest, place = max(released, key=lambda heading: heading[1])
        if place == mine:
            failures.append(f"CHANGELOG.md already has a section for {version}: `{newest}`")
        elif place > mine:
            failures.append(
                f"{version} comes before `{newest}` in CHANGELOG.md: a release is newer than "
                "every one before it"
            )
    if failures:
        return "", [], failures
    new = section(version, date, fragments)
    return head + new + ("\n" + rest if rest else ""), fragments, []


def replace(target: Path, text: str) -> None:
    """Write text to a new file beside target, then rename it over target in one step, so that a
    failure leaves target as it was and nobody reads half a file. The new file keeps target's
    permissions, or takes those of any new file. Raises OSError."""
    descriptor, name = tempfile.mkstemp(dir=target.parent, prefix=f".{target.name}.", suffix=".tmp")
    temporary = Path(name)
    try:
        with os.fdopen(descriptor, "w", encoding="utf-8") as file:
            file.write(text)
            file.flush()
            os.fsync(file.fileno())
        try:
            mode = stat.S_IMODE(target.stat().st_mode)
        except FileNotFoundError:
            mask = os.umask(0)
            os.umask(mask)
            mode = 0o666 & ~mask
        os.chmod(temporary, mode)
        os.replace(temporary, target)
    except BaseException:
        temporary.unlink(missing_ok=True)
        raise


def assemble(root: Path, version: str, date: str, output: Path | None) -> list[str]:
    """Write the new changelog to output, or else to CHANGELOG.md and then delete the fragments it
    took. Returns one message per reason it refused or a fragment it could not delete, after it
    printed what it did."""
    changelog = root / "CHANGELOG.md"
    if output is not None and output.resolve() == changelog.resolve():
        return ["--output names CHANGELOG.md: leave it out to assemble the release for real"]
    text, fragments, failures = assembled(root, version, date)
    if failures:
        return failures
    target = output if output is not None else changelog
    try:
        replace(target, text)
    except OSError as error:
        return [f"{target} was not written, and nothing changed: {error}"]
    undeleted = []
    for fragment in fragments if output is None else []:
        try:
            fragment.path.unlink()
        except FileNotFoundError:
            pass
        except OSError as error:
            undeleted.append(
                f"changelog.d/{fragment.path.name} is in the section but was not deleted: {error}; "
                "delete it, then run `check --no-fragments`"
            )
    done = "kept" if output is not None else "deleted"
    heading = f"## [{version}] - {date}"
    print(f"Assembled {len(fragments)} fragment(s) into `{heading}` in {target}; {done} them.")
    return undeleted


def main(argv: list[str]) -> int:
    if argv == ["--self-test"]:
        return self_test()
    parser = argparse.ArgumentParser(prog="scripts/changelog.py", allow_abbrev=False)
    commands = parser.add_subparsers(dest="command", required=True)
    checking = commands.add_parser("check", allow_abbrev=False, help="check the fragments")
    checking.add_argument("--no-fragments", action="store_true", help="fail while one is left")
    checking.add_argument("--version", help="X.Y.Z, which Cargo.toml, the newest section and clone lines name")
    assembling = commands.add_parser("assemble", allow_abbrev=False, help="write a release")
    assembling.add_argument("--version", required=True, help="X.Y.Z or X.Y.Z-rc.N, as Cargo.toml")
    assembling.add_argument("--date", help="YYYY-MM-DD, today's in UTC without it")
    assembling.add_argument("--output", type=Path, help="write here and change nothing else")
    args = parser.parse_args(argv)
    root = Path(__file__).resolve().parent.parent
    if args.command == "check":
        failures = check(root, args.no_fragments, args.version)
        if not failures:
            none = ", none left" if args.no_fragments else ""
            named = f", and Cargo.toml, CHANGELOG.md and the clone lines name {args.version}" if args.version else ""
            print(f"Changelog fragments OK{none}{named}.")
    else:
        today = datetime.datetime.now(datetime.UTC).date().isoformat()
        date = args.date if args.date is not None else today
        failures = assemble(root, args.version, date, args.output)
    for failure in failures:
        print(f"FAIL: {failure}", file=sys.stderr)
    return 1 if failures else 0


# The fixed cases run the whole program, copied into a tree of its own in a temporary folder and
# started from outside that tree.
CARGO = '[workspace]\nmembers = ["crates/*"]\n\n[workspace.package]\nversion = "{}"\n'
HEAD = "# Changelog\n\nAll notable changes to the Kelva site node.\n\n## [Unreleased]\n\n"
FIRST = "## [0.1] - 2026-12-20\n\nThe thin slice.\n\n### Added\n\n- The first value.\n"
FRAGMENTS = {
    "AIO-100-later.md": "---\nsection: Added\n---\n- A later change (AIO-100).\n",
    "AIO-9-earlier.md": "---\nsection: Added\n---\n- An earlier change, on two\n  lines (AIO-9).\n",
    "no-issue.md": "---\nsection: Added\n---\n- A change with no issue.\n",
    "AIO-12-repair.md": "---\nsection: Fixed\n---\n- A repair (AIO-12).\n",
    "AIO-7-guard.md": "---\nsection: Security\n---\n- A guard (AIO-7).\n",
    "AIO-5-format-migration.md": "---\nsection: Migration notes\n---\n- Who acts (AIO-5).\n",
    "AIO-8-rename.md": "---\nsection: Changed\n---\n- A rename (AIO-8).\n",
}
# Each rule of changelog.d/README.md, broken by one fragment: its text, then what is said of it.
BROKEN = {
    "Two_Words.md": ("---\nsection: Added\n---\n- Fine.\n", "name must be"),
    "AIO-6-bare.md": ("- No front matter (AIO-6).\n", "needs a `section:` front matter"),
    "AIO-6-two.md": ("---\nsection: Added\n---\n- One (AIO-6).\n- Two.\n", "exactly one bullet"),
    "AIO-6-odd.md": ("---\nsection: Improved\n---\n- Odd (AIO-6).\n", "section must be one of"),
    "AIO-6-uncited.md": ("---\nsection: Added\n---\n- Uncited.\n", "must cite (AIO-6)"),
    "AIO-6-notes.md": (
        "---\nsection: Migration notes\n---\n- Notes (AIO-6).\n",
        "`-migration.md` files and `Migration notes` go together",
    ),
}
BAD_VERSIONS = (
    "0.2", "v0.2.0", "0.2.0-beta.1", "0.2.0-rc", "0.2.0-rc.01", "02.0.0", "0.2.0.1", "", " 0.2.0",
    "0.2.0-RC.1", "0.2.0+build",
)
BAD_DATES = ("2026-13-01", "2026-02-30", "2026-1-05", "today", "")
SORTED = ("0.1", "0.1.1", "0.2.0-rc.1", "0.2.0-rc.2", "0.2.0-rc.10", "0.2.0", "0.10.0", "1.0.0")
# Other `version` keys before the workspace's own, which a reader of the text alone could take.
DECOY = (
    '# version = "9.9.9"\n[workspace]\nmembers = ["crates/*"]\n\n[workspace.dependencies]\n'
    'serde = { version = "9.9.9" }\ntokio = { version = "9.9.8", features = ["rt"] }\n\n'
    '[workspace.package]\nversion = "0.2.0"\n'
)
# The permissions the tree's CHANGELOG.md starts with: unusual, so a rewrite that loses them shows.
MODE = 0o640


def expected(version: str) -> str:
    """The section that FRAGMENTS assemble into on 2026-12-30, and the blank line after it."""
    return (
        f"## [{version}] - 2026-12-30\n\n"
        "### Migration notes\n\n- Who acts (AIO-5).\n\n"
        "### Security\n\n- A guard (AIO-7).\n\n"
        "### Added\n\n- An earlier change, on two\n  lines (AIO-9).\n"
        "- A later change (AIO-100).\n- A change with no issue.\n\n"
        "### Changed\n\n- A rename (AIO-8).\n\n"
        "### Fixed\n\n- A repair (AIO-12).\n\n"
    )


def released(version: str) -> str:
    """A changelog that has a section for version above that of the first release."""
    return f"{HEAD}## [{version}] - 2026-12-29\n\n### Added\n\n- Done.\n\n{FIRST}"


def clone_line(tag: str) -> str:
    """A page with the clone line of this repository at that tag, on its third line."""
    return f"Fetch it:\n\ngit clone --branch {tag} {REPOSITORY}\n"


def snapshot(folder: Path) -> dict[str, tuple[bytes, int]]:
    """Every file at the top of the tree and in changelog.d/, by its path under the tree, with its
    bytes and permissions: what the program may change, delete or leave behind."""
    files = [*folder.iterdir(), *(folder / "changelog.d").iterdir()]
    return {
        str(path.relative_to(folder)): (path.read_bytes(), stat.S_IMODE(path.stat().st_mode))
        for path in files
        if path.is_file()
    }


def today() -> str:
    """Today's date in UTC, as the program dates a section without --date."""
    return datetime.datetime.now(datetime.UTC).date().isoformat()


def self_test() -> int:
    failures = []
    # The order of versions, called directly: the program shows it only through its refusals.
    places = [order(version, short=True) for version in SORTED]
    if None in places or places != sorted(places) or len(set(places)) != len(places):
        failures.append(f"FAIL: changelog versions_sort_in_semantic_version_order: got {places}")
    if order("0.1") is not None or order("0.1", short=True) != order("0.1.0"):
        failures.append("FAIL: changelog only_a_heading_names_x_y, and it is x_y_0")

    mask = os.umask(0)
    os.umask(mask)
    with tempfile.TemporaryDirectory() as scratch:
        trees = 0

        def case(name: str, args: list[str], status: int, says: str, *, cargo: str = "0.2.0",
                 manifest: str | None = None, changelog: str = HEAD + FIRST,
                 fragments: dict[str, str] = FRAGMENTS, wrote: str | None = None,
                 output: bool = False, pages: dict[str, str | bytes | None] | None = None) -> str:
            """Run the program on a new tree and compare its status, its words and the tree after;
            return its words. The tree's Cargo.toml names cargo, or is manifest. With wrote,
            CHANGELOG.md holds it after, with the permissions it had, and only the README is left
            in changelog.d/; with output too, a new file at --output holds it instead, with the
            permissions of any new file, and the tree is as before. Nothing is left behind.
            Each of CLONE_PAGES fetches the tag of cargo, unless pages holds its text, or None
            to leave it out."""
            nonlocal trees
            trees += 1
            folder = Path(scratch, f"tree-{trees}")
            (folder / "scripts").mkdir(parents=True)
            program = folder / "scripts" / "changelog.py"
            program.write_bytes(Path(__file__).read_bytes())
            texts = dict.fromkeys(CLONE_PAGES, clone_line(f"v{cargo}")) | (pages or {})
            for page, text in texts.items():
                if text is not None:
                    (folder / page).parent.mkdir(parents=True, exist_ok=True)
                    data = text if isinstance(text, bytes) else text.encode()
                    (folder / page).write_bytes(data)
            (folder / "Cargo.toml").write_text(manifest or CARGO.format(cargo), encoding="utf-8")
            (folder / "CHANGELOG.md").write_text(changelog, encoding="utf-8")
            (folder / "CHANGELOG.md").chmod(MODE)
            (folder / "changelog.d").mkdir()
            (folder / "changelog.d" / "README.md").write_text("# Fragments\n", encoding="utf-8")
            for fragment, text in fragments.items():
                (folder / "changelog.d" / fragment).write_text(text, encoding="utf-8")
            before = snapshot(folder)
            out = Path(scratch, f"out-{trees}.md")
            command = [sys.executable, str(program), *args]
            command += ["--output", str(out)] if output else []
            done = subprocess.run(command, cwd=scratch, capture_output=True, text=True)
            said = done.stdout + done.stderr
            if done.returncode != status or says not in said:
                failures.append(
                    f"FAIL: changelog {name}: want status {status} and {says!r}, got status "
                    f"{done.returncode}: {said}"
                )
            after = dict(before)
            if wrote is not None and not output:
                after = {path: text for path, text in before.items() if "/" not in path}
                after["CHANGELOG.md"] = (wrote.encode(), MODE)
                after["changelog.d/README.md"] = before["changelog.d/README.md"]
            got = snapshot(folder)
            if got != after:
                differ = sorted(path for path in {*got, *after} if got.get(path) != after.get(path))
                failures.append(f"FAIL: changelog {name}: these files are not as expected {differ}")
            written = (out.read_bytes(), stat.S_IMODE(out.stat().st_mode)) if out.exists() else None
            if output and wrote is not None and written != (wrote.encode(), 0o666 & ~mask):
                failures.append(f"FAIL: changelog {name}: --output does not hold what is expected")
            return said

        def assembling(version: str, *more: str) -> list[str]:
            return ["assemble", "--version", version, "--date", "2026-12-30", *more]

        # Assembling, for real and as a preview.
        case("fragments_assemble_in_the_order_of_the_sections", assembling("0.2.0"), 0,
             "Assembled 7 fragment(s) into `## [0.2.0] - 2026-12-30`",
             wrote=HEAD + expected("0.2.0") + FIRST)
        case("a_patch_release_previews_into_a_file_and_leaves_the_tree_alone",
             assembling("0.1.1"), 0, "kept them", cargo="0.1.1",
             wrote=HEAD + expected("0.1.1") + FIRST, output=True)
        case("a_candidate_assembles_when_cargo_names_it", assembling("0.2.0-rc.1"), 0,
             "Assembled", cargo="0.2.0-rc.1", wrote=HEAD + expected("0.2.0-rc.1") + FIRST)
        candidate = released("0.2.0-rc.1")
        case("a_release_follows_its_candidate", assembling("0.2.0"), 0, "Assembled",
             changelog=candidate, wrote=HEAD + expected("0.2.0") + candidate.removeprefix(HEAD))
        case("the_first_section_of_a_changelog", assembling("0.2.0"), 0, "Assembled",
             changelog=HEAD, wrote=HEAD + expected("0.2.0").removesuffix("\n"))
        # The day is taken before the run and after it, so a run over midnight in UTC passes.
        first = today()
        said = case("without_a_date_the_day_is_today_in_utc", ["assemble", "--version", "0.2.0"], 0,
                    "Assembled 7 fragment(s)", output=True)
        if not any(f"`## [0.2.0] - {day}`" in said for day in (first, today())):
            failures.append(f"FAIL: changelog the_day_is_today_in_utc: got {said}")
        case("other_version_keys_in_the_manifest_are_not_the_workspace_version",
             assembling("0.2.0"), 0, "Assembled", manifest=DECOY,
             wrote=HEAD + expected("0.2.0") + FIRST)
        case("a_dependency_version_in_the_manifest_is_refused", assembling("9.9.9"), 1,
             "is not the workspace version in Cargo.toml, 0.2.0", manifest=DECOY)
        missing = str(Path(scratch, "missing", "out.md"))
        case("a_write_that_fails_changes_nothing", assembling("0.2.0", "--output", missing), 1,
             "was not written, and nothing changed")
        # Not tested here: that the fragments are deleted only once the new changelog is in place,
        # and that one already gone counts as deleted. A delete or a rename fails on its own only
        # in a folder its user cannot write, and the gate also runs as root (docs/testing.md, "As
        # root"), whom folder permissions do not stop, so such a test would pass there for the
        # wrong reason. The program carries no hook to make it fail instead.
        # Versions and dates it refuses.
        for version in BAD_VERSIONS:
            case(f"the_version_{version!r}_is_refused", assembling(version), 1,
                 f"--version {version!r} is not X.Y.Z or X.Y.Z-rc.N")
        for day in BAD_DATES:
            case(f"the_date_{day!r}_is_refused", ["assemble", "--version", "0.2.0", "--date", day],
                 1, f"--date {day!r} is not a day")
        case("a_version_cargo_does_not_name_is_refused", assembling("0.2.1"), 1,
             "is not the workspace version in Cargo.toml, 0.2.0")
        case("a_manifest_without_a_version_is_refused", assembling("0.2.0"), 1,
             "Cargo.toml has no text `version`", manifest='[workspace]\nmembers = ["crates/*"]\n')
        case("a_manifest_that_is_no_toml_is_refused", assembling("0.2.0"), 1,
             "Cargo.toml cannot be read", manifest="[workspace\n")
        # Versions the changelog already has, or has passed.
        case("a_heading_that_is_there_already_is_refused", assembling("0.2.0"), 1,
             "already has a section for 0.2.0: `## [0.2.0] - 2026-12-29`",
             changelog=released("0.2.0"))
        case("the_short_heading_of_the_first_release_is_0_1_0", assembling("0.1.0"), 1,
             "already has a section for 0.1.0: `## [0.1] - 2026-12-20`", cargo="0.1.0")
        case("an_older_version_is_refused", assembling("0.2.0"), 1,
             "0.2.0 comes before `## [0.3.0] - 2026-12-29`", changelog=released("0.3.0"))
        case("a_candidate_after_its_release_is_refused", assembling("0.2.0-rc.2"), 1,
             "comes before `## [0.2.0] - 2026-12-29`", cargo="0.2.0-rc.2",
             changelog=released("0.2.0"))
        # The fragments and the changelogs it refuses.
        case("no_fragments_is_refused", assembling("0.2.0"), 1, "changelog.d/ holds no fragment",
             fragments={})
        loose = {"AIO-4-loose.md": "---\nsection: Added\n---\n- No citation.\n"}
        case("a_broken_fragment_is_refused", assembling("0.2.0"), 1,
             "AIO-4-loose.md: the bullet must cite (AIO-4)", fragments={**FRAGMENTS, **loose})
        case("text_under_unreleased_is_refused", assembling("0.2.0"), 1,
             "holds text, but nobody writes there by hand", changelog=HEAD + "- Typed.\n\n" + FIRST)
        case("a_changelog_without_unreleased_is_refused", assembling("0.2.0"), 1,
             "needs exactly one `## [Unreleased]` line, not 0", changelog="# Changelog\n\n" + FIRST)
        case("two_unreleased_headings_are_refused", assembling("0.2.0"), 1, "line, not 2",
             changelog=HEAD + FIRST + "\n## [Unreleased]\n")
        case("unreleased_below_a_release_is_refused", assembling("0.2.0"), 1,
             "must be the first `## ` heading",
             changelog="# Changelog\n\n" + FIRST + "\n## [Unreleased]\n")
        case("a_heading_with_no_version_is_refused", assembling("0.2.0"), 1,
             "`## [Next] - soon` names no version", changelog=HEAD + "## [Next] - soon\n\n" + FIRST)
        itself = str(Path(scratch, f"tree-{trees + 1}", "CHANGELOG.md"))
        case("output_onto_the_changelog_is_refused", assembling("0.2.0", "--output", itself), 1,
             "--output names CHANGELOG.md")
        # Checking, with fragments left and without.
        case("check_passes_with_fragments", ["check"], 0, "Changelog fragments OK.")
        case("check_without_fragments_fails_while_one_is_left", ["check", "--no-fragments"], 1,
             "7 fragment(s) left in changelog.d/, such as AIO-100-later.md")
        case("check_without_fragments_passes_when_none_is_left", ["check", "--no-fragments"], 0,
             "Changelog fragments OK, none left.", fragments={})
        for fragment, (text, says) in BROKEN.items():
            case(f"check_refuses_{fragment}", ["check"], 1, says, fragments={fragment: text})
        # Before a tag: Cargo.toml, the newest section and the tag name one version.
        tagging = ["check", "--no-fragments", "--version", "0.2.0"]
        case("before_a_tag_the_three_agree", tagging, 0,
             "none left, and Cargo.toml, CHANGELOG.md and the clone lines name 0.2.0", fragments={},
             changelog=released("0.2.0"))
        case("before_a_tag_cargo_names_another_version", tagging, 1,
             "the workspace version in Cargo.toml is 0.2.1, not 0.2.0", cargo="0.2.1", fragments={},
             changelog=released("0.2.0"))
        case("before_a_tag_the_newest_section_is_older", tagging, 1,
             "the newest section of CHANGELOG.md is `## [0.1] - 2026-12-20`, not 0.2.0",
             fragments={})
        case("before_a_tag_the_newest_section_is_newer", tagging, 1,
             "the newest section of CHANGELOG.md is `## [0.3.0] - 2026-12-29`, not 0.2.0",
             fragments={}, changelog=released("0.3.0"))
        case("before_a_tag_the_short_heading_is_not_0_1_0",
             ["check", "--version", "0.1.0"], 1, "is `## [0.1] - 2026-12-20`, not 0.1.0",
             cargo="0.1.0", fragments={})
        case("before_a_tag_a_changelog_without_a_section", tagging, 1,
             "CHANGELOG.md has no section, so none for 0.2.0", fragments={}, changelog=HEAD)
        case("before_a_tag_a_fragment_is_left", tagging, 1, "7 fragment(s) left",
             changelog=released("0.2.0"))
        case("before_a_tag_the_version_is_in_another_form", ["check", "--version", "v0.2.0"], 1,
             "--version 'v0.2.0' is not X.Y.Z or X.Y.Z-rc.N", fragments={},
             changelog=released("0.2.0"))
        # The clone lines name the version too, for both commands.
        right = f"git clone --branch v0.2.0 {REPOSITORY}"
        other = "git clone --branch v0.2.0 https://github.com/someone/kelva-bms.git"
        second = clone_line("v0.2.0")  # a right line, its command on the third line
        differs = f"`, not `{right}`"
        wrong: dict[str, tuple[str | bytes | None, str]] = {
            "another_tag": (clone_line("v0.1.9"), "line 3: has `git clone --branch v0.1.9 "),
            "no_clone_line": ("Build it from a clone.\n", "has no `git clone` line, so none is"),
            "no_tag": (f"git clone {REPOSITORY}\n", f"line 1: has `git clone {REPOSITORY}{differs}"),
            "a_tag_in_a_comment": (f"git clone {REPOSITORY} # --branch v0.2.0\n",
                                   f"line 1: has `git clone {REPOSITORY}{differs}"),
            "a_second_line_that_is_wrong": (second + clone_line("v0.1.9"), "line 6: has `git clone"),
            "two_branch_options": (f"git clone --branch v0.2.0 --branch v0.1.9 {REPOSITORY}\n",
                                   "line 1: has `git clone --branch v0.2.0 --branch v0.1.9 "),
            "the_short_option": (f"git clone -b v0.2.0 {REPOSITORY}\n", "line 1: has `git clone -b"),
            "an_equals_sign": (f"git clone --branch=v0.2.0 {REPOSITORY}\n",
                               "line 1: has `git clone --branch=v0.2.0 "),
            "a_split_command": (second + "git clone \\\n  --branch v0.1.9 url\n",
                                "line 4: has `git clone \\`, not"),
            "another_repository": (second + other + "\n", f"line 4: has `{other}{differs}"),
            "a_word_after_the_address": (f"{right} kelva\n", f"line 1: has `{right} kelva{differs}"),
            "no_address": ("git clone --branch v0.2.0\n", "line 1: has `git clone --branch v0.2.0`, "),
            "a_missing_file": (None, "cannot be read, so not compared with"),
            "a_page_that_is_no_text": (b"\xff" + right.encode(), "cannot be read, so not compared"),
        }
        # Prose that mentions the command is not looked at; spaces and a comment do not count.
        passing = f"Run `git clone` once; a git clone has it all.\n   {right}  # fetch\n"
        for command, args in (("check", tagging), ("assemble", assembling("0.2.0"))):
            changelog = released("0.2.0") if command == "check" else HEAD + FIRST
            fragments = {} if command == "check" else FRAGMENTS
            # Both pages by name, not from CLONE_PAGES: a page left out of it must fail.
            for page in ("README.md", GUIDE_PAGE):
                for fault, (text, says) in wrong.items():
                    case(f"{command}_refuses_{fault}_in_{page}", args, 1, f"{page} {says}",
                         pages={page: text}, changelog=changelog, fragments=fragments)
            case(f"{command}_takes_the_command_beside_prose_and_a_comment", args, 0, "",
                 pages=dict.fromkeys(CLONE_PAGES, passing), changelog=changelog,
                 fragments=fragments,
                 wrote=HEAD + expected("0.2.0") + FIRST if command == "assemble" else None)
        case("a_candidate_is_fetched_by_its_own_tag", assembling("0.2.0-rc.1"), 1,
             f"has `git clone --branch v0.2.0 {REPOSITORY}`, not `git clone --branch v0.2.0-rc.1 ", cargo="0.2.0-rc.1",
             pages=dict.fromkeys(CLONE_PAGES, clone_line("v0.2.0")))
        # Command lines it does not take.
        unknown = ([], ["assemble"], ["check", "--all"], ["assemble", "--ver", "0.2.0"], ["show"])
        for args in unknown:
            case(f"the_command_line_{args}_is_refused", args, 2, "usage:")
    if failures:
        print("\n".join(failures), file=sys.stderr)
        return 1
    print("Changelog rules hold.")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
