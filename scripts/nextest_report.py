#!/usr/bin/env python3
"""The report that nextest writes (`junit` in .config/nextest.toml), read within bounds.

    python3 scripts/nextest_report.py    check its cases (gate hygiene, in the self-test of repeat-tests.py)

repeat-tests.py and slow-tests.py import `results_of`. The report has one <testsuite> for each test binary and round,
named `<binary>@stress-<round>` in a stress run, and one <testcase> for each test that ran in it. A test that failed
has a <failure>, and one that only left a handle behind an <error>. A test that did not begin is not in it, and
neither is an ignored one.

A test may print anything, and nextest puts what a red one printed into the report. So whatever is not as nextest
0.9.154 writes it is refused, each with a reason of its own (`Reason`): no result is better than a wrong one. That
holds for a retried test too, because no profile of this repository retries one.
"""

from __future__ import annotations

import sys
import tempfile
from datetime import datetime
from enum import Enum
from pathlib import Path
from typing import NamedTuple
from xml.parsers import expat

# A round of the whole workspace is less than 1 MB.
LIMIT = 64 * 1024 * 1024
# What nextest writes in each element. Whatever has no entry here holds text alone.
FAULTS = ("failure", "error")
CHILDREN = {
    "": ("testsuites",),
    "testsuites": ("testsuite",),
    "testsuite": ("testcase",),
    "testcase": (*FAULTS, "system-out", "system-err"),
}


class Reason(Enum):
    """Why a report gives no result."""

    MISSING = "is missing"
    CUT_OFF = "is cut off"
    TOO_LARGE = "is over its bound"
    TOO_DEEP = "is nested deeper than nextest nests"
    DOCTYPE = "has a DOCTYPE"
    NOT_XML = "is not XML"
    UNKNOWN = "has something that nextest does not write"


class Unusable(Exception):
    """A report that gives no result, with its `reason`."""

    def __init__(self, reason: Reason, detail: str = "") -> None:
        super().__init__(f"the report of nextest {reason.value}{detail and f' ({detail[:200]})'}")
        self.reason = reason


class Result(NamedTuple):
    """One run of one test."""

    binary: str
    test: str
    # Counted from 0, or None when the tests ran once and not in rounds.
    round: int | None
    # When it ended, in seconds since 1970. nextest gives the start and the length, each to a millisecond.
    ended: float
    seconds: float
    # What nextest calls the fault of a red test, such as "test timeout". None for a green one.
    fault: str | None
    # The panic or error that nextest found in what a red test printed, or the signal that ended it. None when nextest
    # found nothing, as for one that only ran into the time limit.
    message: str | None = None


def results_of(report: Path, limit: int = LIMIT) -> list[Result]:
    """Every run of a test in the report, or `Unusable`. It reads at most `limit` bytes."""
    results: list[Result] = []
    inside = [""]
    suite: tuple[str, int | None] = ("", None)

    def begins(name: str, attributes: dict[str, str]) -> None:
        nonlocal suite
        if inside[-1] not in CHILDREN:
            raise Unusable(Reason.TOO_DEEP, f"<{name}> in <{inside[-1]}>")
        if name not in CHILDREN[inside[-1]]:
            raise Unusable(Reason.UNKNOWN, f"<{name}> in <{inside[-1]}>")
        inside.append(name)
        try:
            if name == "testsuite":
                binary, at, number = attributes["name"].rpartition("@stress-")
                suite = (binary, int(number)) if at else (number, None)
            elif name == "testcase":
                began, seconds = datetime.fromisoformat(attributes["timestamp"]), float(attributes["time"])
                if began.tzinfo is None or not 0 <= seconds < 1e9:
                    raise ValueError(f"{attributes['timestamp']} and {attributes['time']}")
                ended = began.timestamp() + seconds
                results.append(Result(suite[0], attributes["name"], suite[1], ended, seconds, None))
            elif name in FAULTS:
                results[-1] = results[-1]._replace(fault=attributes["type"], message=attributes.get("message"))
        except (KeyError, ValueError) as error:
            raise Unusable(Reason.UNKNOWN, f"<{name}>: {error}") from error

    def refuse_doctype(*_: object) -> None:
        raise Unusable(Reason.DOCTYPE)

    # nextest writes UTF-8. An encoding that the report declares would be looked up, and can raise anything.
    parser = expat.ParserCreate("UTF-8")
    parser.StartElementHandler = begins
    parser.EndElementHandler = lambda _: inside.pop()
    parser.StartDoctypeDeclHandler = refuse_doctype
    left, ends = limit, False
    try:
        with report.open("rb") as file:
            while not ends:
                # One byte more than is allowed, so that a report of just the bound is not refused.
                piece = file.read(min(65536, left + 1))
                left, ends = left - len(piece), not piece
                if left < 0:
                    raise Unusable(Reason.TOO_LARGE, f"{limit} bytes")
                parser.Parse(piece, ends)
    except OSError as error:
        raise Unusable(Reason.MISSING, error.strerror or "") from error
    except expat.ExpatError as error:
        raise Unusable(Reason.CUT_OFF if ends else Reason.NOT_XML, str(error)) from error
    return results


# Made from a report that nextest 0.9.154 wrote for a small crate: a test that passed, one that panicked, one that left
# a process behind, and one that a stop of nextest ended.
GOOD = """\
<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="nextest-run" tests="4" skipped="0" failures="2" errors="1" timestamp="2027-01-01T03:56:42.934+00:00" time="4.458">
    <testsuite name="lamp@stress-0" tests="3" skipped="0" errors="1" failures="1">
        <testcase name="tests::passes" classname="lamp" timestamp="2027-01-01T03:56:42.934+00:00" time="0.002"/>
        <testcase name="tests::panics" classname="lamp" timestamp="2027-01-01T03:56:42.934+00:00" time="0.003">
            <failure message="panicked at src/lib.rs:5:27" type="test failure with exit code 101">one &lt;tag&gt;</failure>
            <system-out>
running 1 test
</system-out>
            <system-err></system-err>
        </testcase>
        <testcase name="tests::leaks" classname="lamp" timestamp="2027-01-01T03:56:42.934+00:00" time="0.504">
            <error type="test exited with code 0, but leaked handles so was marked failed"/>
        </testcase>
    </testsuite>
    <testsuite name="lamp::walk@stress-12" tests="1" skipped="0" errors="0" failures="1">
        <testcase name="waits" classname="lamp::walk" timestamp="2027-01-01T05:56:45.937+02:00" time="1.455">
            <failure message="process aborted with signal 15 (SIGTERM)" type="test abort">process aborted</failure>
        </testcase>
    </testsuite>
</testsuites>
"""
FIRST = datetime.fromisoformat("2027-01-01T03:56:42.934+00:00").timestamp()
IN_IT = [
    Result("lamp", "tests::passes", 0, FIRST + 0.002, 0.002, None),
    Result("lamp", "tests::panics", 0, FIRST + 0.003, 0.003, "test failure with exit code 101", "panicked at src/lib.rs:5:27"),
    Result(
        "lamp",
        "tests::leaks",
        0,
        FIRST + 0.504,
        0.504,
        "test exited with code 0, but leaked handles so was marked failed",
    ),
    Result(
        "lamp::walk",
        "waits",
        12,
        FIRST + 3.003 + 1.455,
        1.455,
        "test abort",
        "process aborted with signal 15 (SIGTERM)",
    ),
]
# Each replaces one text of the good report, and names why the report is refused.
CASES = {
    "a_doctype": ("<testsuites ", '<!DOCTYPE a [<!ENTITY b "c">]>\n<testsuites ', Reason.DOCTYPE),
    "an_element_in_what_a_test_printed": ("running 1 test", "<b>running</b>", Reason.TOO_DEEP),
    "a_test_in_a_test": ("<system-err></system-err>", '<testcase name="a"/>', Reason.UNKNOWN),
    "a_test_that_passed_at_a_second_try": ("<system-err></system-err>", "<flakyFailure/>", Reason.UNKNOWN),
    "a_report_of_another_kind": (GOOD, "<html></html>", Reason.UNKNOWN),
    "a_round_that_is_no_number": ("@stress-12", "@stress-x", Reason.UNKNOWN),
    "a_test_without_a_name": ('<testcase name="waits"', "<testcase", Reason.UNKNOWN),
    "a_test_without_a_time": (' time="1.455"', "", Reason.UNKNOWN),
    "a_time_that_is_no_number": ('"1.455"', '"nan"', Reason.UNKNOWN),
    "a_time_without_an_end": ('"1.455"', '"inf"', Reason.UNKNOWN),
    "a_time_below_zero": ('"1.455"', '"-1.455"', Reason.UNKNOWN),
    "a_start_without_its_time_zone": ("45.937+02:00", "45.937", Reason.UNKNOWN),
    "a_start_that_is_no_time": ("05:56:45", "05:76:45", Reason.UNKNOWN),
    "a_fault_without_its_kind": (' type="test abort"', "", Reason.UNKNOWN),
    "a_character_that_xml_does_not_have": ("running 1 test", "\ufffe", Reason.NOT_XML),
    "a_second_report_behind_the_first": ("</testsuites>\n", "</testsuites>\n<testsuites/>", Reason.NOT_XML),
    "a_report_without_its_last_line": ("</testsuites>\n", "", Reason.CUT_OFF),
    "a_report_that_ends_in_a_word": (GOOD[GOOD.index("walk") :], "", Reason.CUT_OFF),
    "an_empty_report": (GOOD, "", Reason.CUT_OFF),
}


def failures() -> list[str]:
    """Each case of this reader that does not hold."""
    found = []
    with tempfile.TemporaryDirectory() as folder:
        report = Path(folder, "junit.xml")

        def expect(case: str, want: object, limit: int = LIMIT) -> None:
            try:
                got: object = results_of(report, limit)
            except Unusable as error:
                got = error.reason
            if got != want:
                found.append(f"FAIL: nextest_report {case}: want {want}, got {got}")

        expect("no_report", Reason.MISSING)
        report.write_text(GOOD, encoding="utf-8")
        size = report.stat().st_size
        expect("a_report_of_just_the_bound", IN_IT, size)
        expect("a_report_one_byte_over_the_bound", Reason.TOO_LARGE, size - 1)
        report.write_text(GOOD.replace("@stress-0", "").replace("@stress-12", ""), encoding="utf-8")
        expect("a_run_without_rounds", [result._replace(round=None) for result in IN_IT])
        for encoding in ("UTF-80", "rot13", "utf-7"):
            report.write_text(GOOD.replace("UTF-8", encoding), encoding="utf-8")
            expect(f"a_report_that_declares_{encoding}", IN_IT)
        for case, (text, other, reason) in CASES.items():
            if GOOD.count(text) != 1:
                found.append(f"FAIL: nextest_report {case}: its text is not in the good report once")
            report.write_text(GOOD.replace(text, other), encoding="utf-8")
            expect(case, reason)
    return found


if __name__ == "__main__":
    sys.exit("\n".join(failures()) or print("The reader of nextest's report holds its bounds."))
