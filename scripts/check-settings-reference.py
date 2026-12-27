#!/usr/bin/env python3
"""Hold the guide's list of the settings to the settings register of the node.

    python3 scripts/check-settings-reference.py              check the page and the register (gate hygiene)
    python3 scripts/check-settings-reference.py --write      write the rows of the page anew, then check
    python3 scripts/check-settings-reference.py --self-test  check its own cases (gate hygiene)

The register is a table in Rust, crates/kelva-base/src/settings/register.rs. A test of that crate holds
settings-register.json beside it to the table, and this reads the file. It refuses:

- a setting without an owning note, one whose note is not in the list docs/design/README.md, and one without bounds;
- a setting without a row in the table of the page, a row without a setting, and two rows for one;
- a row whose default, bounds (those of a part too), unit or safer direction is not that of the register;
- a row where nobody has written what the setting is;
- a table that a reader would see otherwise than this does: another line of dashes than this writes, and rows that no
  empty line ends;
- whatever it has no words for: a field, a type of value, a direction, a physical unit, a fixed floor. The
  setting that brings the first one brings its words here, so that the page leaves nothing out unnoticed.

It does not see whether the words that people write say what the register does, there or on another page. Why a part has
bounds of its own is among them: the register has a sentence for it, and the page says it in its own words.
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REGISTER = "crates/kelva-base/settings-register.json"
TABLE = "crates/kelva-base/src/settings/register.rs"
PAGE = "guide/src/content/docs/configure/settings.md"
NOTES = "docs/design"
# A row of the list of the design notes. scripts/check-design-index.py holds the list.
NOTE = re.compile(r"^\| [^|]*\(`([a-z0-9-]+)`\) \|", re.M)
SCRIPT = "scripts/check-settings-reference.py"
WRITE_REGISTER = "KELVA_WRITE_SETTINGS_REGISTER=1 cargo nextest run -p kelva-base the_file_with_the_settings"

COLUMNS = ("Setting", "Default", "Bounds", "Safer")
# The first cell of a row: the key, and below it what the setting is, which a person writes. This writes all the rest.
SETTING = re.compile(r"`([^`]+)`<br>(.*)")
SAFER = {"lower": "Lower", "none": "Neither"}
UNITS = ((3_600_000, "hour"), (60_000, "minute"), (1_000, "second"), (1, "millisecond"))
FIELDS = set(
    "key value unit safer_direction widens_remote_reach always_an_authority_change scopes personal group "
    "is_a_safety_group changed takes_effect owning_note".split()
)
FIGURE = {"default", "lowest", "highest", "fixed_floor", "narrower"}
OF_A_PART = {"part", "lowest", "highest", "reason"}
ADVICE = f"""\
Write the rows of {PAGE} anew:
    python3 {SCRIPT} --write
What a setting is you write there yourself, and whether it can be changed (guide/README.md, "The list of the settings")."""


class Refused(Exception):
    """What is wrong, for a person."""


def no_words(what: str) -> Refused:
    return Refused(f"the page has no words for {what} yet. Add them in {SCRIPT}")


def once(pairs: list[tuple[str, object]]) -> dict[str, object]:
    """An object of JSON, whose keys Python would otherwise take twice."""
    found = dict(pairs)
    if len(found) != len(pairs):
        raise Refused(f"{REGISTER} has a key twice in one object, among {sorted(found)}")
    return found


def duration(ms: int) -> str:
    """In the largest unit that leaves no rest, so that two durations never read the same."""
    size, name = next((size, name) for size, name in UNITS if ms % size == 0)
    return f"{ms // size} {name}" + ("" if ms == size else "s")


def written(setting: dict) -> tuple[str, str, str]:
    """The default, the bounds and the safer direction of a setting, as the page has them."""
    if set(setting) != FIELDS:
        raise Refused(f"it has other fields than {SCRIPT} knows: {sorted(set(setting) ^ FIELDS)}. Change that there")
    if setting["unit"] is not None:
        raise no_words(f"the unit {setting['unit']!r}")
    if setting["safer_direction"] not in SAFER:
        raise no_words(f"the direction {setting['safer_direction']!r}")
    safer = SAFER[setting["safer_direction"]]
    [(kind, value)] = setting["value"].items()
    if kind == "text":
        if set(value) != {"default", "longest", "characters"}:
            raise Refused("it has no bounds: a text has the most characters and which ones they may be")
        return f"`{value['default']}`", f"At most {value['longest']} characters: {value['characters']}", safer
    if kind not in ("count", "duration_ms"):
        raise no_words(f"the type {kind!r}")
    if set(value) != FIGURE or None in (value["lowest"], value["highest"]):
        raise Refused("it has no bounds: a figure has a lowest and a highest value")
    if value["fixed_floor"] is not None:
        raise no_words("a fixed floor")
    show = str if kind == "count" else duration
    bounds = f"{show(value['lowest'])} to {show(value['highest'])}"
    for own in value["narrower"]:
        if set(own) != OF_A_PART:
            raise no_words(f"other fields of the bounds of a part: {sorted(set(own) ^ OF_A_PART)}")
        bounds += f". For `{own['part']}`: {show(own['lowest'])} to {show(own['highest'])}"
    return show(value["default"]), bounds, safer


def read_register(text: str, notes: set[str]) -> dict[str, tuple[str, str, str]]:
    """What the page has to have for each setting, by its key and in the order of the register."""
    try:
        return rows_of(json.loads(text, object_pairs_hook=once)["settings"], notes)
    except (ValueError, LookupError, TypeError, AttributeError) as why:
        raise Refused(f"{REGISTER} is not as the test writes it ({why!r}). Write it anew:\n    {WRITE_REGISTER}") from why


def rows_of(settings: list[dict], notes: set[str]) -> dict[str, tuple[str, str, str]]:
    if not settings:
        raise Refused(f"{REGISTER} has no setting, so nothing was checked")
    found, wrong = {}, []
    for setting in settings:
        key, note = setting.get("key"), setting.get("owning_note")
        if not note:
            wrong.append(f"{key}: it has no owning note")
        elif note not in notes:
            wrong.append(f"{key}: its owning note {note} is not in the list {NOTES}/README.md, so correct it in {TABLE}")
        try:
            found[key] = written(setting)
        except Refused as why:
            wrong.append(f"{key}: {why}")
    if wrong:
        raise Refused("\n".join(wrong))
    return found


def line_of(cells: tuple[str, ...]) -> str:
    return f"| {' | '.join(cells)} |"


def read_page(page: str) -> tuple[list[str], dict[str, tuple[str, ...]], list[str]]:
    """The lines before the rows of the table, the words of a person and the other cells for each key, and the lines after."""
    lines = page.split("\n")
    heads = [at for at, line in enumerate(lines) if line == line_of(COLUMNS)]
    if len(heads) != 1:
        raise Refused(f"{PAGE} has {len(heads)} tables with this line at the top, not one:\n{line_of(COLUMNS)}")
    start = end = heads[0] + 2
    dashes = line_of(("---",) * len(COLUMNS))
    if lines[start - 1 : start] != [dashes]:
        raise Refused(f"{PAGE}:{start}: the line below the head of the table is not this one:\n{dashes}")
    while end < len(lines) and lines[end].startswith("|"):
        end += 1
    # Markdown takes a line without a | at its beginning for one more row, and an indented one too.
    if lines[end : end + 1] not in ([], [""]):
        raise Refused(f"{PAGE}:{end + 1}: a row begins with a | and no space before it, and an empty line ends the table")
    rows = {}
    for number, line in enumerate(lines[start:end], start + 1):
        first, *others = [cell.strip() for cell in line.strip().split("|")[1:-1]] or [""]
        setting = SETTING.fullmatch(first)
        if not setting or len(others) != len(COLUMNS) - 1:
            raise Refused(f"{PAGE}:{number}: a row has {len(COLUMNS)} cells without a | in one, and begins with `key`<br>")
        key, words = setting.groups()
        if key in rows:
            raise Refused(f"{PAGE}:{number}: {key} has a row already. Take away the one whose words are wrong")
        rows[key] = (words, *others)
    return lines[:start], rows, lines[end:]


def compare(register: dict[str, tuple[str, str, str]], page: str) -> tuple[list[str], str]:
    """What is wrong with the page, and the page as it is with rows that are written anew."""
    before, old, after = read_page(page)
    wrong = [
        f"{key}: the page has a row for it, and the register has no such setting. Its words: {old[key][0]}"
        for key in old.keys() - register
    ]
    anew = []
    for key, cells in register.items():
        words, *others = old.get(key, [""])
        anew.append(line_of((f"`{key}`<br>{words}", *cells)))
        if key not in old:
            wrong.append(f"{key}: the page has no row for it")
            continue
        if not words:
            wrong.append(f"{key}: nobody has written what it is, below its name in the page")
        for column, has, should in zip(COLUMNS[1:], others, cells):
            if has != should:
                wrong.append(f"{key}: under {column} the page has {has!r}, and the register {should!r}")
    written_anew = "\n".join(before + anew + after)
    if not wrong and written_anew != page:
        wrong.append(f"{PAGE}: the rows are in another order than the register, or in another form than this script writes")
    return sorted(wrong), written_anew


def run(write: bool) -> int:
    notes = {f"{NOTES}/{name}.md" for name in NOTE.findall((ROOT / NOTES / "README.md").read_text(encoding="utf-8"))}
    # A file that is not there is refused like an empty one.
    register, page = (path.read_text(encoding="utf-8") if path.is_file() else "" for path in (ROOT / REGISTER, ROOT / PAGE))
    try:
        register = read_register(register, notes)
        wrong, anew = compare(register, page)
        if write and anew != page:
            print("\n".join(wrong), f"\nWrote the rows of {PAGE} anew.", sep="")
            (ROOT / PAGE).write_text(anew, encoding="utf-8")
            wrong, _ = compare(register, anew)
    except Refused as why:
        print(f"FAIL: the list of the settings cannot be held to the register:\n{why}", file=sys.stderr)
        return 1
    if wrong:
        print("FAIL: the guide's list of the settings is not the register's:", *wrong, ADVICE, sep="\n", file=sys.stderr)
        return 1
    print(f"The guide's list has the {len(register)} settings of the register.")
    return 0


REST = (
    '"widens_remote_reach": false, "always_an_authority_change": false, "scopes": ["node", "part"], "personal": false,'
    ' "group": "Platform", "is_a_safety_group": true, "changed": "operated", "takes_effect": "at_once"'
)
CASE_REGISTER = f"""{{"settings": [
{{"key": "example.doors", "value": {{"count": {{"default": 3, "lowest": 1, "highest": 20, "fixed_floor": null,
  "narrower": []}}}}, "unit": null, "safer_direction": "lower", "owning_note": "docs/design/doors.md", {REST}}},
{{"key": "example.wait", "value": {{"duration_ms": {{"default": 60000, "lowest": 100, "highest": 5400000, "fixed_floor": null,
  "narrower": [{{"part": "api", "lowest": 1000, "highest": 7200000, "reason": "It is the only one."}}]}}}},
  "unit": null, "safer_direction": "none", "owning_note": "docs/design/waits.md", {REST}}},
{{"key": "example.zone", "value": {{"text": {{"default": "Etc/UTC", "longest": 64, "characters": "letters and /"}}}},
  "unit": null, "safer_direction": "none", "owning_note": "docs/design/doors.md", {REST}}}
]}}"""
DOORS = "| `example.doors`<br>How many doors. | 3 | 1 to 20 | Lower |\n"
WAIT = (
    "| `example.wait`<br>How long it waits. | 1 minute | 100 milliseconds to 90 minutes. For `api`: 1 second to 2 hours"
    " | Neither |\n"
)
ZONE = "| `example.zone`<br>Where it is. | `Etc/UTC` | At most 64 characters: letters and / | Neither |\n"
DASHES = "| --- | --- | --- | --- |\n"
HEAD = f"| Setting | Default | Bounds | Safer |\n{DASHES}"
CASE_PAGE = f"Some words.\n\n{HEAD}{DOORS}{WAIT}{ZONE}\n| Another | table |\n| --- | --- |\n| of | the page |\n"
CASE_NOTES = {"docs/design/doors.md", "docs/design/waits.md"}
CASE_LIST = "| Note | Issue |\n| --- | --- |\n| Doors (`doors`) | none |\n| The wait (`waits`) | none |\n"
WAITS_NOTE = '"owning_note": "docs/design/waits.md"'
# Each case: the text that is changed, what stands there before and after, and the one finding.
CASES = {
    "a_setting_without_a_row": (PAGE, WAIT, "", "example.wait: the page has no row"),
    "a_row_without_a_setting": (PAGE, WAIT, WAIT + WAIT.replace("wait`", "gone`"), "such setting. Its words: How long it waits."),
    "a_row_without_its_first_mark": (PAGE, ZONE, ZONE + "`example.more`<br>More. | 1 | 1 to 2 | Lower\n", ":8: a row begins"),
    "a_row_that_is_indented": (PAGE, WAIT, " " + WAIT, ":6: a row begins"),
    "words_right_below_the_table": (PAGE, ZONE, ZONE + "Some words.\n", ":8: a row begins"),
    "a_table_with_a_dash_too_few": (PAGE, HEAD, HEAD.replace(DASHES, "| --- | --- | --- |\n"), ":4: the line below"),
    "a_table_without_its_dashes": (PAGE, HEAD, HEAD.replace(DASHES, ""), ":4: the line below the head"),
    "a_page_that_ends_with_the_head": (PAGE, CASE_PAGE, HEAD.split("\n")[0], ":2: the line below the head"),
    "a_row_with_an_old_default": (PAGE, "| 3 |", "| 4 |", "example.doors: under Default the page has '4'"),
    "a_row_with_an_old_bound": (PAGE, "1 to 20", "1 to 21", "example.doors: under Bounds the page has '1 to 21'"),
    "a_row_with_an_old_bound_of_a_part": (PAGE, "2 hours", "3 hours", "example.wait: under Bounds"),
    "a_row_without_the_bounds_of_a_part": (PAGE, ". For `api`: 1 second to 2 hours", "", "example.wait: under Bounds"),
    "a_row_with_another_unit": (PAGE, "| 1 minute |", "| 1 second |", "and the register '1 minute'"),
    "a_row_with_another_direction": (PAGE, "| Lower |", "| Neither |", "example.doors: under Safer the page has 'Neither'"),
    "a_row_with_another_text": (PAGE, "| `Etc/UTC` |", "| `UTC` |", "example.zone: under Default"),
    "a_row_that_nobody_explains": (PAGE, "How long it waits.", "", "example.wait: nobody has written what it is"),
    "two_rows_for_one_setting": (PAGE, WAIT, WAIT + WAIT, ":7: example.wait has a row already"),
    "rows_in_another_order": (PAGE, DOORS + WAIT, WAIT + DOORS, "in another order"),
    "a_cell_with_a_line_in_it": (PAGE, "How many doors.", "How many | doors.", ":5: a row has 4 cells"),
    "a_row_without_a_key": (PAGE, "`example.doors`", "Doors", ":5: a row has 4 cells"),
    "a_page_without_the_table": (PAGE, HEAD, "", "has 0 tables"),
    "a_page_with_the_table_twice": (PAGE, "Some words.\n", HEAD, "has 2 tables"),
    "a_default_that_has_changed": (REGISTER, '"default": 3', '"default": 5', "has '3', and the register '5'"),
    "a_bound_that_has_changed": (REGISTER, "5400000", "5400001", "5400001 milliseconds"),
    "a_setting_without_a_note": (REGISTER, f"{WAITS_NOTE}, ", "", "example.wait: it has no owning note"),
    "a_setting_with_an_empty_note": (REGISTER, WAITS_NOTE, '"owning_note": ""', "example.wait: it has no owning note"),
    "a_note_that_is_no_file": (REGISTER, "waits.md", "Waits.md", "example.wait: its owning note docs/design/Waits.md is not"),
    "a_note_outside_of_the_notes": (REGISTER, "docs/design/waits.md", "docs/design/../x.md", "x.md is not in the list"),
    "a_figure_without_a_bound": (REGISTER, '"highest": 20, ', "", "example.doors: it has no bounds"),
    "a_figure_whose_bound_is_nothing": (REGISTER, '"lowest": 1,', '"lowest": null,', "example.doors: it has no bounds"),
    "a_text_without_a_longest": (REGISTER, '"longest": 64, ', "", "example.zone: it has no bounds"),
    "a_direction_without_words": (REGISTER, '"lower"', '"higher"', "example.doors: the page has no words for the dir"),
    "a_type_without_words": (REGISTER, '"count"', '"ratio"', "for the type 'ratio' yet. Add them in"),
    "a_unit_without_words": (REGISTER, '[]}}, "unit": null', '[]}}, "unit": "DEG_C"', "no words for the unit 'DEG_C'"),
    "a_fixed_floor_without_words": (REGISTER, '20, "fixed_floor": null', '20, "fixed_floor": 1', "for a fixed floor"),
    "a_field_that_is_new": (REGISTER, '"key": "example.wait"', '"key": "example.wait", "a": 1', "has other fields than scripts/"),
    "a_field_of_a_part_that_is_new": (REGISTER, '"part": "api"', '"part": "api", "a": 1', "no words for other fields of the bounds"),
    "a_key_twice_in_one_object": (REGISTER, '"default": 3', '"default": 3, "default": 3', "has a key twice"),
    "a_register_without_a_setting": (REGISTER, CASE_REGISTER, '{"settings": []}', "has no setting"),
    "a_register_that_is_empty": (REGISTER, CASE_REGISTER, "", "Write it anew:\n    KELVA_WRITE_SETTINGS_REGISTER=1"),
    "a_register_that_is_no_json": (REGISTER, CASE_REGISTER, "{ no", "Write it anew"),
    "a_register_without_settings": (REGISTER, CASE_REGISTER, "{}", "Write it anew"),
    "a_register_that_is_a_list": (REGISTER, CASE_REGISTER, "[]", "Write it anew"),
    "a_setting_that_is_a_number": (REGISTER, CASE_REGISTER, '{"settings": [1]}', "Write it anew"),
}


def self_test() -> list[str]:
    def findings(register: str, page: str) -> tuple[list[str], str]:
        try:
            return compare(read_register(register, CASE_NOTES), page)
        except Refused as why:
            return [str(why)], page

    failures = []

    def hold(name: str, holds: bool, got: object) -> None:
        if not holds:
            failures.append(f"FAIL: check-settings-reference {name}: got {got}")

    same = findings(CASE_REGISTER, CASE_PAGE)
    hold("a_page_that_is_right", same == ([], CASE_PAGE), same)
    for name, (where, old, new, want) in CASES.items():
        texts = {REGISTER: CASE_REGISTER, PAGE: CASE_PAGE}
        hold(f"{name}, the text that it changes", texts[where].count(old) == 1, texts[where].count(old))
        texts[where] = texts[where].replace(old, new)
        wrong, _ = findings(texts[REGISTER], texts[PAGE])
        hold(name, len(wrong) == 1 and want in wrong[0], wrong)

    # What it writes: the words of a person stay, a new setting waits for them, and no row is left over.
    changed = CASE_REGISTER.replace('"default": 3', '"default": 5').replace("example.wait", "example.pause")
    pause = WAIT.replace("wait`", "pause`").replace("How long it waits.", "")
    want = CASE_PAGE.replace("| 3 |", "| 5 |").replace(WAIT, pause)
    got = findings(changed, CASE_PAGE)[1]
    hold("rows_written_anew", got == want, got)
    left = findings(changed, got)[0]
    hold("a_new_row_waits_for_words", len(left) == 1 and "example.pause: nobody has written" in left[0], left)

    # As a program, so that a finding is told and ends it with 1.
    with tempfile.TemporaryDirectory() as tmp:
        files = {name: Path(tmp, name) for name in ("scripts/check.py", REGISTER, PAGE, f"{NOTES}/README.md")}
        for file in files.values():
            file.parent.mkdir(parents=True, exist_ok=True)
            file.touch()
        shutil.copy(__file__, files["scripts/check.py"])
        files[f"{NOTES}/README.md"].write_text(CASE_LIST, encoding="utf-8")
        old = CASE_PAGE.replace("| 3 |", "| 4 |")
        renamed, without = CASE_PAGE.replace("wait`", "gone`"), CASE_PAGE.replace("How long it waits.", "")
        for name, register, page, arguments, code, said in (
            ("says_that_all_is_right", CASE_REGISTER, CASE_PAGE, [], 0, "has the 3 settings"),
            ("ends_with_1_and_says_how_to_write", CASE_REGISTER, old, [], 1, "check-settings-reference.py --write"),
            ("writes_the_page", CASE_REGISTER, old, ["--write"], 0, "example.doors: under Default"),
            ("writes_no_table_without_its_dashes", CASE_REGISTER, old.replace(DASHES, ""), ["--write"], 1, ":4: the line"),
            ("prints_the_words_that_it_takes_away", CASE_REGISTER, renamed, ["--write"], 1, "Its words: How long it waits."),
            ("refuses_a_register_that_is_not_there", None, CASE_PAGE, ["--write"], 1, "Write it anew"),
            ("refuses_a_word_that_it_does_not_know", CASE_REGISTER, old, ["--wite"], 2, "usage"),
        ):
            files[PAGE].write_text(page, encoding="utf-8")
            files[REGISTER].unlink(missing_ok=True)
            if register:
                files[REGISTER].write_text(register, encoding="utf-8")
            command = [sys.executable, files["scripts/check.py"], *arguments]
            ran = subprocess.run(command, capture_output=True, encoding="utf-8")
            left = files[PAGE].read_text(encoding="utf-8")
            want = {"writes_the_page": CASE_PAGE, "prints_the_words_that_it_takes_away": without}.get(name, page)
            is_right = ran.returncode == code and said in ran.stdout + ran.stderr and "Traceback" not in ran.stderr
            hold(name, is_right and left == want, (ran, left))
    return failures


def main(arguments: list[str]) -> int:
    if arguments == ["--self-test"]:
        if failures := self_test():
            print("\n".join(failures), file=sys.stderr)
            return 1
        print("The check of the guide's list of settings refuses what it should.")
        return 0
    if arguments not in ([], ["--write"]):
        print("usage: python3 scripts/check-settings-reference.py [--write | --self-test]", file=sys.stderr)
        return 2
    return run(write=bool(arguments))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
