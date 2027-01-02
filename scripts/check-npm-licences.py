#!/usr/bin/env python3
"""Check the licences of the npm packages of the web workspace and the user guide.

Code that ships in a workspace's built output, what the node serves, passes deny.toml's
[licenses] allow list exactly. A build-only package, one that runs only while building or checking
and whose code is not in the output, may also use a licence from npm-licences.json's
build-only-licences, each there with its reason (owner, 2026-12-21). Every package in a lockfile
counts as shipped unless npm-licences.json names it build-only for that workspace, by name pattern
and with a reason (build lead, 2026-12-21). A licence in neither list fails until a person adds it
there, with its reason.

npm-licences.json holds `build-only-licences`, each licence with its reason, and for each workspace
`<workspace>.build-only`: each entry is a name pattern with its reason, or with an object of
`reason` and `wide`. A pattern matches the package's own name (for an alias, the package it stands
for, not the folder) in the way Python's fnmatch does, and begins with at least two characters of
the names it stands for.

    python3 scripts/check-npm-licences.py <workspace> <maps>   check <workspace>/package-lock.json
                                                               (gate web part)
    python3 scripts/check-npm-licences.py --self-test          check the rules below against fixed
                                                               cases (gate hygiene)

<maps> is a folder that holds a build of the workspace with source maps, written outside dist/. A
package named build-only whose files a map names fails: its code is in the build. Only JavaScript
has maps. CSS, and files that a tool writes outside the bundler (the guide's search files from
pagefind, Expressive Code's script and styles), have no evidence check: a person classifies the
packages behind them, and names one build-only only when none of its code reaches the output.

It fails closed. A lockfile, source map, deny.toml or npm-licences.json it cannot read fails, and
so does a package with no licence or one it cannot parse, a file under node_modules that a map names
but no package in the lockfile holds, a build that wrote no map or whose maps name no file of the
workspace or no package under node_modules, and a build-only entry that names no package, so that
the list cannot outlive what it names. So does a pattern that starts with a wildcard, and one that
matches more than WIDE packages without a `wide` reason saying why. In npm-licences.json a key that
is there twice fails at every level, as does a lone surrogate or a DEL in a key or a text. So does a
key, a value or a type that is not described above, in any workspace's entries. The check prints
what each build-only entry matches.
"""

from __future__ import annotations

import fnmatch
import json
import os
import re
import subprocess
import sys
import tempfile
import tomllib
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
POLICY = "npm-licences.json"
# Bounds on what the check reads, since a lockfile and a source map are files it did not write.
MAX_FILE_BYTES = 64 * 1024 * 1024
MAX_EXPRESSION = 512
MAX_DEPTH = 16
# A build-only pattern that matches more packages than this needs a reason saying why.
WIDE = 16
WILDCARD = re.compile(r"[*?\[]")
IDENTIFIER = re.compile(r"[A-Za-z0-9.+-]+")
WORKSPACE = re.compile(r"[a-z][a-z0-9-]*")
# What JSON lets a string of the list hold and no text of ours may: a lone surrogate, which cannot
# be printed, and DEL.
UNWRITABLE = re.compile(r"[\x7f\ud800-\udfff]")


class Refused(Exception):
    """A file or a licence expression this check cannot read; the check fails on it."""


def read_bytes(path: Path, what: str) -> bytes:
    """The bytes of a file, at most MAX_FILE_BYTES of them."""
    try:
        with path.open("rb") as file:
            data = file.read(MAX_FILE_BYTES + 1)
    except OSError as error:
        raise Refused(f"{what} cannot be read ({error.strerror or error})") from None
    if len(data) > MAX_FILE_BYTES:
        raise Refused(f"{what} is larger than {MAX_FILE_BYTES} bytes")
    return data


def read_toml(path: Path, what: str) -> dict:
    try:
        return tomllib.loads(read_bytes(path, what).decode("utf-8"))
    except (tomllib.TOMLDecodeError, UnicodeDecodeError) as error:
        raise Refused(f"{what} is not TOML ({error})") from None


def read_json(path: Path, what: str) -> object:
    try:
        return json.loads(read_bytes(path, what))
    except (ValueError, UnicodeDecodeError, RecursionError):
        raise Refused(f"{what} is not JSON") from None


def read_list(path: Path, what: str) -> object:
    """A JSON file of ours, in UTF-8 without a BOM. Refused, unlike read_json, when an object at any
    level has a key twice, which Python's json would take in silence, or a key or a text that is
    UNWRITABLE. A syntax error names its line."""

    def once(pairs: list[tuple[str, object]]) -> dict:
        table: dict[str, object] = {}
        for key, value in pairs:
            if UNWRITABLE.search(key):
                raise Refused(f"{what} has the key {key!r}, with a lone surrogate or a DEL")
            if isinstance(value, str) and UNWRITABLE.search(value):
                raise Refused(f"{what} gives {key!r} a text with a lone surrogate or a DEL")
            if key in table:
                raise Refused(f"{what} has the key {key!r} twice in one object")
            table[key] = value
        return table

    try:
        return json.loads(read_bytes(path, what).decode("utf-8"), object_pairs_hook=once)
    except json.JSONDecodeError as error:
        raise Refused(f"{what} is not JSON (line {error.lineno}: {error.msg})") from None
    except RecursionError:
        raise Refused(f"{what} nests too deeply to be read") from None
    except ValueError as error:  # not UTF-8, or a number longer than the interpreter reads
        raise Refused(f"{what} is not JSON ({error})") from None


# Licence expressions --------------------------------------------------------------------------


def satisfied(expression: str, allowed: frozenset[str]) -> bool:
    """Whether the allowed licences meet an SPDX expression: AND needs both sides, OR either, and
    `A WITH B` is one licence. Refused when it is no expression this reads."""
    if not expression.strip():
        raise Refused("it is empty")
    if len(expression) > MAX_EXPRESSION:
        raise Refused(f"it is longer than {MAX_EXPRESSION} characters")
    items = expression.replace("(", " ( ").replace(")", " ) ").split()
    position = 0

    def peek() -> str | None:
        return items[position] if position < len(items) else None

    def take() -> str:
        nonlocal position
        position += 1
        return items[position - 1]

    def either(depth: int) -> bool:
        result = both(depth)
        while peek() == "OR":
            take()
            right = both(depth)
            result = result or right
        return result

    def both(depth: int) -> bool:
        result = one(depth)
        while peek() == "AND":
            take()
            right = one(depth)
            result = result and right
        return result

    def one(depth: int) -> bool:
        if depth > MAX_DEPTH:
            raise Refused(f"it nests deeper than {MAX_DEPTH}")
        item = peek()
        if item == "(":
            take()
            result = either(depth + 1)
            if peek() != ")":
                raise Refused("a parenthesis is not closed")
            take()
            return result
        if item is None or item in ("AND", "OR", "WITH", ")") or not IDENTIFIER.fullmatch(item):
            raise Refused(f"a licence is missing at {item!r}")
        licence = take()
        if peek() == "WITH":
            take()
            exception = peek()
            if exception is None or not IDENTIFIER.fullmatch(exception):
                raise Refused(f"an exception is missing after {licence} WITH")
            licence = f"{licence} WITH {take()}"
        return licence in allowed

    result = either(0)
    if position != len(items):
        raise Refused(f"{items[position]!r} follows a whole expression")
    return result


# The lockfile and the source maps -------------------------------------------------------------


@dataclass(frozen=True)
class Package:
    """One package in a lockfile: its folder (the lockfile key), its own name (for an alias, the
    package it stands for, not the folder) and the licence the lockfile states for it."""

    key: str
    name: str
    licence: object


def package_key(parts: list[str]) -> str | None:
    """The lockfile key of the package that a path, in parts from the workspace, lies in; None for
    a path that is in no package under node_modules."""
    key: list[str] = []
    index = 0
    while index < len(parts) and parts[index] == "node_modules":
        width = 2 if index + 1 < len(parts) and parts[index + 1].startswith("@") else 1
        name = parts[index + 1 : index + 1 + width]
        if len(name) < width or not all(name) or "node_modules" in name:
            break
        key += ["node_modules", *name]
        index += 1 + width
    return "/".join(key) or None


def read_lockfile(path: Path, what: str) -> list[Package]:
    lock = read_json(path, what)
    if not isinstance(lock, dict) or lock.get("lockfileVersion") not in (2, 3):
        raise Refused(f"{what} has no lockfileVersion 2 or 3")
    entries = lock.get("packages")
    if not isinstance(entries, dict):
        raise Refused(f"{what} has no packages table")
    packages = []
    for key, entry in entries.items():
        if key == "":
            continue
        if package_key(key.split("/")) != key or not isinstance(entry, dict):
            raise Refused(f"{what} holds {key!r}, which is no package folder under node_modules")
        if entry.get("link"):
            raise Refused(f"{what} links {key} to another folder, which this does not follow")
        name = entry.get("name", key.rsplit("node_modules/", 1)[-1])
        if not isinstance(name, str) or not name:
            raise Refused(f"{what} gives {key} no name")
        packages.append(Package(key, name, entry.get("license")))
    return packages


def evidence(maps: Path, workspace: Path) -> dict[str, str]:
    """Each lockfile key whose files a source map under maps names, with the first map naming it."""
    seen: dict[str, str] = {}
    found_map = in_workspace = False
    for map_path in sorted(maps.rglob("*.map")):
        found_map = True
        shown = f"the source map {map_path.relative_to(maps).as_posix()}"
        document = read_json(map_path, shown)
        if not isinstance(document, dict):
            raise Refused(f"{shown} is no source map")
        sources = document.get("sources")
        root = document.get("sourceRoot") or ""
        if not isinstance(sources, list) or not all(isinstance(s, str) for s in sources):
            raise Refused(f"{shown} has no list of sources")
        if not isinstance(root, str):
            raise Refused(f"{shown} has a sourceRoot that is no path")
        for source in sources:
            resolved = Path(os.path.normpath(map_path.parent / root / source))
            try:
                parts = list(resolved.relative_to(workspace).parts)
            except ValueError:
                continue  # A bundler's own module, such as a helper it writes: in no package.
            in_workspace = True
            key = package_key(parts)
            if key is not None:
                seen.setdefault(key, map_path.relative_to(maps).as_posix())
    if not found_map:
        raise Refused("the build with source maps wrote no source map")
    if not in_workspace:
        raise Refused("the source maps name no file in the workspace, so their paths lead nowhere")
    if not seen:
        # A workspace always bundles some package; none seen means the maps cannot be followed into
        # node_modules (a linked folder, say), and then no build-only claim was tested.
        raise Refused("the source maps name no package under node_modules, so they test no claim")
    return seen


# The rule -------------------------------------------------------------------------------------


@dataclass(frozen=True)
class BuildOnly:
    """One <workspace>.build-only entry: why the packages it names run only while the workspace
    is built or checked, and, for a pattern allowed to match more than WIDE packages, why."""

    reason: str
    wide: str | None = None


def label(package: Package) -> str:
    """A package as a message names it: its name, and its folder when that is not the usual one."""
    if package.key == f"node_modules/{package.name}":
        return package.name
    return f"{package.name} ({package.key})"


def matched(packages: list[Package], build_only: dict[str, BuildOnly]) -> dict[str, list[Package]]:
    """The packages each build-only pattern names."""
    return {
        pattern: [p for p in packages if fnmatch.fnmatchcase(p.name, pattern)]
        for pattern in build_only
    }


def failures_of(
    packages: list[Package],
    strict: frozenset[str],
    extra: frozenset[str],
    build_only: dict[str, BuildOnly],
    seen: dict[str, str],
) -> list[str]:
    """What the rule refuses in one workspace. strict is deny.toml's list, extra the build-only
    licences, build_only the workspace's entries and seen the evidence of its source maps."""
    failures = []
    held = {package.key for package in packages}
    for key, map_name in sorted(seen.items()):
        if key not in held:
            failures.append(
                f"FAIL: {map_name} names a file in {key}, which no package in the lockfile holds"
            )
    for package in packages:
        named = [pattern for pattern in build_only if fnmatch.fnmatchcase(package.name, pattern)]
        name = label(package)
        licence = package.licence
        if not isinstance(licence, str):
            failures.append(f"FAIL: {name} states no licence")
            continue
        try:
            fits = satisfied(licence, (strict | extra) if named else strict)
            fits_build_only = satisfied(licence, strict | extra)
        except Refused as error:
            failures.append(f"FAIL: {name} states the licence {licence!r}: {error}")
            continue
        if not fits and named:
            failures.append(
                f"FAIL: {name} is under {licence}, which neither deny.toml nor "
                f"build-only-licences in {POLICY} allows"
            )
        elif not fits and fits_build_only:
            failures.append(
                f"FAIL: {name} is under {licence}, which only a build-only package may use, and "
                f"{POLICY} does not name it build-only"
            )
        elif not fits:
            failures.append(f"FAIL: {name} is under {licence}, which deny.toml does not allow")
        if named and package.key in seen:
            failures.append(
                f"FAIL: {name} is named build-only, but {seen[package.key]} names its files: its "
                f"code is in the build"
            )
    for pattern, found in matched(packages, build_only).items():
        if WILDCARD.search(pattern) and len(WILDCARD.split(pattern, maxsplit=1)[0]) < 2:
            failures.append(
                f"FAIL: the build-only entry {pattern!r} starts with a wildcard: begin it with at "
                f"least two characters of the package names it stands for"
            )
        if not found:
            failures.append(
                f"FAIL: the build-only entry {pattern!r} names no package in the lockfile"
            )
        elif len(found) > WIDE and build_only[pattern].wide is None:
            failures.append(
                f"FAIL: the build-only entry {pattern!r} matches {len(found)} packages, more than "
                f"{WIDE}: give it a `wide` reason that says why, or narrow it"
            )
    return failures


def reasons(table: object, what: str) -> dict[str, str]:
    """An object of names, each with a reason that is not empty."""
    if not isinstance(table, dict):
        raise Refused(f"{what} is missing or no object")
    for name, reason in table.items():
        if not isinstance(reason, str) or not reason.strip():
            raise Refused(f"{what} gives {name!r} no reason")
    return table


Policy = tuple[frozenset[str], frozenset[str], dict[str, BuildOnly]]


def build_only_entries(table: object, what: str) -> dict[str, BuildOnly]:
    """A <workspace>.build-only object: each pattern gives a reason, or an object of `reason` and
    `wide`."""
    if not isinstance(table, dict):
        raise Refused(f"{what} is missing or no object")
    entries = {}
    for pattern, value in table.items():
        fields = {"reason": value} if isinstance(value, str) else value
        shaped = isinstance(fields, dict) and "reason" in fields
        if not shaped or set(fields) - {"reason", "wide"}:
            asked = "neither a reason nor an object of reason, wide"
            raise Refused(f"{what} gives {pattern!r} {asked}")
        for field, text in fields.items():
            if not isinstance(text, str) or not text.strip():
                raise Refused(f"{what} gives {pattern!r} no {field}")
        entries[pattern] = BuildOnly(fields["reason"], fields.get("wide"))
    return entries


def read_policy(root: Path, workspace: str) -> Policy:
    """deny.toml's list, the build-only licences, and the workspace's build-only patterns."""
    licenses = read_toml(root / "deny.toml", "deny.toml").get("licenses")
    allow = licenses.get("allow") if isinstance(licenses, dict) else None
    if not isinstance(allow, list) or not allow or not all(isinstance(a, str) for a in allow):
        raise Refused("deny.toml has no [licenses] allow list")
    policy = read_list(root / POLICY, POLICY)
    if not isinstance(policy, dict):
        raise Refused(f"{POLICY} is not an object")
    extra = reasons(policy.get("build-only-licences"), f"build-only-licences in {POLICY}")
    sections = {}
    for name, value in policy.items():
        if name == "build-only-licences":
            continue
        if not isinstance(value, dict) or set(value) != {"build-only"}:
            raise Refused(f"{POLICY} has a key {name!r} that is not <workspace>.build-only")
        what = f"{name}.build-only in {POLICY}"
        sections[name] = build_only_entries(value["build-only"], what)
    build_only = sections.get(workspace)
    if build_only is None:
        raise Refused(f"{workspace}.build-only in {POLICY} is missing")
    return frozenset(allow), frozenset(extra), build_only


def check(root: Path, workspace: str, maps: Path) -> None:
    if not WORKSPACE.fullmatch(workspace):
        sys.exit(f"FAIL: {workspace!r} is no workspace name")
    lockfile = f"{workspace}/package-lock.json"
    try:
        strict, extra, build_only = read_policy(root, workspace)
        packages = read_lockfile(root / lockfile, lockfile)
        seen = evidence(maps.resolve(), (root / workspace).resolve())
    except Refused as error:
        sys.exit(f"FAIL: {error}, so the npm licences of {workspace} were not checked")
    for pattern, found in matched(packages, build_only).items():
        print(f"{workspace} build-only {pattern}: {', '.join(map(label, found)) or 'nothing'}")
    failures = failures_of(packages, strict, extra, build_only, seen)
    if failures:
        sys.exit("\n".join(failures))
    named = sum(any(fnmatch.fnmatchcase(p.name, b) for b in build_only) for p in packages)
    print(
        f"npm licences hold in {workspace}: {len(packages)} packages, {named} of them build-only; "
        f"its source maps name {len(seen)}."
    )


# The self-test --------------------------------------------------------------------------------

STRICT = frozenset({"MIT", "ISC", "Apache-2.0", "Apache-2.0 WITH LLVM-exception"})
EXTRA = frozenset({"MPL-2.0", "LGPL-3.0-or-later"})


def package(name: str, licence: object) -> Package:
    return Package(f"node_modules/{name}", name, licence)


# Each case: the packages, the build-only patterns, the folders the maps name, and the words each
# failure it must give contains, in order.
def packages_named(prefix: str, count: int) -> list[Package]:
    return [package(f"{prefix}{n}", "MIT") for n in range(count)]


# A build-only table is written as it is in npm-licences.json and read by the same parser.
RULE_CASES: dict[str, tuple[list[Package], dict[str, object], dict[str, str], list[str]]] = {
    "a_shipped_package_under_a_strict_licence_passes": (
        [package("react", "MIT")], {}, {"node_modules/react": "a.js.map"}, []),
    "a_shipped_package_under_a_build_only_licence_fails": (
        [package("lightningcss", "MPL-2.0")], {}, {},
        ["lightningcss is under MPL-2.0, which only a build-only package may use"]),
    "a_build_only_package_under_a_build_only_licence_passes": (
        [package("lightningcss", "MPL-2.0")], {"lightningcss": "a compiler"}, {}, []),
    "a_shipped_package_under_an_unknown_licence_fails": (
        [package("x", "SSPL-1.0")], {}, {},
        ["x is under SSPL-1.0, which deny.toml does not allow"]),
    "a_build_only_package_under_an_unknown_licence_fails": (
        [package("x", "SSPL-1.0")], {"x": "a tool"}, {},
        ["x is under SSPL-1.0, which neither deny.toml nor build-only-licences in"]),
    "a_build_only_package_the_maps_name_fails": (
        [package("lightningcss", "MPL-2.0")], {"lightningcss": "a compiler"},
        {"node_modules/lightningcss": "a.js.map"},
        ["lightningcss is named build-only, but a.js.map names its files"]),
    "a_build_only_package_the_maps_name_fails_under_a_strict_licence_too": (
        [package("tool", "MIT")], {"tool": "a tool"}, {"node_modules/tool": "b.js.map"},
        ["tool is named build-only, but b.js.map names its files"]),
    "a_package_that_states_no_licence_fails": (
        [package("x", None)], {}, {}, ["x states no licence"]),
    "a_licence_that_is_no_text_fails": (
        [package("x", ["MIT"])], {}, {}, ["x states no licence"]),
    "an_unreadable_licence_fails": (
        [package("x", "MIT OR")], {}, {}, ["x states the licence 'MIT OR'"]),
    "either_side_of_or_is_enough": (
        [package("x", "(MIT OR MPL-2.0)")], {}, {}, []),
    "and_needs_both_sides": (
        [package("x", "MIT AND MPL-2.0")], {}, {}, ["only a build-only package may use"]),
    "a_build_only_package_may_join_both_lists": (
        [package("x", "Apache-2.0 AND LGPL-3.0-or-later")], {"x": "a tool"}, {}, []),
    "an_allowed_exception_passes": (
        [package("x", "Apache-2.0 WITH LLVM-exception")], {}, {}, []),
    "another_exception_fails": (
        [package("x", "Apache-2.0 WITH Classpath-exception-2.0")], {}, {},
        ["which deny.toml does not allow"]),
    "a_pattern_names_every_platform_package": (
        [package("@img/sharp-libvips-linux-x64", "LGPL-3.0-or-later"),
         package("@img/sharp-wasm32", "Apache-2.0 AND LGPL-3.0-or-later AND MIT")],
        {"@img/sharp-*": "an image library"}, {}, []),
    "an_alias_is_named_by_the_package_it_stands_for": (
        [Package("node_modules/typescript", "@typescript/typescript6", "MPL-2.0")],
        {"typescript": "a tool"}, {},
        ["@typescript/typescript6 (node_modules/typescript) is under MPL-2.0, which only",
         "the build-only entry 'typescript' names no package"]),
    "a_nested_copy_is_named_with_its_folder": (
        [Package("node_modules/a/node_modules/b", "b", "MPL-2.0")], {}, {},
        ["b (node_modules/a/node_modules/b) is under MPL-2.0"]),
    "a_build_only_entry_that_names_nothing_fails": (
        [package("react", "MIT")], {"left-pad": "gone"}, {},
        ["the build-only entry 'left-pad' names no package"]),
    "a_map_that_names_a_folder_no_package_holds_fails": (
        [package("react", "MIT")], {}, {"node_modules/ghost": "a.js.map"},
        ["a.js.map names a file in node_modules/ghost, which no package in the lockfile holds"]),
    "a_bare_wildcard_fails": (
        [package("react", "MIT")], {"*": "everything"}, {},
        ["the build-only entry '*' starts with a wildcard"]),
    "a_pattern_that_starts_with_a_wildcard_fails": (
        [package("x-cli", "MIT")], {"?-cli": "a tool"}, {},
        ["the build-only entry '?-cli' starts with a wildcard"]),
    "a_pattern_at_the_wide_limit_passes": (
        packages_named("p-", WIDE), {"p-*": "one per platform"}, {}, []),
    "a_pattern_past_the_wide_limit_fails_without_a_reason": (
        packages_named("p-", WIDE + 1), {"p-*": "one per platform"}, {},
        [f"the build-only entry 'p-*' matches {WIDE + 1} packages, more than {WIDE}"]),
    "a_pattern_past_the_wide_limit_passes_with_a_reason": (
        packages_named("p-", WIDE + 1), {"p-*": {"reason": "a tool", "wide": "one per platform"}},
        {}, []),
}

UNREADABLE_EXPRESSIONS = [
    "", "  ", "MIT OR", "(MIT", "MIT)", "MIT MIT", "OR MIT", "MIT WITH", "MIT WITH (ISC)",
    "mit or isc", "MIT AND (ISC OR)", "LicenseRef-x/y", "(" * 20 + "MIT" + ")" * 20,
    "MIT OR " * 80 + "MIT",
]

PACKAGE_KEYS: list[tuple[str, str | None]] = [
    ("node_modules/react/cjs/react.production.js", "node_modules/react"),
    ("node_modules/@scope/name/index.js", "node_modules/@scope/name"),
    ("node_modules/a/node_modules/@s/b/lib/x.js", "node_modules/a/node_modules/@s/b"),
    ("src/main.tsx", None),
    ("node_modules", None),
    ("node_modules/@scope", None),
    ("node_modules/a/node_modules", "node_modules/a"),
]


def rule_failures() -> list[str]:
    failures = []
    for case, (packages, table, seen, wanted) in RULE_CASES.items():
        build_only = build_only_entries(table, case)
        got = failures_of(packages, STRICT, EXTRA, build_only, seen)
        if len(got) != len(wanted) or not all(w in g for w, g in zip(wanted, got)):
            failures.append(f"FAIL: check-npm-licences {case}: want {wanted}, got {got}")
    for expression in UNREADABLE_EXPRESSIONS:
        try:
            satisfied(expression, STRICT)
            failures.append(f"FAIL: check-npm-licences read {expression[:40]!r}")
        except Refused:
            pass
    for path, want in PACKAGE_KEYS:
        if package_key(path.split("/")) != want:
            failures.append(f"FAIL: check-npm-licences package_key({path!r}) is not {want!r}")
    # The read bound: a file of MAX_FILE_BYTES is read, one byte more is refused. Sparse files.
    with tempfile.TemporaryDirectory() as folder:
        large = Path(folder, "large.json")
        with large.open("wb") as file:
            file.truncate(MAX_FILE_BYTES)
        if len(read_bytes(large, "a file at the bound")) != MAX_FILE_BYTES:
            failures.append("FAIL: check-npm-licences did not read a file at the bound whole")
        with large.open("r+b") as file:
            file.truncate(MAX_FILE_BYTES + 1)
        try:
            read_bytes(large, "a file past the bound")
            failures.append("FAIL: check-npm-licences read a file past the bound")
        except Refused:
            pass
    # The repository's own lists parse, so a broken allow file fails hygiene before any lane runs.
    for workspace in ("web", "guide"):
        try:
            read_policy(ROOT, workspace)
        except Refused as error:
            failures.append(f"FAIL: {error}")
    return failures


def program_failures() -> list[str]:
    """The whole program, on a tree of its own, refuses each file it cannot read."""
    failures = []
    with tempfile.TemporaryDirectory() as folder:
        tree = Path(folder)
        program = tree / "scripts" / "check-npm-licences.py"
        program.parent.mkdir()
        program.write_bytes(Path(__file__).read_bytes())
        workspace, maps = tree / "ws", tree / "maps"
        (workspace / "src").mkdir(parents=True)
        (maps / "assets").mkdir(parents=True)
        lock = {"lockfileVersion": 3, "packages": {
            "": {"name": "ws"},
            "node_modules/lib": {"license": "MIT"},
            "node_modules/tool": {"license": "MPL-2.0", "dev": True},
        }}

        def source(path: str) -> str:
            return os.path.relpath(workspace / path, maps / "assets")

        def policy(licences: object = None, **workspaces: object) -> str:
            licences = {"MPL-2.0": "a tool"} if licences is None else licences
            return json.dumps({"build-only-licences": licences, **workspaces})

        def entries(table: object) -> dict[str, object]:
            return {"build-only": table}

        good = policy(ws=entries({"tool": "a build tool"}))

        def lay_out(files: dict[str, object] | None = None) -> None:
            texts: dict[str, object] = {
                "deny.toml": '[licenses]\nallow = ["MIT", "ISC"]\n',
                POLICY: good,
                "ws/package-lock.json": json.dumps(lock),
                "maps/assets/a.js.map": json.dumps(
                    {"sources": [source("src/main.ts"), source("node_modules/lib/index.js")]}),
            }
            texts.update(files or {})
            for name in ("deny.toml", POLICY, "ws/package-lock.json", "maps/assets/a.js.map"):
                (tree / name).unlink(missing_ok=True)
            for name, text in texts.items():
                if text is not None:
                    (tree / name).write_text(str(text))

        def run(case: str, status: int, says: str, workspace_name: str = "ws") -> None:
            done = subprocess.run(
                [sys.executable, program, workspace_name, maps],
                capture_output=True, text=True, cwd=tree,
            )
            if done.returncode != status or says not in done.stdout + done.stderr:
                failures.append(
                    f"FAIL: check-npm-licences {case}: want status {status} and {says!r}, got "
                    f"status {done.returncode}: {done.stdout}{done.stderr}"
                )

        LOCK, MAP = "ws/package-lock.json", "maps/assets/a.js.map"
        unread = "so the npm licences of ws were not checked"
        lay_out()
        run("a_good_tree_passes", 0, "npm licences hold in ws: 2 packages, 1 of them build-only")
        run("the_output_lists_what_each_entry_matches", 0, "ws build-only tool: tool")
        lay_out({MAP: json.dumps({"sources": [source("node_modules/tool/a.js")]})})
        run("a_build_only_package_in_the_maps_fails", 1, "tool is named build-only, but assets/")
        lay_out({MAP: json.dumps({"sources": [source("node_modules/lib") + "/../tool/a.js"]})})
        run("a_path_through_dot_dot_is_followed", 1, "tool is named build-only, but assets/")
        lay_out({
            LOCK: json.dumps({"lockfileVersion": 3, "packages": {
                "node_modules/lib": {"license": "MIT"},
                "node_modules/alias": {"name": "tool", "license": "MPL-2.0"}}}),
            MAP: json.dumps({"sources": [source("node_modules/alias/a.js")]}),
        })
        run("an_alias_folder_in_the_maps_is_its_package", 1, "tool (node_modules/alias) is named")
        lay_out({MAP: json.dumps({"sources": [source("src/main.ts")]})})
        run("maps_that_name_no_package_fail", 1, "name no package under node_modules")
        lay_out({POLICY: policy()})
        run("a_missing_build_only_table_fails", 1, f"ws.build-only in {POLICY} is missing")
        lay_out({POLICY: policy(ws=entries({"tool": {"reason": "a tool", "broad": "x"}}))})
        run("an_entry_with_an_unknown_field_fails", 1, "neither a reason nor an object")
        # Each would be a good list to a reader that keeps the last of two keys.
        licences = '"build-only-licences": {"MPL-2.0": "a tool"}'
        section = '"build-only": {"tool": "a tool"}'
        for case, key, twice in (
            ("at_the_top", "ws", f'{licences}, "ws": {{{section}}}, "ws": {{{section}}}'),
            ("in_a_workspace", "build-only", f'{licences}, "ws": {{{section}, {section}}}'),
            ("in_an_entry", "reason",
             f'{licences}, "ws": {{"build-only": {{"tool": {{"reason": "a", "reason": "b"}}}}}}'),
        ):
            lay_out({POLICY: "{" + twice + "}"})
            run(f"a_key_twice_{case}_fails", 1, f"has the key {key!r} twice")
        for case, text, says in (
            ("a_null_reason", policy(ws=entries({"tool": None})), "gives 'tool' neither"),
            ("a_null_wide", policy(ws=entries({"tool": {"reason": "a", "wide": None}})),
             "gives 'tool' no wide"),
            ("a_null_in_another_workspace", policy(ws=entries({"tool": "a"}), other=entries(None)),
             "other.build-only in"),
            ("a_list_for_the_file", "[]", "is not an object"),
            ("a_text_for_the_licences", policy("MPL-2.0"), "is missing or no object"),
            ("a_text_for_a_workspace", policy(ws="tool"), "has a key 'ws' that is not"),
            ("a_list_for_a_workspace", policy(ws=["build-only"]), "has a key 'ws' that is not"),
            ("an_unknown_key_in_a_workspace", policy(ws={**entries({"tool": "a"}), "also": "x"}),
             "has a key 'ws' that is not"),
            ("a_list_for_build_only", policy(ws=entries(["tool"])), "is missing or no object"),
            ("a_list_for_an_entry", policy(ws=entries({"tool": ["a"]})), "gives 'tool' neither"),
            ("a_top_key_with_a_text_value", '{"build-only-licences": {}, "$schema": "x"}',
             "a key '$schema'"),
            ("a_surrogate_in_a_pattern", policy(ws=entries({"to\ud800": "a"})),
             "has the key 'to\\ud800', with"),
            ("a_surrogate_in_a_reason", policy(ws=entries({"tool": "a \udfff"})),
             "gives 'tool' a text"),
            ("a_del_in_a_pattern", '{"to\x7f": 1}', "has the key 'to\\x7f', with"),
            ("a_del_in_a_reason", '{"tool": "a \x7f"}', "gives 'tool' a text"),
            ("null_licences", '{"build-only-licences": null}', "is missing or no object"),
            ("a_null_licence_reason", policy({"MPL-2.0": None}, ws=entries({})),
             "gives 'MPL-2.0' no reason"),
            ("a_blank_reason", policy(ws=entries({"tool": "  "})), "gives 'tool' no reason"),
            ("an_entry_without_a_reason", policy(ws=entries({"tool": {"wide": "w"}})),
             "gives 'tool' neither"),
            ("an_empty_workspace", policy(ws={}), "has a key 'ws' that is not"),
            ("a_number_past_the_limit", '{"ws": ' + "1" * 5000 + "}",
             "is not JSON (Exceeds the limit"),
            ("a_file_that_is_no_json", '{\n  "ws": x\n}\n', "is not JSON (line 2:"),
            ("a_file_that_nests_too_deeply", "[" * 1_000_000, "nests too deeply"),
        ):
            lay_out({POLICY: text})
            run(f"{case}_fails", 1, says)
        lay_out()
        (tree / POLICY).write_bytes(good.encode("utf-16"))
        run("a_file_that_is_not_utf_8_fails", 1, f"{POLICY} is not JSON")
        (tree / POLICY).write_bytes(b"\xef\xbb\xbf" + good.encode("utf-8"))
        run("a_file_with_a_bom_fails", 1, f"{POLICY} is not JSON (line 1:")
        (tree / POLICY).write_bytes(good.encode("utf-8").replace(b"a build", b"a \xff"))
        run("a_byte_that_is_no_utf_8_fails", 1, "can't decode")
        lay_out({LOCK: None})
        run("a_missing_lockfile_fails", 1, "ws/package-lock.json cannot be read")
        lay_out({LOCK: "{"})
        run("a_lockfile_that_is_no_json_fails", 1, "ws/package-lock.json is not JSON, " + unread)
        lay_out({LOCK: json.dumps({"lockfileVersion": 1, "dependencies": {}})})
        run("an_old_lockfile_fails", 1, "has no lockfileVersion 2 or 3")
        lay_out({LOCK: json.dumps({"lockfileVersion": 3, "packages": {
            "node_modules/x": {"link": True, "resolved": "../x"}}})})
        run("a_linked_package_fails", 1, "links node_modules/x to another folder")
        lay_out({LOCK: json.dumps({"lockfileVersion": 3, "packages": {
            "lib/x": {"license": "MIT"}}})})
        run("a_package_outside_node_modules_fails", 1, "'lib/x', which is no package folder")
        lay_out({MAP: None})
        run("a_build_without_maps_fails", 1, "wrote no source map")
        lay_out({MAP: "not a map"})
        run("a_map_that_is_no_json_fails", 1, "the source map assets/a.js.map is not JSON")
        lay_out({MAP: json.dumps({"sources": "src/main.ts"})})
        run("a_map_without_a_list_of_sources_fails", 1, "has no list of sources")
        lay_out({MAP: json.dumps({"sources": ["../../elsewhere/x.js"]})})
        run("maps_whose_paths_lead_nowhere_fail", 1, "name no file in the workspace")
        lay_out({"deny.toml": '[licenses]\nallow = []\n'})
        run("an_empty_deny_list_fails", 1, "deny.toml has no [licenses] allow list")
        lay_out({POLICY: policy({"MPL-2.0": " "}, ws=entries({}))})
        run("a_licence_without_a_reason_fails", 1, "gives 'MPL-2.0' no reason")
        lay_out({POLICY: policy(ws={"buildonly": {"tool": "a tool"}})})
        run("a_misspelt_table_fails", 1, "a key 'ws' that is not <workspace>.build-only")
        lay_out()
        run("a_workspace_name_that_is_a_path_fails", 1, "is no workspace name", "../ws")
    return failures


def self_test() -> None:
    failures = rule_failures() + program_failures()
    if failures:
        sys.exit("\n".join(failures))
    print("npm licence rules hold.")


def main() -> None:
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif len(sys.argv) == 3:
        check(ROOT, sys.argv[1], Path(sys.argv[2]))
    else:
        sys.exit("usage: python3 scripts/check-npm-licences.py [--self-test | <workspace> <maps>]")


if __name__ == "__main__":
    main()
