#!/usr/bin/env python3
"""Show that a part of the gate that stops early is red, on every bash that is here.

    python3 scripts/check-exit-traps.py    (gate hygiene)

When `set -u` stops a script at a variable that nobody set, the bash of macOS (3.2) gives an EXIT trap the
status 0 and ends with it. So a part of the gate that has such a trap sets `finished` on its last line, and its
trap ends red without that.

This plants such a variable behind each of these traps, in a copy of the script, and expects a red result, and
a green one of the copy as it is. It does so with the bash that PATH names and with /bin/bash. On a system
that has bash 5 alone, as CI does, it cannot tell the trap from one that passes the status on. What the parts
start is a stand-in, so it needs no npm, no toolchain and no network.

It refuses an EXIT trap in .agents/ or scripts/ that TRAPS does not name. Those of the self-tests are named and
not tried: a trap of theirs says by itself when the last step was not reached.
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
# Each EXIT trap by its script and function, with the arguments that lead there, or None for a self-test.
TRAPS = {
    (".agents/gate.sh", "web"): ["web"],
    (".agents/gate.sh", "guide"): ["web"],
    ("scripts/check-pins.sh", "check"): [],
    ("scripts/check-pins.sh", "self_test"): None,
    ("scripts/ci-lanes.sh", "event_cases"): None,
}
TRAP = re.compile(r"^ *trap .*\b(?:EXIT|0)\b.*\n", re.MULTILINE)
FUNCTION = re.compile(r"^(\w+)\(\)", re.MULTILINE)
END = re.compile(r"^[)}]", re.MULTILINE)
PLANT = '  echo "$not_set_anywhere"\n'
# Stands for every program that a part starts, under the name of each.
STAND_IN = """#!/bin/sh
case "${0##*/} $*" in
  mktemp*) exec "$MKTEMP" "$@" "$MADE/XXXXXXXX" ;;
  'git rev-parse --show-toplevel') pwd ;;
  git*' show '*) cat ENGINE_PIN ;;
  python3*' resolved '*) printf 'a commit\\na folder\\n' ;;
esac
"""


def main() -> None:
    texts = {
        str(path.relative_to(ROOT)): path.read_text(encoding="utf-8")
        for folder in (".agents", "scripts")
        for path in sorted((ROOT / folder).glob("*.sh"))
    }
    # Each trap, by its script and the function before it, with the place behind it.
    places = [
        ((script, "".join(FUNCTION.findall(text[: trap.start()])[-1:])), trap.end())
        for script, text in texts.items()
        for trap in TRAP.finditer(text)
    ]
    if sorted(place for place, _ in places) != sorted(TRAPS):
        found = ", ".join(" ".join(place) for place, _ in places)
        sys.exit(f"FAIL: check-exit-traps: the EXIT traps of the gate are not those in TRAPS, but: {found}")
    # By where each leads, so that one bash under two names is tried once.
    shells = {os.path.realpath(shell): shell for shell in map(shutil.which, ("bash", "/bin/bash")) if shell}
    failures, versions = [], []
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

        for shell in shells.values():
            said = subprocess.run([shell, "-c", 'echo "${BASH_VERSION%%(*}"'], capture_output=True, text=True)
            versions.append(said.stdout.strip())
            for (script, function), at in places:
                if (arguments := TRAPS[script, function]) is None:
                    continue
                text, name = texts[script], f"bash {versions[-1]}, {script} {function}"
                if not END.split(text[at:])[0].endswith("\n  finished=yes\n"):
                    failures.append(f"{name}: its last line is not finished=yes")
                whole = run(shell, script, text, arguments)
                early = run(shell, script, text[:at] + PLANT + text[at:], arguments)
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
    if failures:
        sys.exit("\n".join(f"FAIL: check-exit-traps: {failure}" for failure in failures))
    print(f"A part of the gate that stops early is red, on bash {' and '.join(versions)}.")


if __name__ == "__main__":
    main()
