#!/usr/bin/env python3
"""Name each test of a run that took longer than a test may (docs/testing.md, "How long a test may take").

    python3 scripts/slow-tests.py <report>      judge the run that wrote this report (the gate's part `test`)
    python3 scripts/slow-tests.py --self-test   check the rules below against fixed cases (gate hygiene)

The gate calls this when nextest has run the tests, also when one was red. So a report that is missing, broken or
without a test always makes the run red. Whether a slow test does depends on what started the run (`EVENTS`): only a
scheduled run is red for one. Elsewhere it is a note, because the machine may have been slow, and not the change.
GitHub shows only the first ten notes of a step. So the longest test comes first, and the summary of the run has all.
"""

from __future__ import annotations

import itertools
import os
import re
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

from nextest_report import GOOD, Unusable, results_of
from tests_at_once import cores

ROOT = Path(__file__).resolve().parent.parent
# In seconds. A test that took just this long is not slow.
LIMIT = 60
# By GITHUB_EVENT_NAME: how a line about a slow test begins, and the exit code for one.
EVENTS = {
    "schedule": ("::error::", 1),
    "pull_request": ("::warning::", 0),
    "push": ("::warning::", 0),
    # By hand, also the ARM64 run before a release.
    "workflow_dispatch": ("::warning::", 0),
}
# On a person's machine, or for an event that is not in the table.
ELSEWHERE = ("", 0)


def one_line(text: str) -> str:
    """The text as GitHub wants it in a workflow command, so that nothing in it can end the line and begin another
    command. A test of Rust has none of these signs in its name."""
    return text.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")


def judge(report: Path) -> int:
    """Says which tests were slow, and gives the exit code."""
    event, summary = os.environ.get("GITHUB_EVENT_NAME"), os.environ.get("GITHUB_STEP_SUMMARY")
    begins, status = EVENTS.get(event, ELSEWHERE)
    try:
        results, why = results_of(report), "the report of nextest names no test"
    except Unusable as error:
        results, why = [], str(error)
    if not results:
        print(f"{'::error::' if event in EVENTS else 'FAIL: '}{one_line(why)}. Nothing says how long the tests took.")
        return 1
    slow = sorted((one for one in results if one.seconds > LIMIT), key=lambda one: -one.seconds)
    if not slow:
        print(f"No test took longer than {LIMIT} s.")
        return 0
    lines = [one_line(f"Slow test, {one.seconds} s of at most {LIMIT} s: {one.binary} {one.test}") for one in slow]
    print("\n".join(begins + line for line in lines))
    if summary:
        with open(summary, "a", encoding="utf-8") as file:
            file.write("\n".join([f"\n## Tests that took longer than {LIMIT} s\n", "```text", *lines, "```", ""]))
    return status


# Stands for cargo: it says that nextest starts, writes the report of the case, if there is one, and ends as it says.
STAND_IN = """#!/usr/bin/env bash
echo "$*" >> asked
case "$*" in nextest* | 'llvm-cov nextest'*) echo "nextest starts" ;; *) exit "$DOCTESTS" ;; esac
printf '%s' "${NEXTEST_TEST_THREADS-not set}" > at-once
[ -z "$REPORT" ] || printf '%s' "$REPORT" > target/nextest/ci/junit.xml
exit "$NEXTEST"
"""
# What the gate asks cargo for.
TESTS, DOCTESTS = "nextest run --workspace --locked --profile ci --no-tests=fail", "test --workspace --doc --locked"


def report_of(passed: str = "0.002", panicked: str = "0.003", ended: str = "1.455", name: str = "passes") -> str:
    """The good report of nextest_report.py, which came from nextest itself, as the profile `ci` writes it: with the
    time of a green test, of one that panicked and of one that nextest ended, and the name of the green one."""
    text = GOOD.replace("@stress-0", "").replace("@stress-12", "").replace("test abort", "test timeout")
    for old, new in {"0.002": passed, "0.003": panicked, "1.455": ended}.items():
        text = text.replace(f'time="{old}"', f'time="{new}"')
    return text.replace("passes", name)


def self_test() -> None:
    failures = []

    def expect(case: str, got: object, want: object) -> None:
        if got != want:
            failures.append(f"FAIL: slow-tests {case}: want {want!r}, got {got!r}")

    # The profile `repeat` takes whatever `ci` has here and it has not.
    with (ROOT / ".config/nextest.toml").open("rb") as file:
        table = tomllib.load(file)["profile"]["ci"].get("junit")
    expect("the_gate_gets_a_report_and_no_output", table, {"path": "junit.xml", "store-failure-output": False})

    with tempfile.TemporaryDirectory() as folder:
        # The gate's part `test` in a tree of its own, with the stand-in.
        tree = Path(folder).resolve()
        report, summary, asked = tree / "target/nextest/ci/junit.xml", tree / "summary", tree / "asked"
        for made in (report.parent, tree / "bin", tree / "scripts", tree / ".agents"):
            made.mkdir(parents=True)
        modules = ("scripts/nextest_report.py", "scripts/tests_at_once.py")
        for name in (".agents/gate.sh", "scripts/slow-tests.py", *modules):
            (tree / name).write_bytes((ROOT / name).read_bytes())
        (tree / "bin/cargo").write_text(STAND_IN)
        (tree / "bin/cargo").chmod(0o755)
        # The run that this is a part of has an event, a summary and a number of its own, and no case may see them.
        own = ("GITHUB_", "NEXTEST_TEST_THREADS")
        outside = {name: value for name, value in os.environ.items() if not name.startswith(own)}
        # Bash would complain about a language that this system does not have.
        outside |= {"PATH": f"{tree / 'bin'}{os.pathsep}{os.environ['PATH']}", "LC_ALL": "C"}

        command = ["bash", str(tree / ".agents/gate.sh"), "test"]
        pipes = {"stdout": subprocess.PIPE, "stderr": subprocess.STDOUT, "text": True}
        # How many tests run at once, and the origin of the number, when no person has set it.
        worked_out = (str(3 * cores()), f"worked out for {cores()} core(s)")

        def gate(
            case: str, want: int, lines: list[str], text: str, event: str | None, nextest: int = 0, doctests: int = 0
        ) -> None:
            """Runs the part `test`, and expects its exit code and every line that it prints about the tests."""
            # Of an earlier run.
            report.write_text(report_of("99.9"), encoding="utf-8")
            summary.write_text("Commit under test\n")
            asked.unlink(missing_ok=True)
            environment = outside | {"REPORT": text, "NEXTEST": str(nextest), "DOCTESTS": str(doctests)}
            if event is not None:
                environment |= {"GITHUB_EVENT_NAME": event, "GITHUB_STEP_SUMMARY": str(summary)}
            at_once, origin = worked_out
            if "NEXTEST_TEST_THREADS" in outside:
                at_once, origin = outside["NEXTEST_TEST_THREADS"], "set by a person in NEXTEST_TEST_THREADS"
            begins = [f"gate: tests at once: '{at_once}', {origin}", "nextest starts"]
            done = subprocess.run(command, env=environment, **pipes)
            # Without what a green gate says at its end, and the words of Python and the system for a broken report.
            said = [line for line in done.stdout.splitlines() if not line.startswith(("As root:", "Not ", "Gate OK"))]
            said = [re.sub(r" \(.*\)", "", line) for line in said]
            expect(case, (done.returncode, said), (want, [*begins, *lines]))
            expect(f"{case}, and how many at once", (tree / "at-once").read_text(), at_once)
            # The doctests run when nextest was green, and only then.
            expected = [TESTS, DOCTESTS] if nextest == 0 else [TESTS]
            expect(f"{case}, and what ran", asked.read_text().splitlines(), expected)
            named = [line[line.index("Slow test") :] for line in lines if "Slow test" in line]
            listed = ["", "## Tests that took longer than 60 s", "", "```text", *named, "```"]
            has = ["Commit under test", *(listed if named and event is not None else [])]
            expect(f"{case}, and its summary", summary.read_text().splitlines(), has)

        quiet, none = report_of(), "No test took longer than 60 s."
        broken = {
            "no_report": ("", "is missing"),
            "a_report_cut_off": (quiet.removesuffix("</testsuites>\n"), "is cut off"),
            "a_report_without_a_test": ("<testsuites/>", "names no test"),
            # The reader gives this time in its reason. Not escaped, it would be two lines.
            "a_time_with_a_new_line": (report_of("-1&#10;"), "has something that nextest does not write"),
        }
        # How a line about a slow test begins, the exit code for one, and how a line about a broken report begins.
        for event, (begins, status, fails) in {
            "schedule": ("::error::", 1, "::error::"),
            "pull_request": ("::warning::", 0, "::error::"),
            "push": ("::warning::", 0, "::error::"),
            "workflow_dispatch": ("::warning::", 0, "::error::"),
            None: ("", 0, "FAIL: "),
            "merge_group": ("", 0, "FAIL: "),
        }.items():
            slow = [f"{begins}Slow test, 60.1 s of at most 60 s: lamp tests::passes"]
            gate(f"a_slow_test_on_{event}", status, slow, report_of("60.1"), event)
            for case, (text, why) in broken.items():
                line = f"{fails}the report of nextest {why}. Nothing says how long the tests took."
                gate(f"{case}_on_{event}", 1, [line], text, event)

        just_over = ["::error::Slow test, 60.001 s of at most 60 s: lamp tests::panics"]
        gate("a_test_of_just_the_limit_is_not_slow", 1, just_over, report_of("60.000", "60.001"), "schedule")
        three = [
            "::error::Slow test, 120.01 s of at most 60 s: lamp::walk waits",
            "::error::Slow test, 90.25 s of at most 60 s: lamp tests::passes",
            "::error::Slow test, 61.5 s of at most 60 s: lamp tests::panics",
        ]
        red_ones = report_of("90.250", "61.500", "120.010")
        gate("red_tests_are_named_too_and_the_longest_first", 100, three, red_ones, "schedule", nextest=100)
        # GitHub shows a note for ten of these, so the log and the summary have to have all.
        row = next(line for line in report_of("61.5").splitlines() if "passes" in line)
        rows = [row.replace("passes", f"number_{at}").replace("61.5", f"{61 + at}.5") for at in range(12)]
        many = [f"::warning::Slow test, {61 + at}.5 s of at most 60 s: lamp tests::number_{at}" for at in range(12)]
        twelve = report_of("61.5").replace(row, "\n".join(rows))
        gate("more_slow_tests_than_github_shows", 0, many[::-1], twelve, "pull_request")
        odd = ["::warning::Slow test, 61.5 s of at most 60 s: lamp tests::a%250Ab%0A::error::c%0Dd"]
        gate("a_name_begins_no_command", 0, odd, report_of("61.5", name="a%0Ab&#10;::error::c&#13;d"), "push")

        # Green only when all three are. nextest speaks first, then the doctests.
        named = ["::error::Slow test, 61.5 s of at most 60 s: lamp tests::passes"]
        for nextest, doctests, slow in itertools.product((0, 100), (0, 101), (False, True)):
            text, lines = (report_of("61.5"), named) if slow else (quiet, [none])
            status = nextest or doctests or int(slow)
            case = f"nextest_{nextest}_doctests_{doctests}_slow_{slow}"
            gate(case, status, lines, text, "schedule", nextest, doctests)
        # It ran no test and has said why, so nobody asks for a report.
        for case, status in {"the_build_failed": 101, "a_wrong_configuration": 96, "no_test_matches": 4}.items():
            gate(case, status, [], "", "schedule", nextest=status)

        for case, at_once in {"a_number": "5", "a_text": "abc", "an_empty_text": ""}.items():
            outside["NEXTEST_TEST_THREADS"] = at_once
            gate(f"{case}_that_a_person_set", 0, [none], quiet, None)
        del outside["NEXTEST_TEST_THREADS"]
        if hasattr(os, "sched_setaffinity"):
            # As `taskset` does it. What this starts from here on is held to the one core too.
            os.sched_setaffinity(0, {min(os.sched_getaffinity(0))})
            worked_out = ("3", "worked out for 1 core(s)")
            gate("held_to_one_core", 0, [none], quiet, None)

        # The part `coverage`, which also calls two scripts that matter nothing here.
        for name in ("check-crate-graph.py", "coverage-table.py"):
            (tree / "scripts" / name).write_text("print('lamp')")
        for old in (asked, tree / "at-once"):
            old.unlink()
        environment = outside | {"REPORT": "", "NEXTEST": "0", "DOCTESTS": "0"}
        done = subprocess.run([*command[:2], "coverage"], env=environment, **pipes)
        says = [f"gate: tests at once: '{worked_out[0]}', {worked_out[1]}", "nextest starts", "lamp"]
        expect("coverage_says_the_number_too", (done.returncode, done.stdout.splitlines()), (0, says))
        expect("coverage_runs_as_many_at_once", (tree / "at-once").read_text(), worked_out[0])
        expect("coverage_has_no_flag_for_it", "--test-threads" in asked.read_text(), False)

        no_numbers = {"raise SystemExit(7)": 7, "print(12)": 1, "print(12, 4, 1)": 1, "print('x 4')": 1}
        for script, status in no_numbers.items():
            asked.unlink(missing_ok=True)
            (tree / "scripts/tests_at_once.py").write_text(script)
            failed = subprocess.run(command, env=outside, capture_output=True).returncode
            expect(f"no_test_runs_after_{script}", (failed, asked.exists()), (status, False))
    if failures:
        sys.exit("\n".join(failures))
    print("Rules for slow tests hold.")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif len(sys.argv) != 2 or sys.argv[1].startswith("-"):
        sys.exit("usage: python3 scripts/slow-tests.py <report> | --self-test")
    else:
        sys.exit(judge(Path(sys.argv[1])))
