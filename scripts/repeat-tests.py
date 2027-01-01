#!/usr/bin/env python3
"""Run chosen tests again and again on a busy machine, and name each one that was red.

    python3 scripts/repeat-tests.py <filterset> [--minutes <n>] [--runs <n>]    the gate's part `repeat`
    python3 scripts/repeat-tests.py --self-test   check the rules below against fixed cases (gate hygiene)

A test that is red by chance shows itself only in many runs, and sooner when the machine has more to do than it can.
docs/testing.md, "Tests again and again under load", says when to use this and how to read it.

- It builds the workspace as the gate's part `test` does. The time begins when that is done. It ends at the count of
  runs or at the time, whichever comes first: 10 minutes when no time is given, and 200 runs when neither is.
- Three tests run at once for each core, beside one and a half processes for each core that only count. The cores are
  those that this process may use, so `taskset` holds all of it to a share of the machine.
- nextest runs each test once in a round and looks at a time only between two rounds. So this stops it, and counts only
  what ended before the stop, by nextest's own times. A test that the stop ended is never called red.
- The load does not outlive it, also when it is killed: each process of the load looks whether the command is still
  there, stops nextest when it is not, and ends. Each has a deadline of its own beside that.

The result is on standard output, and the output of the build and of the red tests on standard error. Exit code 1 is a
red test or no result, and 2 a wrong argument.
"""

from __future__ import annotations

import argparse
import contextlib
import json
import math
import os
import signal
import subprocess
import sys
import tempfile
import time
import tomllib
from collections import Counter, defaultdict
from pathlib import Path
from typing import IO, NoReturn

import nextest_report
from nextest_report import Result, Unusable, results_of

ROOT = Path(__file__).resolve().parent.parent
# Where nextest writes the report of the profile `repeat`, whatever CARGO_TARGET_DIR says.
REPORT = ROOT / "target/nextest/repeat/junit.xml"
MINUTES, RUNS = 10, 200
TESTS_PER_CORE, LOAD_PER_CORE = 3, 1.5
# What nextest says with its exit code when it ran no test.
NEXTEST_SAYS = {94: "nextest cannot read the filter", 101: "the build failed"}
PASSED, A_TEST_FAILED = 0, 100
# What the report calls a run that nextest ended at the time limit for one test, and that limit in seconds.
TIMED_OUT, TEST_LIMIT = "test timeout", 120
# The report gives a start and a length to a millisecond each, read from two clocks with other work in between. So a
# test that seems to have ended this many seconds before the stop may have been ended by it.
UNSURE = 0.1
# nextest gives a test 10 seconds to end at the first signal and none at the second.
PATIENCE = (30, 10)
# How much longer than the time the load and nextest may live, in seconds, when nobody ends them.
SPARE = 60
SIGNALS = (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)
# The signals that asked this command to stop.
asked_to_stop: list[int] = []

Test = tuple[str, str]


class NoResult(Exception):
    """Why this run says nothing about the tests, but for the lines that name what was red before that."""

    def __init__(self, why: str, red: list[str] | None = None) -> None:
        super().__init__(why)
        self.red = red or []


def cores() -> int:
    """How many cores this process may use. Only Linux can say less than all."""
    return len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else os.cpu_count() or 1


def wall_ahead() -> float:
    """How far the wall clock is ahead of the steady one, in seconds. On a busy machine the two readings can be far
    apart, and then it reads again."""
    while True:
        before, wall, after = time.monotonic(), time.time(), time.monotonic()
        if after - before < UNSURE / 10:
            return wall - after


def start(command: list[str], output: IO | int | None = None) -> subprocess.Popen:
    """A command as the leader of a process group, so that whatever it starts for a build ends with it."""
    return subprocess.Popen(command, cwd=ROOT, stdin=subprocess.DEVNULL, stdout=output, process_group=0)


def wait_for(process: subprocess.Popen, until: float = math.inf) -> None:
    """Returns when the process has ended, at the time, or when somebody asked this command to stop."""
    while process.poll() is None and not asked_to_stop and time.monotonic() < until:
        time.sleep(0.05)


def end(process: subprocess.Popen) -> None:
    for patience in (*PATIENCE, None):
        if process.poll() is not None:
            return
        # macOS refuses a signal to a group whose leader has just ended.
        with contextlib.suppress(ProcessLookupError, PermissionError):
            os.killpg(process.pid, signal.SIGTERM if patience else signal.SIGKILL)
        with contextlib.suppress(subprocess.TimeoutExpired):
            process.wait(patience)


def busy(group: int, until: float) -> int:
    """Starts one process of the load, which counts until the time or until this command is gone. Then it stops the
    process group, because nextest would go on by itself. Gives the id of the process."""
    command = os.getpid()
    child = os.fork()
    if child:
        return child
    try:
        # Its own group, so that a kill or a hang-up of the command's group does not reach it, and it can still look.
        os.setpgid(0, 0)
        for number in SIGNALS:
            signal.signal(number, signal.SIG_DFL)
        while time.monotonic() < until and os.getppid() == command:
            sum(range(10_000))
        if os.getppid() != command:
            os.killpg(group, signal.SIGTERM)
    finally:
        os._exit(0)


def chosen(filterset: str) -> set[Test]:
    """Builds the workspace and gives every test that the filter names."""
    with tempfile.TemporaryFile() as listing:
        build = start([*nextest("list", filterset), "--message-format", "json"], listing)
        wait_for(build)
        end(build)
        if build.returncode != PASSED:
            raise NoResult(said(build.returncode))
        listing.seek(0)
        try:
            found = {
                (binary, name)
                for binary, suite in json.load(listing)["rust-suites"].items()
                for name, test in suite["testcases"].items()
                if test["filter-match"]["status"] == "matches"
            }
        except (ValueError, KeyError) as error:
            raise NoResult(f"nextest's list of the tests cannot be read: {error!r}") from error
    if not found:
        raise NoResult("the filter matches no test")
    return found


def nextest(action: str, filterset: str) -> list[str]:
    """The same build as that of the gate's part `test`, so the filter chooses tests and never a package."""
    return ["cargo", "nextest", action, "--workspace", "--locked", "--profile=repeat", f"--filterset={filterset}"]


def said(status: int) -> str:
    return NEXTEST_SAYS.get(status, f"nextest ended with status {status}")


def repeated(filterset: str, minutes: float, runs: int | None) -> tuple[bool, list[str]]:
    """Runs the tests, and says whether all is well and the lines that tell it."""
    tests = chosen(filterset)
    at_once, load = TESTS_PER_CORE * cores(), math.ceil(LOAD_PER_CORE * cores())
    print(
        f"{counted(len(tests), 'test')}, {at_once} at once on {counted(cores(), 'core')} beside {load} busy processes, "
        f"for {minutes:g} min{f' or {runs} runs' if runs else ''}.",
        flush=True,
    )
    # A report of an earlier run is none of this one.
    REPORT.unlink(missing_ok=True)
    began, ahead, stopped_at, why = time.monotonic(), wall_ahead(), math.inf, ""
    until = began + minutes * 60
    # Without a count nextest has an end of its own behind the one that this gives it.
    rounds = f"--stress-count={runs}" if runs else f"--stress-duration={math.ceil(minutes * 60) + SPARE}s"
    options = [rounds, f"--test-threads={at_once}", "--no-tests=fail"]
    # Over NEXTEST_RETRIES, and over the two tests whose output .config/nextest.toml shows when they pass.
    options += ["--retries=0", "--success-output=never"]
    run, busy_ones = start([*nextest("run", filterset), *options]), []
    try:
        for _ in range(load):
            busy_ones.append(busy(run.pid, until + SPARE))
        wait_for(run, until)
        if run.poll() is None:
            stopped_at = time.time()
            # nextest's times are those of the wall clock. When somebody sets it, they do not say what the stop ended.
            if abs(wall_ahead() - ahead) > UNSURE:
                why = "the clock was set during the run"
    finally:
        end(run)
        for one in busy_ones:
            os.kill(one, signal.SIGKILL)
            os.waitpid(one, 0)
    by_itself = stopped_at == math.inf
    if by_itself and run.returncode not in (PASSED, A_TEST_FAILED):
        raise NoResult(said(run.returncode))
    results = results_of(REPORT)
    good, lines, whole = verdict(results, tests, runs, stopped_at)
    if by_itself and (whole != runs or (good and run.returncode != PASSED)):
        what = f"and its report has {counted(whole, 'whole round')}"
        why = f"nextest ended by itself with status {run.returncode}, {what}"
    if why:
        # A round begins when the one before has ended. So whatever stopped nextest ended tests of the last one alone.
        last = max((result.round or 0 for result in results), default=0)
        before = [result for result in results if (result.round or 0) < last]
        raise NoResult(why, [line for line in verdict(before, tests, runs, math.inf)[1] if line.startswith("RED ")])
    return good, lines


def verdict(
    results: list[Result], tests: set[Test], runs: int | None, stopped_at: float
) -> tuple[bool, list[str], int]:
    """Whether all is well, the lines that tell it, and how many rounds are whole. Only what ended before the stop
    counts."""
    ran: Counter[Test] = Counter()
    red: Counter[Test] = Counter()
    rounds: defaultdict[int | None, set[Test]] = defaultdict(set)
    cut_off: list[Result] = []
    late = 0
    for result in results:
        if result.ended > stopped_at - UNSURE:
            cut_off.append(result)
            continue
        test = (result.binary, result.test)
        ran[test] += 1
        rounds[result.round].add(test)
        if result.fault is not None:
            red[test] += 1
            # With a message the test had also failed by itself, before the limit or at the signal.
            late += result.fault == TIMED_OUT and result.message is None
    whole = sum(reached >= tests for reached in rounds.values())
    unreached = len(tests - ran.keys())
    lines = [f"RED {times} of {ran[test]} runs: {' '.join(test)}" for test, times in red.most_common()]
    if cut_off:
        lines.append(f"{counted(len(cut_off), 'test run')} cut off by the end of the time: neither red nor green.")
        # One that hangs is among them, so the longest comes first. Fast tests have no name here, or they would bury it.
        long = sorted((one for one in cut_off if one.seconds >= 1), key=lambda one: -one.seconds)
        lines += [f"CUT OFF after {one.seconds:.0f} s: {one.binary} {one.test}" for one in long]
        if len(long) < len(cut_off):
            lines.append(f"CUT OFF after less than 1 s: {counted(len(cut_off) - len(long), 'test run')}.")
    asked = f"{runs} asked for" if runs else "no count asked for"
    done = f"{counted(whole, 'whole round')} of {counted(len(tests), 'test')}, {asked}"
    if red:
        by_limit = f"{late} of them only by the time limit of {TEST_LIMIT} seconds"
        lines.append(f"FAIL: {counted(len(red), 'test')} red in {counted(red.total(), 'run')}, {by_limit}. {done}.")
    elif whole:
        over = "" if whole == runs else ": the time was over first" if runs else " in the time"
        lines.append(f"Repeat OK: {done}{over}. None was red.")
    else:
        lines.append(
            "FAIL: the time was over before one whole round. None was red, and this says nothing about the "
            f"{counted(unreached, 'test')} of {len(tests)} that it did not reach."
        )
    return not red and whole > 0, lines, whole


def counted(number: int, thing: str) -> str:
    return f"{number} {thing}{'' if number == 1 else 's'}"


def minutes_of(text: str) -> float:
    minutes = float(text)
    if not 0 < minutes <= 24 * 60:
        raise argparse.ArgumentTypeError(f"{text} is not above 0 and at most a day")
    return minutes


def runs_of(text: str) -> int:
    runs = int(text)
    if not 0 < runs <= 1_000_000:
        raise argparse.ArgumentTypeError(f"{text} is not from 1 to 1000000")
    return runs


def main() -> NoReturn:
    parser = argparse.ArgumentParser(
        prog="bash .agents/gate.sh repeat", allow_abbrev=False, description="Run tests again and again under load."
    )
    parser.add_argument("filterset", help="nextest's filter expression, such as 'test(/^node::publishing::/)'")
    parser.add_argument("--minutes", type=minutes_of, help=f"the time, build not counted ({MINUTES})")
    parser.add_argument("--runs", type=runs_of, help=f"how often each test runs ({RUNS} when no time is given either)")
    options = parser.parse_args()
    runs = RUNS if options.minutes is None and options.runs is None else options.runs
    for number in SIGNALS:
        # One that is ignored stays so: `nohup` asks for that.
        if signal.getsignal(number) != signal.SIG_IGN:
            signal.signal(number, lambda got, _: asked_to_stop.append(got))
    try:
        good, lines = repeated(options.filterset, options.minutes or MINUTES, runs)
    except (NoResult, Unusable) as why:
        good, lines = False, [*getattr(why, "red", []), f"FAIL: {why}. There is no result."]
    # At the end, because the signal can come at any time before, also while the report is read.
    if asked_to_stop:
        good, lines = False, ["FAIL: the command was stopped. There is no result."]
    print("\n".join(lines), flush=True)
    sys.exit(0 if good else 1)


# All that the profile `repeat` may say beside what it takes from `ci`. Anything more, such as a filter or a limit,
# would judge a test in another way than the gate does, and without the report there is no result.
PROFILE = {
    "inherits": "ci",
    "status-level": "fail",
    "failure-output": "immediate",
    "junit": {"path": "junit.xml", "store-failure-output": False},
}
# A test is named as `<binary> <name>`. Each of a round is one line: the test, how long it ran and its fault.
A, B = "lamp tests::a", "lamp::walk b"
SHORT = "0.002"
# The length of a test that a stop ended, and the start of every test. The stand-in for nextest puts both in.
TO_THE_END, BEGAN = "LENGTH", "BEGAN"
# What the report has for a red test that panicked, that only ended with a status, and that a signal ended. Then for one
# that ran into the time limit, and one that had panicked before that.
PANIC, STATUS = 'message="panicked at a" type="test failure with exit code 101"', 'type="test failure with exit code 1"'
ABORT = 'message="process aborted with signal 15 (SIGTERM)" type="test abort"'
LATE, PANIC_AND_LATE = 'type="test timeout"', 'message="panicked at a" type="test timeout"'
Round = list[tuple[str, str, str | None]]
WHOLE: Round = [(A, SHORT, None), (B, SHORT, None)]


def report_of(*rounds: Round) -> str:
    """A report in the form of the good one in nextest_report.py, which came from nextest itself."""
    suites = []
    for number, tests in enumerate(rounds):
        for binary in dict.fromkeys(name.split()[0] for name, _, _ in tests):
            suites.append(f'    <testsuite name="{binary}@stress-{number}">')
            for name, seconds, fault in tests:
                if name.split()[0] == binary:
                    inner = f"<failure {fault}>it says why</failure>" if fault else ""
                    suites.append(
                        f'        <testcase name="{name.split()[1]}" classname="{binary}" '
                        f'timestamp="{BEGAN}" time="{seconds}">{inner}</testcase>'
                    )
            suites.append("    </testsuite>")
    return "\n".join(['<?xml version="1.0" encoding="UTF-8"?>', "<testsuites>", *suites, "</testsuites>", ""])


CUT_OFF = ["1 test run cut off by the end of the time: neither red nor green.", f"CUT OFF after 100 s: {B}"]
TIME_OVER = "Repeat OK: 1 whole round of 2 tests, 200 asked for: the time was over first. None was red."
ONE_RED = "FAIL: 1 test red in 1 run, 0 of them only by the time limit of 120 seconds."
NO_ROUND = "FAIL: the time was over before one whole round. None was red, and this says nothing about the"
# The rounds of a run that was stopped 100 seconds after its tests began, how many were asked for, whether all is well,
# and the lines that it says.
VERDICTS = {
    "the_count_was_reached": (
        [WHOLE, WHOLE],
        2,
        True,
        ["Repeat OK: 2 whole rounds of 2 tests, 2 asked for. None was red."],
    ),
    "the_time_was_over_after_a_whole_round": (
        [WHOLE, [(A, SHORT, None)]],
        200,
        True,
        [TIME_OVER],
    ),
    "no_count_was_asked_for": (
        [WHOLE, WHOLE],
        None,
        True,
        ["Repeat OK: 2 whole rounds of 2 tests, no count asked for in the time. None was red."],
    ),
    "a_red_test_in_a_whole_round": (
        [WHOLE, [(A, SHORT, None), (B, SHORT, PANIC)]],
        2,
        False,
        [f"RED 1 of 2 runs: {B}", f"{ONE_RED} 2 whole rounds of 2 tests, 2 asked for."],
    ),
    "a_red_test_in_the_last_round_that_is_not_whole": (
        [WHOLE, WHOLE, [(B, "99.800", PANIC)]],
        200,
        False,
        [f"RED 1 of 3 runs: {B}", f"{ONE_RED} 2 whole rounds of 2 tests, 200 asked for."],
    ),
    "a_red_test_before_one_round_was_whole": (
        [[(A, SHORT, PANIC)]],
        200,
        False,
        [f"RED 1 of 1 runs: {A}", f"{ONE_RED} 0 whole rounds of 2 tests, 200 asked for."],
    ),
    "the_test_that_is_red_most_often_comes_first": (
        [[(A, SHORT, None), (B, SHORT, PANIC)], [(A, SHORT, PANIC), (B, SHORT, PANIC)]],
        2,
        False,
        [
            f"RED 2 of 2 runs: {B}",
            f"RED 1 of 2 runs: {A}",
            "FAIL: 2 tests red in 3 runs, 0 of them only by the time limit of 120 seconds. 2 whole rounds of 2 tests, "
            "2 asked for.",
        ],
    ),
    "a_test_that_the_stop_ended_is_not_red": (
        [WHOLE, [(A, SHORT, None), (B, "100.001", ABORT)]],
        200,
        True,
        [*CUT_OFF, TIME_OVER],
    ),
    "a_test_that_fails_on_the_end_of_what_it_started_is_not_red": (
        [WHOLE, [(B, "100.300", PANIC)]],
        200,
        True,
        [*CUT_OFF, TIME_OVER],
    ),
    "one_that_nextest_puts_a_moment_before_the_stop_is_not_red": (
        [WHOLE, [(B, "99.999", ABORT)]],
        200,
        True,
        [*CUT_OFF, TIME_OVER],
    ),
    "a_test_that_passed_after_the_stop_does_not_make_a_round_whole": (
        [[(A, SHORT, None), (B, "100.001", None)]],
        200,
        False,
        [*CUT_OFF, f"{NO_ROUND} 1 test of 2 that it did not reach."],
    ),
    "the_time_was_over_before_any_test_ended": (
        [],
        200,
        False,
        [f"{NO_ROUND} 2 tests of 2 that it did not reach."],
    ),
}
# Stands for cargo with nextest: it does what the file `plan` says, and writes the report when it ends.
STAND_IN = """#!{python}
import json, signal, sys, time
from datetime import datetime, timezone
from pathlib import Path

began, here, action = time.time(), Path(__file__).parent, sys.argv[2]
report = here.parent / "target/nextest/repeat/junit.xml"
plan = json.loads((here / "plan").read_text())


def leave(*_):
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    start, length = datetime.fromtimestamp(began, timezone.utc).isoformat(), str(time.time() - began)
    # As nextest, which ends some time after the last test.
    time.sleep(0.5 if plan["hangs"] else 0)
    if action == "list":
        print(json.dumps(plan["tests"]))
    elif plan["report"] is not None:
        report.write_text(plan["report"].replace("BEGAN", start).replace("LENGTH", length))
    (here / (action + " left")).touch()
    sys.exit(plan[action])


signal.signal(signal.SIGTERM, leave)
# Whole when it is there, because whoever waits for it then stops this.
(here / "new").write_text(json.dumps(sys.argv[3:]))
(here / "new").rename(here / action)
# A minute at most, when a broken program does not end it.
while plan["hangs"] == action and time.time() < began + 60:
    time.sleep(1)
leave()
"""


def self_test() -> None:
    failures = nextest_report.failures()
    # One core, so that this loads no machine, and not the same one for each gate that runs now. The signals are as
    # for a command in a terminal.
    if hasattr(os, "sched_setaffinity"):
        os.sched_setaffinity(0, {sorted(os.sched_getaffinity(0))[os.getpid() % cores()]})
    for number in SIGNALS:
        signal.signal(number, signal.SIG_DFL)

    def expect(case: str, got: object, want: object) -> None:
        if got != want:
            failures.append(f"FAIL: repeat-tests {case}: want {want!r}, got {got!r}")

    # No retry hides a failure, and no first failure ends the run.
    with (ROOT / ".config/nextest.toml").open("rb") as file:
        profiles = tomllib.load(file)["profile"]
    expect("the_gate_retries_no_test", profiles["ci"]["retries"], 0)
    expect("the_gate_runs_on_after_a_failure", profiles["ci"]["fail-fast"], False)
    tables = [table for profile in profiles.values() for table in (profile, *profile.get("overrides", []))]
    expect("no_profile_retries_a_test", [table["retries"] for table in tables if table.get("retries")], [])
    limits = [table["slow-timeout"] for table in tables if table is not profiles["default"] and "slow-timeout" in table]
    expect("one_time_limit_holds_for_every_test", limits, [{"period": "30s", "terminate-after": TEST_LIMIT // 30}])
    for case, profile, same in (
        ("a_repeated_test_is_judged_as_in_the_gate", profiles["repeat"], True),
        ("a_profile_with_a_filter_of_its_own", PROFILE | {"default-filter": "test(a)"}, False),
        ("a_profile_with_a_longer_limit_for_a_test", PROFILE | {"overrides": [{"slow-timeout": "1h"}]}, False),
        ("a_profile_without_a_report", {key: PROFILE[key] for key in PROFILE if key != "junit"}, False),
    ):
        expect(case, profile == PROFILE, same)

    cut = [Result("lamp", f"runs_{seconds}", 0, 99.95, seconds, "test abort") for seconds in (0.999, 1, 0.2, 61)]
    named = ["CUT OFF after 61 s: lamp runs_61", "CUT OFF after 1 s: lamp runs_1"]
    want = ["4 test runs cut off by the end of the time: neither red nor green.", *named]
    want.append("CUT OFF after less than 1 s: 2 test runs.")
    got = verdict(cut, {("lamp", "runs_1")}, None, 100)[1][:4]
    expect("a_test_that_is_cut_off_after_a_second_or_more_is_named_and_the_longest_first", got, want)

    with tempfile.TemporaryDirectory() as folder:
        tree = Path(folder).resolve()
        report, began = tree / "target/nextest/repeat/junit.xml", "2027-01-01T03:56:42.934+00:00"
        report.parent.mkdir(parents=True)
        for case, (rounds, runs, good, lines) in VERDICTS.items():
            report.write_text(report_of(*rounds).replace(BEGAN, began))
            tests, stop = {tuple(A.split()), tuple(B.split())}, nextest_report.FIRST + 100
            expect(case, verdict(results_of(report), tests, runs, stop)[:2], (good, lines))

        # The gate's part in a tree of its own, with the stand-in. Whatever it starts has its standard error, so
        # `communicate` comes back only when all of it has ended.
        programs = tree / "bin"
        for made in (programs, tree / "scripts", tree / ".agents"):
            made.mkdir()
        for name in (".agents/gate.sh", "scripts/repeat-tests.py", "scripts/nextest_report.py"):
            (tree / name).write_bytes((ROOT / name).read_bytes())
        (programs / "cargo").write_text(STAND_IN.replace("{python}", sys.executable))
        (programs / "cargo").chmod(0o755)
        environment = os.environ | {"PATH": f"{programs}{os.pathsep}{os.environ['PATH']}", "PYTHONPATH": str(tree)}

        def run(
            case: str,
            want: tuple[int, str],
            *arguments: str,
            send: tuple[signal.Signals, ...] = (),
            group: bool = False,
            at_start: str = "",
            matches: str = "matches",
            **plan: object,
        ) -> None:
            suites: dict[str, dict] = {}
            for name in (A, B):
                test = {name.split()[1]: {"filter-match": {"status": matches}}}
                suites[name.split()[0]] = {"testcases": test}
            whole = {"tests": {"rust-suites": suites}, "list": 0, "run": 0, "hangs": None, "report": None} | plan
            for old in programs.glob("[lr]*"):
                old.unlink()
            (programs / "plan").write_text(json.dumps(whole))
            # A report that an earlier run left, in which all is well.
            report.write_text(report_of(WHOLE, WHOLE).replace(BEGAN, began))
            command = ["bash", str(tree / ".agents/gate.sh"), "repeat", "all()", *arguments]
            pipes = {"stdout": subprocess.PIPE, "stderr": subprocess.PIPE, "text": True}
            alone = 0 if group else -1
            # Python runs this file at its start.
            (tree / "sitecustomize.py").write_text(at_start)
            with subprocess.Popen(command, env=environment, process_group=alone, **pipes) as process:
                running = time.monotonic() + 30
                while send and not (programs / str(whole["hangs"])).exists() and time.monotonic() < running:
                    time.sleep(0.02)
                for before, number in enumerate(send):
                    # Time enough to end at the one before.
                    time.sleep(2 * before)
                    (os.killpg if group else os.kill)(process.pid, number)
                try:
                    out, errors = process.communicate(timeout=30)
                except subprocess.TimeoutExpired:
                    process.kill()
                    failures.append(f"FAIL: repeat-tests {case}: something that it started is still there")
                    return
        def half_a_minute_later(ahead: float = 0) -> str:
            """Lets half a minute go by as soon as the stand-in for nextest can be stopped, and sets the wall clock that
            many seconds ahead. A real wait could be over before the stand-in has started, on a busy machine."""
            later = f"* os.path.exists({str(programs / 'run')!r})"
            return (
                "import os, time\nwall, steady = time.time, time.monotonic\n"
                f"time.time = lambda: wall() + {30 + ahead} {later}\ntime.monotonic = lambda: steady() + 30 {later}\n"
            )

            status, text = want
            if process.returncode != status or text not in out + errors:
                got = f"got status {process.returncode}: {out}{errors}"
                failures.append(f"FAIL: repeat-tests {case}: want status {status} and {text!r}, {got}")
            if send:
                expect(f"{case}, and nextest was told", (programs / f"{whole['hangs']} left").exists(), True)

        def told(action: str) -> list[str]:
            """What the stand-in was asked for, or nothing when it did not run."""
            return json.loads((programs / action).read_text()) if (programs / action).exists() else []

        two, abort = report_of(WHOLE, WHOLE), (B, TO_THE_END, ABORT)
        red = report_of(WHOLE, [(A, SHORT, None), (B, SHORT, PANIC)])
        run("a_green_run", (0, "2 whole rounds of 2 tests, 2 asked for. None"), "--runs", "2", report=two)
        asked, built = told("run"), told("list")
        same = ["--workspace", "--locked", "--profile=repeat", "--filterset=all()"]
        expect("the_same_build_for_the_list_and_the_run", (built[:4], asked[:4]), (same, same))
        want = ["--stress-count=2", f"--test-threads={3 * cores()}", "--no-tests=fail", "--retries=0"]
        expect("what_nextest_is_asked_for", asked[4:8], want)
        run("without_a_time_or_a_count", (0, "for 10 min or 200 runs"), report=report_of(*[WHOLE] * 200))
        run("a_red_run", (1, f"RED 1 of 2 runs: {B}"), "--runs", "2", run=100, report=red)
        early = report_of(WHOLE, [(A, SHORT, None), abort])
        stopped = {"hangs": "run", "run": 100, "report": early}
        soon, no = ("--minutes", "0.5"), "There is no result."
        run("the_time_is_over", (0, "1 test run cut off"), *soon, at_start=half_a_minute_later(), **stopped)
        expect("a_time_alone_asks_for_no_count", told("run")[4:5], ["--stress-duration=90s"])
        once = report_of([(A, SHORT, PANIC), (B, SHORT, None)], WHOLE, [(A, SHORT, None), abort])
        named = f"RED 1 of 2 runs: {A}\n"
        clock_set, plan = (1, f"{named}FAIL: the clock was set during the run. {no}"), stopped | {"report": once}
        for case, ahead in (("a_clock_that_is_set_forward", 6), ("a_clock_that_is_set_back", -6)):
            run(case, clock_set, *soon, at_start=half_a_minute_later(ahead), **plan)
        # The signal comes when the program opens the report to read it.
        signalled = (
            "import os, pathlib, signal\nreal = pathlib.Path.open\ndef opened(path, *rest, **more):\n"
            "    rest == ('rb',) and path.name == 'junit.xml' and os.kill(os.getpid(), signal.SIGTERM)\n"
            "    return real(path, *rest, **more)\npathlib.Path.open = opened\n"
        )
        late = (1, f"FAIL: the command was stopped. {no}")
        run("a_signal_while_the_report_is_read", late, "--runs", "2", at_start=signalled, report=two)
        run("a_filter_that_matches_no_test", (1, f"the filter matches no test. {no}"), matches="mismatch")
        run("a_filter_that_nextest_cannot_read", (1, f"cannot read the filter. {no}"), list=94)
        run("a_build_that_fails", (1, f"the build failed. {no}"), list=101)
        run("a_build_that_fails_at_the_second_look", (1, f"the build failed. {no}"), run=101)
        run("a_list_that_is_none", (1, f"cannot be read: KeyError('rust-suites'). {no}"), tests={})
        run("another_fault_of_nextest", (1, f"nextest ended with status 104. {no}"), list=104)
        run("a_run_that_leaves_no_report", (1, "nextest is missing"), "--runs", "2")
        run("a_report_that_is_cut_off", (1, "nextest is cut off"), "--runs", "2", report=two[:-30])
        # Of a run that ended at the limit, one that failed, and one that did both, the first alone counts.
        limits = report_of([(A, "120.010", LATE), (B, SHORT, STATUS)], [(A, "120.010", PANIC_AND_LATE), WHOLE[1]])
        by_limit = (1, "2 tests red in 3 runs, 1 of them only by the time limit of 120 seconds.")
        run("a_red_run_by_the_time_limit_alone", by_limit, "--runs", "2", run=100, report=limits)
        # Somebody else stopped nextest: what was red in a round before is named, and never the test that this ended.
        alone = "FAIL: nextest ended by itself with status 100"
        run("nextest_that_is_stopped_alone", (1, f"{named}{alone}"), "--runs", "4", run=100, report=once)
        first = report_of([abort])
        run("nextest_that_is_stopped_at_once", (1, f"3 runs.\n{alone}"), "--runs", "3", run=100, report=first)
        run("a_red_run_without_a_red_test", (1, "ended by itself with status 100"), "--runs", "2", run=100, report=two)
        # These end before their time, and it is short, so that a load that nobody ends is not there for long.
        for send in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
            want = (1, f"FAIL: the command was stopped. {no}")
            run(f"a_run_that_gets_{send.name}", want, *soon, send=(send,), **stopped)
        run("a_build_that_is_stopped", (1, f"the command was stopped. {no}"), send=(signal.SIGTERM,), hangs="list")
        # Nobody is left to say anything. That all of it ends is what `run` itself looks at.
        killed = (-signal.SIGKILL, "")
        run("a_command_that_is_killed", killed, *soon, send=(signal.SIGKILL,), **stopped)
        run("a_group_that_is_killed", killed, *soon, send=(signal.SIGKILL,), group=True, **stopped)
        # As `nohup` does it: the command goes on, and its load is still there to see the kill that comes later.
        signal.signal(signal.SIGHUP, signal.SIG_IGN)
        hang_up = (signal.SIGHUP, signal.SIGKILL)
        run("a_hang_up_that_the_command_ignores", killed, *soon, send=hang_up, group=True, **stopped)
        signal.signal(signal.SIGHUP, signal.SIG_DFL)
        wrong = ["--minutes=0", "--minutes=-1", "--minutes=nan", "--minutes=1441", "--minutes=soon", "--runs=0"]
        for argument in (*wrong, "--runs=-1", "--runs=1.5", "--runs=1000001", "--run=5", "a second filter"):
            run(f"the_argument_{argument}", (2, "usage: bash .agents/gate.sh repeat"), argument)

    # A process of the load ends at its own deadline, without anybody who ends it.
    other = start(["sleep", "60"])
    one, late = busy(other.pid, time.monotonic() + 0.2), time.monotonic() + 30
    while not (ended := os.waitpid(one, os.WNOHANG)[0]) and time.monotonic() < late:
        time.sleep(0.02)
    expect("the_load_ends_at_its_deadline", (bool(ended), other.poll()), (True, None))
    end(other)
    if failures:
        sys.exit("\n".join(failures))
    print("Rules for repeated tests hold.")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    else:
        main()
