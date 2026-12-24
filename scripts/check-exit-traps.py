#!/usr/bin/env python3
"""Show that a part of the gate with an EXIT trap is red when it stops early, with the bash of PATH and /bin/bash.

    python3 scripts/check-exit-traps.py               check the scripts of this tree (gate hygiene)
    python3 scripts/check-exit-traps.py --self-test   check the rules below against fixed cases (gate hygiene)

When `set -u` stops a script at a variable that nobody set, the bash of macOS (3.2) gives an EXIT trap the
status 0 and ends with it. So a part of the gate that has such a trap sets `finished` on its last line, and its
trap ends red without that. This refuses

- a line with a trap in a shell script of .agents/ or scripts/ that TRAPS does not name. Every line with the word
  counts that is not a comment, in whatever form it is written.
- a part that sets `finished` anywhere but on its last line, or not at all.
- a part that is not red at such a variable, which this plants in front of the last line of a copy, or that is red
  without one.
- a part that leaves its temporary file or folder behind, with that variable or without.

It runs each part with the bash that PATH names and with /bin/bash. Bash 5 never had the fault, so a system with that
alone, as CI is, cannot tell the trap from one that passes the status on. What the parts start is a stand-in, so
this needs no npm, no toolchain and no network. The traps of the self-tests are named and not tried: they say by
themselves when the last step was not reached.
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Each trap by its script and function, with the arguments that lead there, or None for a self-test.
TRAPS = {
    (".agents/gate.sh", "web"): ["web"],
    (".agents/gate.sh", "guide"): ["web"],
    ("scripts/check-pins.sh", "check"): [],
    ("scripts/check-pins.sh", "self_test"): None,
    ("scripts/ci-lanes.sh", "event_cases"): None,
}
TRAP = re.compile(r"^(?![ \t]*#).*\btrap\b.*$", re.MULTILINE)
FUNCTION = re.compile(r"^(\w+)\(\)", re.MULTILINE)
END = re.compile(r"^[)}]", re.MULTILINE)
LAST, PLANT = "  finished=yes\n", '  echo "$not_set_anywhere"\n'
# Stands for every program that a part starts, under the name of each.
STAND_IN = """#!/bin/sh
case "${0##*/} $*" in
  mktemp*) exec "$MKTEMP" "$@" "$MADE/XXXXXXXX" ;;
  'git rev-parse --show-toplevel') pwd ;;
  git*' show '*) cat ENGINE_PIN ;;
  python3*' resolved '*) printf 'a commit\\na folder\\n' ;;
esac
"""


def shell_scripts(root: Path) -> dict[str, str]:
    """The text of each shell script in .agents/ and scripts/, by its name or by what its first line names."""
    texts = {}
    for path in sorted(path for folder in (".agents", "scripts") for path in (root / folder).rglob("*")):
        if path.is_file():
            text = path.read_text(encoding="utf-8", errors="replace")
            if path.suffix == ".sh" or re.match(r"#!.*sh\b", text):
                texts[path.relative_to(root).as_posix()] = text
    return texts


def bashes() -> dict[str, str]:
    """Each bash that is here, by its version: the one that PATH names, and /bin/bash."""
    found = {}
    for shell in filter(None, map(shutil.which, ("bash", "/bin/bash"))):
        said = subprocess.run([shell, "-c", 'echo "${BASH_VERSION%%(*}"'], capture_output=True, text=True)
        found[said.stdout.strip()] = shell
    return found


def failures_of(texts: dict[str, str], traps: dict, shells: dict[str, str]) -> list[str]:
    # Each trap, by its script and the function that begins before it or on its line.
    found = [
        (script, "".join(FUNCTION.findall(text[: trap.end()])[-1:]) or "outside of a function")
        for script, text in texts.items()
        for trap in TRAP.finditer(text)
    ]
    if sorted(found) != sorted(traps):
        unlike = [place for place in found if place not in traps or found.count(place) > 1]
        unlike += [place for place in traps if place not in found]
        named = ", ".join(sorted({" ".join(place) for place in unlike}))
        return [f"a trap that TRAPS does not name, a second one in one function, or one that is gone: {named}"]
    tried, failures = [], []
    for (script, function), arguments in traps.items():
        if arguments is None:
            continue
        text = texts[script]
        body = END.split(text[re.search(rf"^{function}\(\)", text, re.MULTILINE).start() :])[0]
        if not body.endswith("\n" + LAST) or len(re.findall(r"\bfinished=", body)) != 1:
            failures.append(f"{script} {function}: does not set finished on its last line alone")
        else:
            early = text.replace(body, body.removesuffix(LAST) + PLANT + LAST)
            tried.append((script, function, arguments, early))
    with tempfile.TemporaryDirectory() as tmp:
        tree, made, programs = (Path(tmp).resolve() / name for name in ("tree", "made", "bin"))
        for folder in (tree / ".agents", tree / "scripts", tree / "web", tree / "guide", made, programs):
            folder.mkdir(parents=True)
        (tree / "ENGINE_PIN").write_text("a" * 40 + "\n", encoding="utf-8")
        (tree / ".node-version").write_text("1.0.0\n", encoding="utf-8")
        for name in ("git", "mktemp", "node", "npm", "python3"):
            (programs / name).write_text(STAND_IN, encoding="utf-8")
            (programs / name).chmod(0o755)
        environment = os.environ | {
            "PATH": f"{programs}{os.pathsep}{os.environ['PATH']}",
            "MKTEMP": str(shutil.which("mktemp")),
            "MADE": str(made),
        }

        def run(shell: str, script: str, text: str, arguments: list[str]) -> subprocess.CompletedProcess:
            (tree / script).write_text(text, encoding="utf-8")
            command = [shell, script, *arguments]
            return subprocess.run(command, cwd=tree, env=environment, capture_output=True, text=True)

        for version, shell in shells.items():
            for script, function, arguments, text in tried:
                name = f"bash {version}, {script} {function}"
                whole = run(shell, script, texts[script], arguments)
                early = run(shell, script, text, arguments)
                if whole.returncode != 0:
                    failures.append(f"{name}: red without a fault: {whole.stdout}{whole.stderr}")
                if early.returncode == 0 or "not_set_anywhere" not in early.stderr:
                    failures.append(
                        f"{name}: want it red at a variable that nobody set, got status {early.returncode}: "
                        f"{early.stdout}{early.stderr}"
                    )
                if any(made.iterdir()):
                    failures.append(f"{name}: leaves a temporary file or folder behind")
                    shutil.rmtree(made)
                    made.mkdir()
    return failures


# A tree that every rule accepts. A case replaces one text in part.sh, or adds a file, and names what is refused.
PART = "scripts/part.sh"
GOOD_TRAP = """trap 'rm -rf "$made"; [ "$finished" = yes ] || exit 1' EXIT\n"""
OLD_TRAP = """trap 'rm -rf "$made"' EXIT\n"""
OLD_TRAP_OVER_TWO_LINES = OLD_TRAP.replace(" EXIT", " \\\n    EXIT")
GOOD = f"""\
set -euo pipefail
finished=

# Not a trap.
part() (
  made=$(mktemp -d)
  {GOOD_TRAP}  python3 look "$made"
  finished=yes
)

self_test() {{
  trap leave EXIT
}}

part
"""
GOOD_TRAPS = {(PART, "part"): [], (PART, "self_test"): None}
STEP, CALL = '  python3 look "$made"\n', "\npart\n"
UNNAMED, NOT_LAST = "TRAPS does not name", "does not set finished on its last line alone"
IS_GREEN, IS_SILENT = "want it red .* got status 0", "want it red .* got status 1"
ONE_LINE = """t=$(mktemp -d); trap 'rm -rf "$t"' EXIT\n"""
CASES = {
    "a_part_that_keeps_every_rule": ("", "", None),
    "a_second_trap_behind_a_command": (STEP, f"  true; {OLD_TRAP}{STEP}", f"{UNNAMED}, .*: {PART} part$"),
    "a_second_trap_behind_a_condition": (STEP, f'  [ -d "$made" ] && {OLD_TRAP}{STEP}', UNNAMED),
    "a_second_trap_that_names_its_signal_in_small_letters": (STEP, OLD_TRAP.lower() + STEP, UNNAMED),
    "a_second_trap_over_two_lines": (STEP, f"  {OLD_TRAP_OVER_TWO_LINES}{STEP}", UNNAMED),
    "a_trap_in_a_new_part_on_one_line": (CALL, f"\nnew() ( {ONE_LINE[:-1]}; true )\n{CALL}", f"{PART} new$"),
    "a_trap_at_the_top_of_a_script": ("finished=\n", f"finished=\n{ONE_LINE}", f"{PART} outside of a function$"),
    "a_trap_that_is_gone": ("  trap leave EXIT\n", "  true\n", f"{UNNAMED}, .*: {PART} self_test$"),
    "a_part_that_says_too_early_that_it_ended": (STEP, LAST + STEP, NOT_LAST),
    "a_part_that_says_so_in_other_words": (STEP, f'  finished="yes"\n{STEP}', NOT_LAST),
    "a_part_that_never_says_that_it_ended": (LAST, "", NOT_LAST),
    "a_part_with_a_step_behind_its_last_line": (LAST, f"{LAST}  true\n", NOT_LAST),
    "a_part_that_is_red_without_a_fault": (STEP, f"{STEP}  false\n", "red without a fault"),
    "a_trap_that_is_always_green": ("|| exit 1'", "|| exit 0'", IS_GREEN),
    "a_red_part_that_does_not_name_the_variable": (STEP, f"  exec 2>/dev/null\n{STEP}", IS_SILENT),
    "a_trap_that_removes_nothing": ('rm -rf "$made"; ', "", "leaves a temporary file or folder behind"),
}
# Accepted by bash 5 alone, which passes the status on, so CI cannot see these.
CASES_FOR_BASH_3 = {
    "the_old_trap": (GOOD_TRAP, OLD_TRAP, IS_GREEN),
    "the_old_trap_over_two_lines": (GOOD_TRAP, OLD_TRAP_OVER_TWO_LINES, IS_GREEN),
    "a_part_that_ended_before_it_began": ("finished=\n", "finished=yes\n", IS_GREEN),
}
# Each file beside part.sh, and what is refused.
FILES = {
    "a_script_in_a_folder_of_its_own": ("scripts/parts/new.sh", ONE_LINE, "scripts/parts/new.sh outside"),
    "a_script_without_an_ending": (".agents/new", f"#!/bin/sh\n{ONE_LINE}", ".agents/new outside"),
    "a_script_for_another_bash": ("scripts/new", f"#!/usr/bin/env bash\n{ONE_LINE}", "scripts/new outside"),
    "a_file_that_is_no_shell_script": ("scripts/new.py", f"#!/usr/bin/env python3\n{ONE_LINE}", None),
}


def self_test() -> None:
    shells, failures = bashes(), []

    def expect(case: str, files: dict[str, str], refused: str | None) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            for name, text in files.items():
                (Path(tmp) / name).parent.mkdir(parents=True, exist_ok=True)
                (Path(tmp) / name).write_text(text, encoding="utf-8")
            got = failures_of(shell_scripts(Path(tmp)), GOOD_TRAPS, shells)
        if not (any(re.search(refused, line) for line in got) if refused else not got):
            failures.append(f"FAIL: check-exit-traps {case}: want {refused or 'it accepted'!r}, got {got}")

    old = any(version.startswith("3.2") for version in shells)
    if sys.platform == "darwin" and not old:
        failures.append("FAIL: check-exit-traps: the bash of macOS was not tried, and it alone has the fault")
    for case, (text, other, refused) in (CASES | CASES_FOR_BASH_3).items():
        if GOOD.count(text) != 1 and text:
            failures.append(f"FAIL: check-exit-traps {case}: its text is not in the script once")
        expect(case, {PART: GOOD.replace(text, other, 1)}, refused if case in CASES or old else None)
    for case, (name, text, refused) in FILES.items():
        expect(case, {PART: GOOD, name: text}, refused)
    # The whole program, in a tree that has no script but this one: every trap in TRAPS is gone.
    with tempfile.TemporaryDirectory() as tmp:
        program = Path(tmp) / "scripts" / Path(__file__).name
        program.parent.mkdir()
        program.write_bytes(Path(__file__).read_bytes())
        done = subprocess.run([sys.executable, str(program)], capture_output=True, text=True)
    if done.returncode != 1 or not re.match(f"FAIL: .*{UNNAMED}.*: .agents/gate.sh guide", done.stderr):
        failures.append(
            f"FAIL: check-exit-traps the_program_on_a_bad_tree: want it red, got status {done.returncode}: "
            f"{done.stdout}{done.stderr}"
        )
    if failures:
        sys.exit("\n".join(failures))
    print("Exit trap rules hold.")


def check() -> None:
    shells = bashes()
    failures = failures_of(shell_scripts(ROOT), TRAPS, shells)
    if failures:
        sys.exit("\n".join(f"FAIL: check-exit-traps: {failure}" for failure in failures))
    print(f"A part of the gate with a trap is red when it stops early, on bash {' and '.join(shells)}.")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif not sys.argv[1:]:
        check()
    else:
        sys.exit("usage: python3 scripts/check-exit-traps.py [--self-test]")
