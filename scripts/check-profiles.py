#!/usr/bin/env python3
"""Hold the build profiles of the root manifest to the choices the node depends on, and the Rust
caches of the workflows to the build profiles.

The build a site runs is the release profile of the root Cargo.toml, and the tests run in the dev
profile. An integer overflow panics in the tests, so it must panic in the shipped build too, never
wrap into a wrong value in the field (docs/testing.md, "Build profiles"). A panic of one part of the
node is contained and handled there, so no build may turn it into an abort of the whole process.

    python3 scripts/check-profiles.py               check this repository's Cargo.toml and
                                                    workflows (gate hygiene)
    python3 scripts/check-profiles.py --self-test   check the rules below against fixed cases
                                                    (gate hygiene)
    python3 scripts/check-profiles.py --digest      print a hash of every build profile, which names
                                                    the Rust caches (gate.yml)

Each rule is one function that takes the parsed manifest and returns its failures, each led by the
key it refuses:

- The release profile sets `overflow-checks = true`.
- No `profile.release.package.<name>` turns them off, `"*"` included.
- `profile.release.build-override` does not turn them off: build scripts and procedural macros
  write code that the shipped binary is built from, so a value one of them wraps ends up there.
- No profile at all sets `panic = "abort"`: any of them can become the build of a site, and one that
  inherits from another passes it on. A setting that is not "unwind" is refused with it. What Cargo's
  configuration, the environment or `RUSTFLAGS` say is not read here: `kelva-node` does not compile
  when it would abort.

A manifest that cannot be read is a failure.

The digest covers every `[profile.*]` table and nothing else. It is taken from the parsed values, so
comments, spaces and the order of keys do not change it, and a value of another type does. A
manifest that gives none is a failure with nothing on stdout: an empty key would match every other
empty one.

Every job in .github/workflows/ that uses Swatinem/rust-cache takes its key from that digest. GitHub
gives an empty text for an output that is not there, and the action then leaves the key out, so no
run would show the mistake. The workflows are read as text: the two steps stand as DIGEST_STEP and
CACHE_STEP write them, in that order. Any other form is a failure, and so is a tree in which no job
uses the action.
"""

from __future__ import annotations

import hashlib
import json
import re
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WHY = "it must stay true, so that an overflow that fails a test does not wrap in the field"
UNWINDS = 'it must stay "unwind", so that a panic ends one part of the node and not the process'


def shown(value: object) -> str:
    """A TOML value as a person reads it in a message."""
    if value is None:
        return "not set"
    if isinstance(value, bool):
        return "true" if value else "false"
    return repr(value)


def key(*parts: str) -> str:
    """A dotted TOML key, each part quoted where TOML needs it (`package."*"`)."""
    plain = re.compile(r"[A-Za-z0-9_-]+")
    return ".".join(part if plain.fullmatch(part) else f'"{part}"' for part in parts)


def table(manifest: dict, *parts: str) -> dict | str:
    """The table at the key, an empty one when it is missing, or a failure when it is no table."""
    found: object = manifest
    for depth, part in enumerate(parts):
        found = found.get(part, {})
        if not isinstance(found, dict):
            return f"{key(*parts[: depth + 1])} is {shown(found)} in Cargo.toml: it must be a table"
    return found


def kept_on(override: dict, *parts: str) -> list[str]:
    """Nothing when the override leaves overflow checks unset or true, else a failure naming it."""
    if "overflow-checks" not in override or override["overflow-checks"] is True:
        return []
    value = shown(override["overflow-checks"])
    return [f"{key(*parts, 'overflow-checks')} is {value} in Cargo.toml: {WHY}"]


def release_keeps_overflow_checks(manifest: dict) -> list[str]:
    """The release profile turns overflow checks on itself: Cargo's default there is off."""
    release = table(manifest, "profile", "release")
    if isinstance(release, str):
        return [release]
    if release.get("overflow-checks") is True:
        return []
    value = shown(release.get("overflow-checks"))
    return [f"{key('profile', 'release', 'overflow-checks')} is {value} in Cargo.toml: {WHY}"]


def no_package_turns_overflow_checks_off(manifest: dict) -> list[str]:
    """An override for one package, or for every one with `"*"`, inherits them or keeps them on."""
    packages = table(manifest, "profile", "release", "package")
    if isinstance(packages, str):
        return [packages]
    failures = []
    for name, override in sorted(packages.items()):
        named = ("profile", "release", "package", name)
        if isinstance(override, dict):
            failures += kept_on(override, *named)
        else:
            failures.append(f"{key(*named)} is {shown(override)} in Cargo.toml: it must be a table")
    return failures


def build_override_keeps_overflow_checks(manifest: dict) -> list[str]:
    """Build scripts and procedural macros inherit them or keep them on: they write shipped code."""
    override = table(manifest, "profile", "release", "build-override")
    if isinstance(override, str):
        return [override]
    return kept_on(override, "profile", "release", "build-override")


def no_profile_aborts_on_panic(manifest: dict) -> list[str]:
    """Every profile leaves `panic` at Cargo's default, which unwinds, or says so itself."""
    profiles = table(manifest, "profile")
    if isinstance(profiles, str):
        return [profiles]
    failures = []
    for name in sorted(profiles):
        profile = table(manifest, "profile", name)
        if isinstance(profile, str):
            failures.append(profile)
        elif profile.get("panic", "unwind") != "unwind":
            value = shown(profile["panic"])
            failures.append(f"{key('profile', name, 'panic')} is {value} in Cargo.toml: {UNWINDS}")
    return failures


RULES = (
    release_keeps_overflow_checks,
    no_package_turns_overflow_checks_off,
    build_override_keeps_overflow_checks,
    no_profile_aborts_on_panic,
)


def failures_of(manifest: dict) -> list[str]:
    """What every rule refuses, each failure once: a table that is missing fails every rule."""
    return list(dict.fromkeys(failure for rule in RULES for failure in rule(manifest)))


def manifest_in(root: Path) -> dict:
    """The parsed root manifest under root; it raises when the file cannot be read or is no TOML."""
    return tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))


def failures_in(root: Path) -> list[str]:
    """Every failure of the root manifest under root, each led by `FAIL: `."""
    try:
        manifest = manifest_in(root)
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError) as error:
        return [f"FAIL: Cargo.toml cannot be read, so its profiles were not checked: {error}"]
    return [f"FAIL: {failure}" for failure in failures_of(manifest)]


def digest_of(manifest: dict) -> str:
    """A hash of every build profile. JSON keeps the type of a value: `1`, `"1"` and `true` differ.

    It raises TypeError for a date or a time, which JSON lacks and no profile takes.
    """
    form = json.dumps(manifest.get("profile", {}), sort_keys=True)
    return hashlib.sha256(form.encode()).hexdigest()


ACTION = "swatinem/rust-cache@"
DIGEST_STEP = """\
      - id: profiles
        run: |
          digest=$(python3 scripts/check-profiles.py --digest)
          echo "digest=$digest" >> "$GITHUB_OUTPUT"
"""
# No other input: with `shared-key`, for one, the action ignores the key.
CACHE_STEP = re.compile(
    r"      - uses: Swatinem/rust-cache@\S+(?: #.*)?\n"
    r"        with:\n"
    r"          key: \$\{\{ steps\.profiles\.outputs\.digest \}\}\n"
    r"(?:          save-if: .*\n)?"
)


def cache_jobs(workflow: str) -> list[tuple[str, bool]]:
    """Each job that uses the cache action, and whether the digest names every cache of it."""
    lines = [line for line in workflow.split("\n") if line.strip() and line.lstrip()[0] != "#"]
    jobs = []
    # A line two spaces in starts a job; one further out starts something that is no job.
    for part in re.split(r"^(?= {0,2}\S)", "\n".join(lines) + "\n", flags=re.MULTILINE):
        steps = re.split(r"^(?=      - )", part, flags=re.MULTILINE)
        caches = [at for at, step in enumerate(steps) if ACTION in step.casefold()]
        if caches:
            keyed = all(CACHE_STEP.fullmatch(steps[at]) for at in caches)
            named = part.startswith("  ") and keyed and DIGEST_STEP in steps[: caches[0]]
            jobs.append((part.split(":")[0].strip(), named))
    return jobs


def cache_failures_in(root: Path) -> list[str]:
    """Every job under root with a cache that the digest does not name, each led by `FAIL: `."""
    failures = []
    found = False
    for path in sorted((root / ".github" / "workflows").glob("*")):
        if path.suffix not in (".yml", ".yaml"):
            continue
        try:
            jobs = cache_jobs(path.read_text(encoding="utf-8"))
        except (OSError, UnicodeDecodeError) as error:
            return [f"FAIL: {path.name} cannot be read, so its caches were not checked: {error}"]
        found = found or bool(jobs)
        failures += [
            f"FAIL: {path.name}, job {job}: its digest step and the rust-cache step after it must "
            "stand as DIGEST_STEP and CACHE_STEP in scripts/check-profiles.py write them: under an "
            "empty or constant key, a changed profile restores the old cache as a full match"
            for job, named in jobs
            if not named
        ]
    if not found:
        failures.append("FAIL: no job in .github/workflows/ uses rust-cache, so no key was checked")
    return failures


GOOD = '[profile.release]\noverflow-checks = true\npanic = "unwind"\ndebug-assertions = false\n'
WORKSPACE = '[workspace]\nmembers = ["crates/*"]\n'
OFF = "overflow-checks = false\n"
ABORT = 'panic = "abort"\n'
ON = "profile.release.overflow-checks"
# Each case is a manifest and the keys it is refused for, in the order the rules give them.
CASES: dict[str, tuple[str, list[str]]] = {
    "the_release_profile_with_overflow_checks": (GOOD, []),
    "the_shape_of_the_repository_manifest": (
        WORKSPACE + '[profile.dev.package."*"]\ndebug = false\n' + GOOD,
        [],
    ),
    "a_manifest_without_profiles": (WORKSPACE, [ON]),
    "a_release_profile_without_the_key": ('[profile.release]\npanic = "unwind"\n', [ON]),
    "overflow_checks_turned_off": ("[profile.release]\n" + OFF, [ON]),
    "overflow_checks_as_text": ('[profile.release]\noverflow-checks = "true"\n', [ON]),
    "only_the_dev_profile_keeps_them": ("[profile.dev]\noverflow-checks = true\n", [ON]),
    "every_package_turns_them_off": (
        GOOD + '[profile.release.package."*"]\n' + OFF,
        ['profile.release.package."*".overflow-checks'],
    ),
    "one_named_package_turns_them_off": (
        GOOD + "[profile.release.package.oce-graph]\n" + OFF,
        ["profile.release.package.oce-graph.overflow-checks"],
    ),
    "a_package_override_with_text_for_the_value": (
        GOOD + '[profile.release.package.tokio]\noverflow-checks = "false"\n',
        ["profile.release.package.tokio.overflow-checks"],
    ),
    "a_package_that_keeps_them_on": (
        GOOD + "[profile.release.package.tokio]\noverflow-checks = true\nopt-level = 3\n",
        [],
    ),
    "a_package_override_that_sets_something_else": (
        GOOD + '[profile.release.package."*"]\nopt-level = 2\n',
        [],
    ),
    "build_scripts_and_macros_turn_them_off": (
        GOOD + "[profile.release.build-override]\n" + OFF,
        ["profile.release.build-override.overflow-checks"],
    ),
    "a_build_override_with_a_number_for_the_value": (
        GOOD + "[profile.release.build-override]\noverflow-checks = 0\n",
        ["profile.release.build-override.overflow-checks"],
    ),
    "a_build_override_that_sets_something_else": (
        GOOD + "[profile.release.build-override]\nopt-level = 3\n",
        [],
    ),
    "every_failure_is_named": (
        "[profile.release]\n"
        + OFF
        + '[profile.release.package."*"]\n'
        + OFF
        + "[profile.release.package.serde]\n"
        + OFF
        + "[profile.release.build-override]\n"
        + OFF,
        [
            ON,
            'profile.release.package."*".overflow-checks',
            "profile.release.package.serde.overflow-checks",
            "profile.release.build-override.overflow-checks",
        ],
    ),
    "a_release_profile_that_aborts_on_a_panic": (
        "[profile.release]\noverflow-checks = true\n" + ABORT,
        ["profile.release.panic"],
    ),
    "a_dev_profile_that_aborts_on_a_panic": (
        GOOD + "[profile.dev]\n" + ABORT,
        ["profile.dev.panic"],
    ),
    "a_profile_of_our_own_that_aborts_on_a_panic": (
        GOOD + '[profile.site]\ninherits = "release"\n' + ABORT,
        ["profile.site.panic"],
    ),
    "a_profile_of_our_own_that_unwinds": (
        GOOD + '[profile.site]\ninherits = "release"\npanic = "unwind"\n',
        [],
    ),
    "a_panic_setting_that_cargo_does_not_know": (
        GOOD + "[profile.site]\npanic = false\n",
        ["profile.site.panic"],
    ),
    "a_profile_of_our_own_that_is_no_table": (GOOD + "[profile]\nsite = 1\n", ["profile.site"]),
    "a_release_profile_that_is_no_table": ("[profile]\nrelease = 1\n", ["profile.release"]),
    "a_package_override_that_is_no_table": (
        GOOD + "[profile.release.package]\ntokio = false\n",
        ["profile.release.package.tokio"],
    ),
}

PROFILES = (
    WORKSPACE
    + '[workspace.dependencies]\nserde = "1"\n'
    + '[profile.dev.package."*"]\ndebug = 1\nopt-level = 1\n'
    + GOOD
)
# Each case is one edit of the manifest above, and whether the digest stays the same.
EDITS: dict[str, tuple[str, str, bool]] = {
    "a_dependency_added": ('serde = "1"\n', 'serde = "1"\nlog = "0.4"\n', True),
    "a_comment_and_spaces": ("debug = 1\n", "\n# Line tables.\ndebug  =  1  # only\n", True),
    "keys_in_another_order": ("debug = 1\nopt-level = 1\n", "opt-level = 1\ndebug = 1\n", True),
    "tables_in_another_order": (PROFILES, GOOD + PROFILES.removesuffix(GOOD), True),
    "a_release_setting_changed": ('panic = "unwind"', 'panic = "abort"', False),
    "a_package_table_changed": ("debug = 1\n", "debug = 2\n", False),
    "a_package_table_for_another_package": ('package."*"', "package.serde", False),
    "a_build_override_added": (
        GOOD,
        GOOD + "[profile.release.build-override]\nopt-level = 3\n",
        False,
    ),
    "a_profile_of_our_own_added": (GOOD, GOOD + '[profile.site]\ninherits = "release"\n', False),
    "a_number_as_text": ("opt-level = 1", 'opt-level = "1"', False),
    "a_truth_value_as_text": ("overflow-checks = true", 'overflow-checks = "true"', False),
    "a_truth_value_for_a_number": ("debug = 1\n", "debug = true\n", False),
}

KEY = "key: ${{ steps.profiles.outputs.digest }}"
JOB = f"""\
    runs-on: ubuntu-latest
    steps:
      # The key names the build profiles.
{DIGEST_STEP}
      # A cache for this job alone.
      - uses: Swatinem/rust-cache@0123abc # v2
        with:
          {KEY}
          save-if: false
      - run: bash .agents/gate.sh rust
"""
LINT = "on:\n  push:\n\njobs:\n  rust-lint:\n" + JOB
TEST = "\n  # Swatinem/rust-cache@v2 again.\n  rust-test:\n" + JOB
CACHE = JOB[JOB.index("      - uses") : JOB.index("      - run: bash")]
# The steps stay where they are, so both jobs would read as one.
DEEP = JOB.replace("    runs-on:", "      runs-on:").replace("    steps:", "      steps:")
# Each case is a workflow, and the jobs it is refused for.
WORKFLOWS: dict[str, tuple[str, list[str]]] = {
    "both_jobs_take_the_key_from_the_digest": (LINT + TEST, []),
    "a_workflow_without_a_cache": ("jobs:\n  web:\n    steps:\n      - run: npm ci\n", []),
    "a_key_from_a_step_that_is_not_there": (
        LINT + TEST.replace("steps.profiles.", "steps.profile."),
        ["rust-test"],
    ),
    "an_output_with_another_name": (LINT + TEST.replace('"digest=', '"digests='), ["rust-test"]),
    "no_key_in_either_job": (
        (LINT + TEST).replace(f"          {KEY}\n", ""),
        ["rust-lint", "rust-test"],
    ),
    "a_third_job_without_the_digest_step": (
        LINT + TEST + "  rust-docs:\n" + JOB.replace(DIGEST_STEP, ""),
        ["rust-docs"],
    ),
    "a_third_job_with_its_name_in_quotes": (
        LINT + TEST + '  "rust-docs":\n' + JOB.replace(DIGEST_STEP, ""),
        ['"rust-docs"'],
    ),
    "job_names_four_spaces_in": (
        "jobs:\n    rust-lint:\n" + DEEP + "    rust-test:\n" + DEEP.replace(DIGEST_STEP, ""),
        ["jobs"],
    ),
    "the_digest_step_behind_the_cache": (
        LINT + TEST.replace(DIGEST_STEP, "").replace(CACHE, CACHE + DIGEST_STEP),
        ["rust-test"],
    ),
    "a_second_cache_in_a_job_with_another_key": (
        LINT + TEST + CACHE.replace(KEY, "key: rust"),
        ["rust-test"],
    ),
    "a_shared_key_that_replaces_the_key": (
        LINT + TEST.replace(KEY, KEY + "\n          shared-key: rust"),
        ["rust-test"],
    ),
    "a_digest_step_that_may_fail": (
        LINT + TEST.replace(DIGEST_STEP, DIGEST_STEP + "        continue-on-error: true\n"),
        ["rust-test"],
    ),
    "a_cache_step_in_a_form_the_rule_cannot_read": (
        LINT + TEST.replace("- uses: Swatinem", "- name: Cache\n        uses: swatinem"),
        ["rust-test"],
    ),
}


def self_test() -> None:
    failures = []
    for case, (text, refused) in CASES.items():
        got = [failure.split(" ")[0] for failure in failures_of(tomllib.loads(text))]
        if got != refused:
            failures.append(f"FAIL: check-profiles {case}: want {refused}, got {got}")
    # Each rule refuses a profile that is no table on its own, not only through another rule.
    for rule in RULES:
        got = [failure.split(" ")[0] for failure in rule(tomllib.loads("[profile]\nrelease = 1\n"))]
        if got != ["profile.release"]:
            failures.append(f"FAIL: check-profiles {rule.__name__} alone: got {got}")

    digest = digest_of(tomllib.loads(PROFILES))
    for case, (old, new, same) in EDITS.items():
        edited = PROFILES.replace(old, new)
        if edited == PROFILES:
            failures.append(f"FAIL: check-profiles {case}: the edit changes nothing")
        elif (digest_of(tomllib.loads(edited)) == digest) != same:
            want = "the same digest" if same else "another digest"
            failures.append(f"FAIL: check-profiles {case}: want {want}")

    for case, (text, refused) in WORKFLOWS.items():
        got = [job for job, named in cache_jobs(text) if not named]
        if got != refused:
            failures.append(f"FAIL: check-profiles {case}: want {refused}, got {got}")

    with tempfile.TemporaryDirectory() as folder:
        # The whole program, started in another folder than the root of its tree.
        program = Path(folder, "scripts", "check-profiles.py")
        program.parent.mkdir()
        program.write_bytes(Path(__file__).read_bytes())
        manifest = Path(folder, "Cargo.toml")
        workflow = Path(folder, ".github", "workflows", "gate.yaml")
        workflow.parent.mkdir(parents=True)
        workflow.write_text(LINT + TEST)

        def start(text: bytes | None, *arguments: str) -> subprocess.CompletedProcess[str]:
            manifest.unlink(missing_ok=True)
            if text is not None:
                manifest.write_bytes(text)
            command = [sys.executable, program, *arguments]
            return subprocess.run(command, cwd=program.parent, capture_output=True, text=True)

        def run(name: str, text: bytes | None, status: int, says: str) -> None:
            done = start(text)
            if done.returncode != status or says not in done.stdout + done.stderr:
                failures.append(
                    f"FAIL: check-profiles {name}: want status {status} and {says!r}, got status "
                    f"{done.returncode}: {done.stdout}{done.stderr}"
                )

        kept = "The release profile keeps overflow checks on."
        run("a_good_manifest_passes", GOOD.encode(), 0, kept)
        named = f"FAIL: {ON} is false in Cargo.toml: it must stay true"
        run("a_bad_manifest_names_the_key", ("[profile.release]\n" + OFF).encode(), 1, named)
        named = "FAIL: profile.dev.panic is 'abort' in Cargo.toml: it must stay \"unwind\""
        run("a_profile_that_aborts", (GOOD + "[profile.dev]\n" + ABORT).encode(), 1, named)
        unread = "FAIL: Cargo.toml cannot be read, so its profiles were not checked"
        run("a_manifest_that_is_no_toml", b"[profile.release\n", 1, unread)
        run("a_manifest_that_is_no_text", b"\xff\xfe", 1, unread)
        run("a_tree_without_a_manifest", None, 1, unread)

        good = GOOD.encode()
        nightly = workflow.with_name("nightly.yml")
        nightly.write_text(WORKFLOWS["no_key_in_either_job"][0])
        run("a_second_workflow_without_the_key", good, 1, "nightly.yml, job rust-lint: ")
        nightly.unlink()
        workflow.write_text(WORKFLOWS["no_key_in_either_job"][0])
        run("a_cache_without_the_key_names_the_file_and_job", good, 1, "gate.yaml, job rust-lint: ")
        workflow.write_bytes(b"\xff\xfe")
        run("a_workflow_that_is_no_text", good, 1, "FAIL: gate.yaml cannot be read, so its caches")
        workflow.write_text(WORKFLOWS["a_workflow_without_a_cache"][0])
        run("a_tree_in_which_no_job_has_a_cache", good, 1, "FAIL: no job in .github/workflows/ uses")
        workflow.unlink()
        run("a_tree_without_a_workflow", good, 1, "FAIL: no job in .github/workflows/ uses")

        # The digest is one line of hex, or a status and an empty stdout.
        done = start(PROFILES.encode(), "--digest")
        alone = done.stdout == f"{digest}\n" and re.fullmatch(r"[0-9a-f]{64}", digest)
        if done.returncode != 0 or not alone:
            failures.append(f"FAIL: check-profiles the_digest_alone_on_stdout: got {done}")
        for name, text in {
            "no_digest_of_a_manifest_that_is_no_toml": b"[profile.release\n",
            "no_digest_of_a_manifest_that_is_no_text": b"\xff\xfe",
            "no_digest_of_a_date": b"[profile.release]\nopt-level = 2026-12-22\n",
            "no_digest_without_a_manifest": None,
        }.items():
            done = start(text, "--digest")
            named = done.stderr.startswith("FAIL: Cargo.toml gives no digest of its profiles: ")
            if done.returncode != 1 or done.stdout or not named:
                failures.append(f"FAIL: check-profiles {name}: got {done}")
    if failures:
        sys.exit("\n".join(failures))
    print("Profile rules hold.")


def check() -> None:
    failures = failures_in(ROOT) + cache_failures_in(ROOT)
    if failures:
        sys.exit("\n".join(failures))
    print("The release profile keeps overflow checks on.")
    print("No profile turns a panic into an abort.")
    print("The build profiles name every Rust cache.")


def print_digest() -> None:
    try:
        digest = digest_of(manifest_in(ROOT))
    except (OSError, ValueError, TypeError) as error:
        sys.exit(f"FAIL: Cargo.toml gives no digest of its profiles: {error}")
    print(digest)


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif sys.argv[1:] == ["--digest"]:
        print_digest()
    elif not sys.argv[1:]:
        check()
    else:
        sys.exit("usage: python3 scripts/check-profiles.py [--self-test | --digest]")
