#!/usr/bin/env python3
"""Print the line and region coverage of each crate as a Markdown table.

    python3 scripts/coverage-table.py <report> <crate>...   the crates named (gate coverage)
    python3 scripts/coverage-table.py --self-test           check the rules below against fixed
                                                            cases (gate hygiene)

The report is what `cargo llvm-cov report --json --summary-only` writes. docs/testing.md, "Coverage",
says how to read the table. It measures and judges nothing: no number in it is a failure.

- A file belongs to the crate whose folder holds it, found through the members of the root
  Cargo.toml. A file outside every crate counts in a row of its own, which does not say its path.
- Every crate named has a row, and so has every other crate with a file in the report, so the rows
  always add up to the total.
- A crate with no file in the report says so. One with nothing to count, 0 of 0, has no percentage.
- A percentage is rounded down, so 100.0 % means every one.
- A line under the table says what its numbers leave out.

A report that is missing, empty, cut off or of another shape, that measured no file, or whose files
do not add up to its own totals is a failure, and prints no table. So is a crate that is no member.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

KINDS = ("lines", "regions")
OUTSIDE = "outside every crate"
HEADER = [
    "| Crate | Lines covered | | Regions covered | |",
    "| :--- | ---: | ---: | ---: | ---: |",
]
NOTE = (
    "Lines and regions, not branches. Left out: doctests, processes that their test killed, and code "
    'for other systems than this one. How to read it: docs/testing.md, "Coverage".'
)
# For each kind, how many are covered and how many there are.
Counts = dict[str, tuple[int, int]]


class Unusable(Exception):
    """Why there is no table to print."""


def members(root: Path) -> dict[Path, str]:
    """The folder of each workspace member, and the name of the crate in it."""
    try:
        found = {}
        manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
        for pattern in manifest["workspace"]["members"]:
            for path in root.glob(f"{pattern}/Cargo.toml"):
                found[path.parent] = tomllib.loads(path.read_text(encoding="utf-8"))["package"]["name"]
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError, KeyError, TypeError) as error:
        raise Unusable(f"the workspace's crates cannot be read: {error!r}") from error
    if not found:
        raise Unusable("the workspace has no crates")
    return found


def counts(summary: dict) -> Counts:
    """The two numbers of each kind in one summary of the report."""
    read = {}
    for kind in KINDS:
        covered, count = summary[kind]["covered"], summary[kind]["count"]
        if type(covered) is not int or type(count) is not int or not 0 <= covered <= count:
            raise Unusable(f"the report says {covered!r} of {count!r} {kind}")
        read[kind] = (covered, count)
    return read


def added(parts: list[Counts]) -> Counts:
    return {
        kind: (sum(part[kind][0] for part in parts), sum(part[kind][1] for part in parts))
        for kind in KINDS
    }


def measured(report: Path, root: Path, crates: dict[Path, str]) -> dict[str, list[Counts]]:
    """The counts of every file in the report, by the crate that holds the file."""
    by_crate: dict[str, list[Counts]] = {}
    try:
        [export] = json.loads(report.read_text(encoding="utf-8"))["data"]
        for file in export["files"]:
            # The real path: a checkout may be reached through a link.
            path = Path(os.path.realpath(root / file["filename"]))
            name = next((crates[folder] for folder in path.parents if folder in crates), OUTSIDE)
            by_crate.setdefault(name, []).append(counts(file["summary"]))
        totals = counts(export["totals"])
    except (OSError, ValueError, KeyError, TypeError) as error:
        raise Unusable(f"the report cannot be read: {error!r}") from error
    if not by_crate:
        raise Unusable("the report measured no file")
    if totals != added([part for parts in by_crate.values() for part in parts]):
        raise Unusable("the files in the report do not add up to its totals")
    return by_crate


def row(name: str, parts: list[Counts]) -> str:
    """One row. No file measured, and nothing to count in the files, are never a percentage."""
    if not parts:
        return f"| {name} | no file measured | | no file measured | |"
    cells = [name]
    for covered, count in added(parts).values():
        tenths = covered * 1000 // count if count else 0
        cells += [
            f"{covered} of {count}",
            f"{tenths // 10}.{tenths % 10} %" if count else "nothing to cover",
        ]
    return f"| {' | '.join(cells)} |"


def table(report: Path, root: Path, named: list[str]) -> str:
    """The table for the crates named, in the order of their names, and what it leaves out."""
    crates = members(root)
    unknown = sorted(set(named) - set(crates.values()))
    if unknown:
        raise Unusable(f"no crate of this workspace is named {', '.join(unknown)}")
    by_crate = measured(report, root, crates)
    outside = by_crate.pop(OUTSIDE, [])
    rows = [row(name, by_crate.get(name, [])) for name in sorted({*named, *by_crate})]
    if outside:
        rows.append(row(OUTSIDE, outside))
    every_file = [part for parts in by_crate.values() for part in parts] + outside
    return "\n".join([*HEADER, *rows, row("**Total**", every_file), "", NOTE])


def file_of(path: str, lines: tuple, regions: tuple) -> dict:
    """One file as the report gives it, with other numbers beside the ones the table reads."""
    summary = {
        kind: {"covered": covered, "count": count, "percent": 1.5}
        for kind, (covered, count) in (("lines", lines), ("regions", regions))
    }
    return {"filename": path, "summary": summary | {"functions": {"count": 9, "covered": 1}}}


def report_of(*files: dict) -> dict:
    """A whole report of the files, with the totals the tool adds up itself."""
    totals = {
        kind: {
            key: sum(file["summary"][kind][key] for file in files) for key in ("covered", "count")
        }
        for kind in KINDS
    }
    return {"data": [{"files": list(files), "totals": totals}], "version": "3.1.0"}


def self_test() -> None:
    failures = [
        f"FAIL: coverage-table the_note_under_the_table: it does not name {left_out!r}"
        for left_out in ("branches", "doctests", "killed", "other systems", "docs/testing.md")
        if left_out not in NOTE
    ]
    with tempfile.TemporaryDirectory() as folder:
        # The whole program, started in another folder than the root of its tree. The tree's own path
        # has no link in it, wherever the temporary folder is, and `link` is another way to it.
        tree = Path(folder).resolve() / "tree"
        program = tree / "scripts" / "coverage-table.py"
        program.parent.mkdir(parents=True)
        program.write_bytes(Path(__file__).read_bytes())
        manifest = tree / "Cargo.toml"
        # The path of `lamp` begins with the path of `la`, which is found first. `bench` is not in
        # crates/, and its folder has another name.
        manifest.write_text('[workspace]\nmembers = ["crates/la", "crates/*", "bench/crates/*"]\n')
        for path, name in (("crates/la", "la"), ("crates/lamp", "lamp"), ("bench/crates/b", "bench")):
            (tree / path).mkdir(parents=True)
            (tree / path / "Cargo.toml").write_text(f'[package]\nname = "{name}"\n')
        report = Path(folder, "report.json")
        link = tree.with_name("link")
        link.symlink_to(tree, target_is_directory=True)

        def run(
            name: str, text: str | None, want: list[str] | str, *named: str, program: Path = program
        ) -> None:
            """Want the rows below the header, or a failure that says the text and prints no table."""
            report.unlink(missing_ok=True)
            if text is not None:
                report.write_text(text)
            command = [sys.executable, program, report, *(named or ("lamp", "la", "bench"))]
            done = subprocess.run(command, cwd=folder, capture_output=True, text=True)
            if isinstance(want, str):
                good = done.returncode == 1 and not done.stdout and f"FAIL: {want}" in done.stderr
            else:
                shown = [*HEADER, *want, "", NOTE]
                good = done.returncode == 0 and done.stdout.splitlines() == shown
            if not good:
                failures.append(
                    f"FAIL: coverage-table {name}: want {want!r}, got status {done.returncode}: "
                    f"{done.stdout}{done.stderr}"
                )

        la = file_of(f"{tree}/crates/la/src/lib.rs", (9, 10), (19, 20))
        deeper = file_of(f"{tree}/crates/la/src/a/b.rs", (0, 30), (1, 40))
        lamp = file_of(f"{tree}/crates/lamp/src/lib.rs", (1999, 2000), (7, 7))
        bench = file_of(f"{tree}/bench/crates/b/src/main.rs", (1, 3), (2, 3))
        untested = file_of(f"{tree}/crates/lamp/src/lib.rs", (0, 12), (0, 5))
        hollow = file_of(f"{tree}/crates/lamp/src/lib.rs", (0, 0), (0, 0))
        stray = file_of("/elsewhere/crates/la/src/lib.rs", (4, 5), (0, 1))
        la_row = "| la | 9 of 10 | 90.0 % | 19 of 20 | 95.0 % |"
        no_bench = "| bench | no file measured | | no file measured | |"
        no_lamp = "| lamp | no file measured | | no file measured | |"
        whole = [
            "| bench | 1 of 3 | 33.3 % | 2 of 3 | 66.6 % |",
            "| la | 9 of 40 | 22.5 % | 20 of 60 | 33.3 % |",
            "| lamp | 1999 of 2000 | 99.9 % | 7 of 7 | 100.0 % |",
            "| **Total** | 2009 of 2043 | 98.3 % | 29 of 70 | 41.4 % |",
        ]
        run("a_row_for_every_crate_and_a_total", json.dumps(report_of(la, deeper, lamp, bench)), whole)
        reversed_ = json.dumps(report_of(bench, lamp, deeper, la))
        run("the_order_of_the_files_changes_nothing", reversed_, whole)
        run(
            "a_crate_without_tests_is_at_zero",
            json.dumps(report_of(la, untested)),
            [
                no_bench,
                la_row,
                "| lamp | 0 of 12 | 0.0 % | 0 of 5 | 0.0 % |",
                "| **Total** | 9 of 22 | 40.9 % | 19 of 25 | 76.0 % |",
            ],
        )
        la_total = "| **Total** | 9 of 10 | 90.0 % | 19 of 20 | 95.0 % |"
        only_la = json.dumps(report_of(la))
        run("a_crate_with_no_file_says_so", only_la, [no_bench, la_row, no_lamp, la_total])
        nothing = "0 of 0 | nothing to cover"
        run(
            "a_crate_with_nothing_to_count_has_no_percentage",
            json.dumps(report_of(la, hollow)),
            [no_bench, la_row, f"| lamp | {nothing} | {nothing} |", la_total],
        )
        run(
            "a_file_outside_every_crate_has_a_row_without_its_path",
            json.dumps(report_of(la, stray)),
            [
                no_bench,
                la_row,
                no_lamp,
                "| outside every crate | 4 of 5 | 80.0 % | 0 of 1 | 0.0 % |",
                "| **Total** | 13 of 15 | 86.6 % | 19 of 21 | 90.4 % |",
            ],
        )
        relative = json.dumps(report_of(file_of("crates/la/src/lib.rs", (9, 10), (19, 20))))
        run("a_path_from_the_root_of_the_tree", relative, [la_row, la_total], "la")
        linked = json.dumps(report_of(file_of(f"{link}/crates/la/src/lib.rs", (9, 10), (19, 20))))
        run("a_report_made_through_a_link_to_the_tree", linked, [la_row, la_total], "la")
        through = link / "scripts" / program.name
        run("a_program_started_through_a_link", only_la, [la_row, la_total], "la", program=through)
        run("only_the_crates_named", only_la, [la_row, la_total], "la", "la")
        run("a_named_crate_with_no_file", only_la, [la_row, no_lamp, la_total], "lamp", "la")
        run("another_crate_in_the_report_is_not_dropped", reversed_, whole, "la")
        run("a_name_that_is_no_crate", only_la, "no crate of this workspace is named l", "la", "l")

        unread = "the report cannot be read"
        run("no_report", None, unread)
        run("an_empty_report", "", unread)
        run("a_report_cut_off", only_la[: len(only_la) // 2], unread)
        run("a_report_that_is_a_list", "[]", unread)
        run("a_report_without_data", "{}", unread)
        run("a_report_with_an_empty_export", '{"data": []}', unread)
        run("a_report_without_totals", '{"data": [{"files": []}]}', unread)
        run("a_report_that_measured_no_file", json.dumps(report_of()), "the report measured no file")
        for name, lines in {
            "more_covered_than_there_are": (11, 10),
            "a_negative_count": (-1, 10),
            "a_fraction": (0.5, 10),
        }.items():
            wrong = json.dumps(report_of(file_of("crates/la/src/lib.rs", lines, (1, 1))))
            run(name, wrong, f"the report says {lines[0]} of {lines[1]} lines")
        short = report_of(la, lamp)
        short["data"][0]["files"].pop()
        run("a_file_missing_from_the_report", json.dumps(short), "the files in the report do not add")
        for kind in KINDS:
            off = report_of(la)
            off["data"][0]["totals"][kind]["count"] += 1
            wrong = "the files in the report do not add"
            run(f"only_the_total_of_the_{kind}_disagrees", json.dumps(off), wrong)
        for name, arguments in {"no_crate_named": [report], "nothing_named": []}.items():
            command = [sys.executable, program, *arguments]
            done = subprocess.run(command, capture_output=True, text=True)
            if done.returncode != 1 or done.stdout or not done.stderr.startswith("usage: "):
                failures.append(f"FAIL: coverage-table {name}: {done.stdout}{done.stderr}")
        for name, text in {"a_manifest_cut_off": "[workspace", "a_tree_of_no_workspace": ""}.items():
            manifest.write_text(text)
            run(name, only_la, "the workspace's crates cannot be read")
        manifest.write_text('[workspace]\nmembers = ["none/*"]\n')
        run("a_workspace_without_crates", only_la, "the workspace has no crates")
    if failures:
        sys.exit("\n".join(failures))
    print("Coverage table rules hold.")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif len(sys.argv) < 3 or sys.argv[1].startswith("-"):
        sys.exit("usage: python3 scripts/coverage-table.py <report> <crate>... | --self-test")
    else:
        try:
            print(table(Path(sys.argv[1]), Path(__file__).resolve().parents[1], sys.argv[2:]))
        except Unusable as why:
            sys.exit(f"FAIL: {why}. There is no coverage table.")
