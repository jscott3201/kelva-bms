#!/usr/bin/env python3
"""Keep the design index, the links into the design notes and the threat model's case numbers whole.

`docs/design/README.md` is how a person or an agent finds a note, and the path rules in
`.claude/rules/` point each crate at the notes they restate. This check refuses a note in
`docs/design/` that the index does not link, and a relative link in the index, in a note or in a
path rule that leads to no file. A note that is added or renamed therefore cannot drop out of the
index, and a rule cannot keep pointing at a note that moved.

It also refuses a path rule over 12 KiB. An agent loads every rule whose paths match before it has
read a line of the note, so a rule holds what binds the code that is there or about to be, and the
detail of a later release waits in its note.

And it holds the case numbers of the threat model, because the other notes and the path rules cite
them, and two design changes that are open at once can each take the next free number. A case is a
row of a table in `docs/design/threat-model.md` whose first cell is a letter and a number and nothing
else. An adversary is a row whose first cell begins with a number and a full stop (`K1. Someone on
...`) and whose letter no case has, so that a case that is reworded to that form does not become one. It
is not a case, but a citation of it names something that exists. This check refuses a number that two
cases have, a threat model in which it finds no case, and a cited number that no case and no such
adversary has.

A number is a letter with one or two digits. It is cited in a bracket of the kind that is described
below these places, or when the same sentence has the words "threat model" or the file's name, also as a
link or in a code span, and it stands in one of these places:

- right behind the name: "threat model F6", "the threat model's S11", "(threat-model.md, F10)";
- right before it, joined by "of", "in" or a bracket that holds only the name: "B21 in the threat
  model", "S2 (threat-model.md)";
- before it, joined in the same way, with up to four words in lower case between: "the S6 egress guard
  of the threat model";
- at most `REACH` characters from it: alone in brackets, "(F7)", behind a word for a case,
  "requirements L1 to L7", or between "its" and such a word, "its S1 and S2 cases".

Right beside the name any letter counts. In the last two places the letter must be one that a case has,
because other notes cite lists of their own in this way, "(K3)". The letter of an adversary does not
count as one.

In a file whose first heading names the threat model, as `security.md` in the path rules does, a
bracket that begins with a number, or with a list that holds one, cites wherever it stands outside code,
however far the name is: "(F7)", "(F6, AIO-825)", "(S1 to S12)", "(F6; F7)", "(F7, from v0.6)". The one
exception is a short form, "Guideline 7 (F7)". The list must end at ")", "," or ";", and a ";" may join a
further one. The letter must again be one that a case has. The first heading is the first line that
begins with `# ` outside the front matter and fenced code; a fence that is not closed hides nothing, a
heading in an HTML comment counts, and behind a byte order mark no front matter is found.

A list with commas, "and" or "or" is read whole. So is a range with "to", "-" or "–", of which only the
two ends are checked. The lines of a wrapped paragraph are read as one text.

The check does not see a number in any other place: "where S6 starts", one that begins a clause ("In
the threat model, F6 says ..."), one before a bracket that holds more than the name ("B21
(threat-model.md, section 6)"), or one in a later sentence than the name. Where the first heading names
the threat model, a bracket as above is seen in these places too, but not "(see F7)", "(case B21)" far
from the name, "(F1/F7)", "(F1 & F7)" or a number behind words, as in "(F1, from v0.6, F7)".

It takes anything of the same form in one of these places for a case: Guideline 36 in "the G36 rules of
the threat model", or a register type or another list's number alone in brackets, "(U16)", or at the
front of a bracket in a file whose first heading names it, when a case has its letter. Put such a thing
in a code span, where no number is read, or write it in words.

It reads inline links and images. Reference-style links, anchors inside a file and angle-bracket
targets with spaces are not checked. Links and numbers in fenced code and in inline code are quoted
text, not links or citations.

Run with no argument it checks its own cases first, then the tree.
"""

from __future__ import annotations

import re
import sys
import tempfile
from pathlib import Path

# An inline Markdown link or image: the target runs to the first closing parenthesis or space.
LINK = re.compile(r"\]\(\s*<?([^)\s>]+)>?(?:\s+\"[^\"]*\")?\s*\)")
# Fenced code and inline code are quoted text, not links. A fence closes on the same run of marks.
FENCE = re.compile(r"^(`{3,}|~{3,}).*?^\1", re.S | re.M)
INLINE_CODE = re.compile(r"`[^`\n]*`")
# The settings before a Markdown text, between two lines of dashes. A `# ` line there is a comment.
FRONT_MATTER = re.compile(r"\A---$.*?^---$", re.S | re.M)
HEADING = re.compile(r"^# .*", re.M)
# The most bytes one path rule may hold.
RULE_LIMIT = 12 * 1024

THREAT_MODEL = "docs/design/threat-model.md"
# A table row that is a case: its first cell holds the number alone, bold or not.
CASE = re.compile(r" {0,3}\|[ \t]*\**([A-Z]\d+)\**[ \t]*\|")
# A table row that is an adversary: its first cell begins with the number and a full stop.
ADVERSARY = re.compile(r" {0,3}\|[ \t]*\**([A-Z]\d+)\. ")
# The threat model by name or by file, once `plain` has reduced a link to it to its name.
NAME = re.compile(r"threat[ -]model(?:\.md)?(?!\w)", re.I)
# The most characters between the name and a number that does not stand beside it.
REACH = 100
NUMBER = r"(?<!\w)[A-Z]\d{1,2}(?!\w|\.\d)"
KIND = r"(?i:cases?|rows?|tests?|suites?|findings?|requirements?)"
# What a list of citations holds: numbers, and the other things people cite beside them.
ITEM = rf"(?:{NUMBER}|(?:owner )?(?:question|section) \d+|AIO-\d+)"
ITEMS = rf"{ITEM}(?:(?:, (?:and |or )?| (?:and|or|to) | ?[-–] ?){ITEM})*"
# Behind the name. After a punctuation mark the list must end at one too: "(threat-model.md, F10)"
# cites, and "In the threat model, G36 is ..." begins a clause. "In the threat model, G36, the ..." has
# the form of the first and is read as one.
BEHIND = re.compile(
    rf"(?:['’]s)?(?: note)?(?: as)? {ITEMS}|\)? ?[,:;|] {ITEMS}(?= ?[^\w\s]| ?$)"
)
# Before the name, right beside it and with words between. A bracket that also holds a number cites
# that one, and not what stands before it: "a reading arrives as F32 (threat model F2)".
JOINT = r" (?:in|of) (?:the )?$"
BEFORE = re.compile(rf"{ITEMS}(?: {KIND})?{JOINT}")
WORDS_BEFORE = re.compile(rf"{ITEMS}(?:['’]s)?(?: [a-z][\w-]*){{0,4}}{JOINT}")
# The start of a bracket that holds only the name, alone or on both sides of a link's text.
NAME_ONLY = re.compile(rf" \((?=(?:{NAME.pattern}[^()\d]* )?{NAME.pattern}\))", re.I)
# Where the first heading names the threat model: a bracket that begins with a list, whatever follows.
BRACKET = re.compile(rf"\({ITEMS}(?:; ?{ITEMS})*(?=[),;])")
# Near the name, on either side.
NEAR = re.compile(rf"\({ITEMS}\)|\b{KIND} {ITEMS}|\bits {ITEMS} {KIND}")
# Where a paragraph, a table row, a list item, a heading or a quotation begins.
BLOCK = re.compile(r"\n(?=[ \t]*(?:\n|[|#>]|[-*+] |\d+[.)] ))")
SENTENCE = re.compile(r"(?<=[.!?]) |(?<=[.!?][)”\"]) ")
# A bracket that only shortens the guideline before it, as in "Guideline 36 (G36)".
SHORT_FORM = re.compile(r"\b((?i:guideline) (\d+)) \([A-Z]\2\)")
TEXT_LINK = re.compile(r"\[([^\[\]]*)\]\(([^()\s]*)\)")


def targets(text: str) -> list[str]:
    """The relative link targets in one Markdown text, without their anchors."""
    found = []
    for target in LINK.findall(INLINE_CODE.sub("", FENCE.sub("", text))):
        if re.match(r"^[a-z][a-z0-9+.-]*:", target, re.I) or target.startswith("#"):
            continue  # a URL, a mail address or an anchor in the same file
        found.append(target.split("#", 1)[0])
    return found


def plain(block: str) -> str:
    """One block of Markdown as a line of text, with the name on both sides of each link to the file.

    A bracket that holds only the name reads as "of" the name.
    """

    def name(link: re.Match[str]) -> str:
        named = re.search(r"(?:^|/)threat-model\.md(?:#|$)", link[2])
        return f"threat model {link[1]} threat model" if named else link[1]

    def code(span: re.Match[str]) -> str:
        return "threat model" if span[0].endswith("threat-model.md`") else "code"

    text = SHORT_FORM.sub(r"\1", " ".join(block.split()).replace("*", ""))
    return NAME_ONLY.sub(" of ", TEXT_LINK.sub(name, INLINE_CODE.sub(code, text)))


def headed(text: str) -> bool:
    """Whether the first heading of one Markdown text names the threat model."""
    heading = HEADING.search(FENCE.sub("", FRONT_MATTER.sub("", text)))
    return heading is not None and NAME.search(plain(heading[0])) is not None


def cited(text: str, letters: set[str]) -> list[str]:
    """The numbers one Markdown text cites as cases of the threat model, whose cases have `letters`."""
    beside: list[str] = []  # Right beside the name, where any letter counts.
    around: list[str] = []  # Further away, where only a letter that a case has counts.
    everywhere = headed(text)  # Then a bracket counts however far the name is.
    for block in BLOCK.split(FENCE.sub("", text)):
        if everywhere:
            around += BRACKET.findall(plain(block))
        for sentence in SENTENCE.split(plain(block)):
            gaps = NAME.split(sentence)
            # Each gap between two names lies behind the one and before the other. A cut at the reach
            # takes the whole word away, so F10 never reads as F1, nor "units S0" as "its S0".
            for gap in gaps[1:]:
                near = gap if len(gap) <= REACH else gap[:REACH].rpartition(" ")[0]
                beside += [match[0] for match in [BEHIND.match(gap)] if match]
                around += [match[0] for match in NEAR.finditer(near)]
            for gap in gaps[:-1]:
                near = gap if len(gap) <= REACH else gap[-REACH:].partition(" ")[2]
                beside += [match[0] for match in [BEFORE.search(near)] if match]
                around += [match[0] for match in [WORDS_BEFORE.search(near), *NEAR.finditer(near)] if match]
    numbers = re.findall(NUMBER, " ".join(beside))
    numbers += [number for number in re.findall(NUMBER, " ".join(around)) if number[0] in letters]
    return list(dict.fromkeys(numbers))


def case_problems(texts: dict[str, str]) -> list[str]:
    """Every number two cases have and every cited number that is not there, in `texts` by their paths."""
    if THREAT_MODEL not in texts:
        return [f"{THREAT_MODEL}: there is no threat model to read the cases from"]
    cases: dict[str, list[str]] = {}
    for number, line in enumerate(texts[THREAT_MODEL].split("\n"), 1):
        if case := CASE.match(line):
            cases.setdefault(case[1], []).append(str(number))
    if not cases:
        return [f"{THREAT_MODEL}: no table row has a case number alone in its first cell"]
    found = [
        f"{THREAT_MODEL}: more than one case is {case}, on lines {' and '.join(lines)}"
        for case, lines in cases.items()
        if len(lines) > 1
    ]
    letters = {case[0] for case in cases}
    rows = [row[1] for line in texts[THREAT_MODEL].split("\n") if (row := ADVERSARY.match(line))]
    exist = set(cases) | {number for number in rows if number[0] not in letters}
    for source, text in texts.items():
        if source != THREAT_MODEL:
            unknown = [number for number in cited(text, letters) if number not in exist]
            found += [
                f"{source}: cites {number}, which is no case or adversary of the threat model"
                for number in unknown
            ]
    return found


def problems(root: Path) -> list[str]:
    """Every way the tree under `root` breaks the rules above, as one line each."""
    design = root / "docs" / "design"
    index = design / "README.md"
    if not index.is_file():
        return ["docs/design/README.md: the design index is missing"]
    found: list[str] = []
    linked: set[Path] = set()
    texts: dict[str, str] = {}
    notes = [note for note in sorted(design.glob("*.md")) if note.is_file()]
    rules = [rule for rule in sorted((root / ".claude" / "rules").glob("*.md")) if rule.is_file()]
    for source in dict.fromkeys([index, *notes, *rules]):
        try:
            text = source.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:
            found.append(f"{source.relative_to(root)}: cannot be read ({type(error).__name__})")
            continue
        texts[source.relative_to(root).as_posix()] = text
        for target in targets(text):
            path = (source.parent / target).resolve()
            if source == index:
                linked.add(path)
            if not path.exists():
                found.append(f"{source.relative_to(root)}: the link to {target} leads to no file")
    for rule in rules:
        size = rule.stat().st_size
        if size > RULE_LIMIT:
            found.append(
                f"{rule.relative_to(root)}: {size} bytes, over the limit of {RULE_LIMIT}; "
                "leave the detail of a later release in its note"
            )
    for note in notes:
        if note != index and note.resolve() not in linked:
            found.append(f"docs/design/{note.name}: the design index does not link this note")
    return found + case_problems(texts)


def self_test() -> None:
    """Check the cases this script must refuse and the tree it must pass."""
    with tempfile.TemporaryDirectory() as scratch:
        root = Path(scratch)
        design = root / "docs" / "design"
        rules = root / ".claude" / "rules"
        design.mkdir(parents=True)
        rules.mkdir(parents=True)
        (design / "README.md").write_text(
            "| [A](a.md) | [Gone](gone.md) | [Site](https://example.org/x.md) | [Up](#top) |\n"
            "```\n[quoted](nowhere.md)\n```\n````\n```\n[deeper](nowhere.md)\n````\n"
            "Inline `[code](nowhere.md)` is quoted too.\n",
            encoding="utf-8",
        )
        (design / "folder.md").mkdir()
        (design / "latin.md").write_bytes(b"caf\xe9 [a](a.md)\n")
        (design / "a.md").write_text("See [b](b.md#part) and [c](c.md).\n", encoding="utf-8")
        (design / "b.md").write_text("Back to [a](a.md).\n", encoding="utf-8")
        (rules / "x.md").write_text(
            "Source: [a](../../docs/design/a.md), [old](../../docs/design/old.md).\n",
            encoding="utf-8",
        )
        (rules / "full.md").write_text("x" * RULE_LIMIT, encoding="utf-8")
        (rules / "long.md").write_text("x" * (RULE_LIMIT + 1), encoding="utf-8")
        # Fewer characters than the limit, and more bytes: the limit counts bytes.
        wide = "\u00e9" * (RULE_LIMIT // 2 + 1)
        (rules / "wide.md").write_text(wide, encoding="utf-8")
        expected = [
            "docs/design/README.md: the link to gone.md leads to no file",
            "docs/design/a.md: the link to c.md leads to no file",
            "docs/design/latin.md: cannot be read (UnicodeDecodeError)",
            ".claude/rules/x.md: the link to ../../docs/design/old.md leads to no file",
            f".claude/rules/long.md: {RULE_LIMIT + 1} bytes, over the limit of {RULE_LIMIT}; "
            "leave the detail of a later release in its note",
            f".claude/rules/wide.md: {RULE_LIMIT + 2} bytes, over the limit of {RULE_LIMIT}; "
            "leave the detail of a later release in its note",
            "docs/design/b.md: the design index does not link this note",
            "docs/design/latin.md: the design index does not link this note",
            "docs/design/threat-model.md: there is no threat model to read the cases from",
        ]
        got = problems(root)
        if got != expected:
            sys.exit("check-design-index self-test failed:\n  got " + "\n      ".join(got))
        (design / "latin.md").unlink()
        (rules / "long.md").unlink()
        (rules / "wide.md").unlink()
        (design / "README.md").write_text(
            "[A](a.md), [B](b.md) and [T](threat-model.md)\n", encoding="utf-8"
        )
        (design / "threat-model.md").write_text(MODEL, encoding="utf-8")
        (design / "a.md").write_text("See [b](b.md#part).\n", encoding="utf-8")
        (rules / "x.md").write_text("Source: [a](../../docs/design/a.md).\n", encoding="utf-8")
        if problems(root):
            sys.exit("check-design-index self-test failed on a whole tree: " + "; ".join(problems(root)))
        self_test_cases(root)


# Adversaries, and a later column that names them.
MODEL = """| Adversary | Goal |
| --- | --- |
| K1. Someone on the field network | Tamper |
| **K2. A guest** | Look |

| # | Threat | By |
| --- | --- | --- |
| A1 | Guessing | K2 |
| **B1** | Forged samples | K1 |
| B2 | Forged responses | K1 |
| B3. Reworded, so no case and no adversary | | K1 |
"""

# Each text cites B91 beside the threat model, in the forms the notes use.
CITES = [
    "Threat model B91 holds unchanged.",
    "This is the form threat-model B91 asks for.",
    "It is a case for the threat model's B91 row.",
    "| Threat model note B91, owner decision |",
    "Added to the threat model as B1 to B91.",
    "The guard ([threat-model.md](threat-model.md), B91) refuses it.",
    "It is not followed (AIO-1; threat-model.md, B91).",
    "| [threat-model.md](../../docs/design/threat-model.md) | B1 and B91: every credential |",
    "| [threat-model.md](threat-model.md), owner question 1 and B91; more |",
    "The [threat model](threat-model.md) (AIO-1, B91) has it.",
    "The parsers are fuzz targets of B91 ([threat-model.md](threat-model.md)).",
    "We take B91 in the threat model as it stands.",
    "The B91 finding of the threat model stands.",
    "A document is fetched through the B91 egress guard of\n[threat-model.md](threat-model.md): no more.",
    "It runs under B91's memory and\ntime bounds ([threat-model.md](threat-model.md)).",
    "It runs under B91's memory and time bounds (threat-model.md).",
    "The B91 and B1 rules of the threat model hold.",
    "From the threat model, each proxy and its interface (B91), when it is on.",
    "| It refuses every write (B91); the object is off (B1) | [threat-model.md](threat-model.md) |",
    "| Only with requirements B1 to B91 | [a.md](a.md); threat-model.md, section 6 |",
    "The threat model has its own row and its B1, B2 and B91 cases.",
    "The guard (threat model B1, test B91) refuses it.",
    "| Case B91 | [threat-model.md](threat-model.md), section 6 |",
    "The threat model is a note, and threat model B91 is in it.",
    "The threat model is a note, and the parser has B91 (threat model).",
    "The threat model has it in section 6 (B1\u2013B91).",
    "The threat\n  model B91 is split over two lines.",
    "The note says so (threat model,\nB91).",
    "See [B91](threat-model.md#part).",
    "See [the model](threat-model.md), B91.",
    "See the [threat model and test plan](threat-model.md), B91.",
    "As `docs/design/threat-model.md`, B91, says.",
    "Threat model **B91** is bold.",
    "The threat model has it from v0.91 (B91).",
]

# None of these texts cites a case.
CITES_NOT = [
    "The threat model and G36 agree.",
    "The threat model says nothing about G36.",
    "In the threat model, G36 is a library.",
    "The threat model has no row for a G36 sequence, nor for G36's delay.",
    "The threat model holds for the library and its G36 sequences.",
    "The challenge method is S256 in the threat model.",
    "See [case B91](a.md).",
    "The value is stored as F32 (threat model B1).",
    "It holds at P99 (threat model B1).",
    "The parsers are fuzz targets of B91 (threat-model.md, section 6).",
    "The driver stores B91 by default (threat model B1).",
    "The driver stores B91 by default ([threat-model.md](threat-model.md), B1).",
    "The driver stores B91 by default ([B1](threat-model.md)).",
    "As the guard does (threat model) B91 is read as a register type.",
    # Five words, one past the limit.
    "B91 is one that is not in the threat model.",
    "The B91 values a Modbus map of the threat model names.",
    "The C91 screw holds the lid of the threat model.",
    "The threat model leaves out Guideline 36 (G36).",
    "Unlike G36, the threat model has cases.",
    "The threat model keeps an alarm in view (K3), as rule C5 and row C8 of another note do.",
    "The threat model has `(B91)` in code, and threat model `B91`.",
    "~~~\nThreat model B91\n~~~",
    "Case B91 (B91) of another list, in a line that does not name it.",
    "The threat model is a note. Case B91 is in another list.",
    "The threat model is a note.) Case B91 is in another list.",
    "The threat model is a note\n\nCase B91 is in another list",
    "- The threat model\n- Case B91",
    "1. The threat model\n2. Case B91",
    "1) The threat model\n2) Case B91",
    "The threat model\n# Case B91",
    "The threat model\n> Case B91",
    "| The threat model |\n| Case B91 |",
    "The threat model " + "and so on " * 10 + "(B91)",
    "(B91) " + "and so on " * 10 + "the threat model",
    # Cut at the reach, the number would read as B9, and the word before it as "case".
    "The threat model " + "x" * (REACH - 9) + " case B91",
    "suitcase B91 " + "x" * (REACH - 10) + " threat model",
    "Threat model B91a, or threat model B91.5, or LG91 in the threat model",
    # The forms in which other notes cite an adversary or a list of their own.
    "| No inbound path ([threat-model.md](threat-model.md), B1 and its adversary `K5`) | Rules |",
    "| Another account holder (ARP or DNS spoofing, adversary K2) | The node refuses |",
    "Out of service keeps one meaning (conflict K6).",
    # Only a first heading that names the threat model lets words follow the list.
    "The threat model is followed (B91, from v0.6).",
]

# Each of these cites B91 under a first heading that names the threat model, and nothing elsewhere.
BRACKETS = [
    "It holds (B91).",
    "It holds (B91, AIO-825).",
    "It holds (B1, B2 and B91).",
    "Each change names its suite (B91 to B2).",
    "| v0.8.1 Operate | Only where the browser keeps it apart (B91) | A note |",
    "It holds (**B91**).",
    "It holds (B1,\nB91).",
    "The threat model is a note.\n\n- It holds (B91).",
    "It holds (B91, owner, 2026-12-23).",
    "It holds (B91; B2).",
    "It holds (B91; see below).",
    "It holds (B1, AIO-825; B91).",
    "It holds (B91, from v0.6).",
    "It holds (B91, see below).",
    "It holds (B91, [the note](a.md)).",
    "It comes from v0.91 (B91).",
    "See section 91 (B91).",
]

# None of these cites a case, whatever the heading says.
BRACKETS_NOT = [
    "It holds `(B91)`.",
    "It holds (`B91`).",
    "```\nIt holds (B91).\n```",
    "It holds B91.",
    "It holds (B91 as it stands).",
    "It holds (see B91).",
    "It keeps an alarm in view (K3).",
    "Unlike Guideline 36 (G36).",
]

# Texts whose first heading names the threat model, and texts where it does not.
HEADED = [
    "# Every crate: the threat model",
    "---\npaths:\n  - \"crates/**\"\n---\n\n# Every crate: the threat model",
    "---\n# Which files load this.\n---\n# The threat model",
    "```\n# Quoted\n```\n# The threat model",
    "Before.\n\n# The rules of [the model](threat-model.md)\n\n# Another",
    "# The **threat** model",
]
NOT_HEADED = [
    "# Every crate",
    "# Every crate\n\n# The threat model",
    "---\n# The threat model\n---\n# Every crate",
    "```\n# The threat model\n```\n# Every crate",
    "## The threat model",
    "The threat model",
]


def self_test_cases(root: Path) -> None:
    """Check what is a case and what cites one, on the whole tree under `root`."""
    for text in CITES + CITES_NOT:
        got = [case for case in cited(text, set("ABG")) if case not in ("B1", "B2")]
        if got != (["B91"] if text in CITES else []):
            sys.exit(f"check-design-index self-test failed: cites {got} in {text!r}")
    under = [(HEADED[0], text, ["B91"]) for text in BRACKETS]
    under += [(HEADED[0], text, []) for text in BRACKETS_NOT]
    under += [("# Every crate", text, []) for text in BRACKETS]
    under += [(heading, "It holds (B91).", ["B91"]) for heading in HEADED]
    under += [(heading, "It holds (B91).", []) for heading in NOT_HEADED]
    for heading, body, expected in under:
        text = f"{heading}\n\n{body}\n"
        got = [case for case in cited(text, set("ABG")) if case not in ("B1", "B2")]
        if got != expected:
            sys.exit(f"check-design-index self-test failed: cites {got} in {text!r}, not {expected}")
    twice = f"{THREAT_MODEL}: more than one case is B1, on lines 9 and 12"
    none = f"{THREAT_MODEL}: no table row has a case number alone in its first cell"
    trees = [
        # A row may be indented by three spaces. With four it is code.
        (THREAT_MODEL, MODEL + "   | B1 | Twice | A1 |\n    | B1 | Code | A1 |\n", [twice]),
        (THREAT_MODEL, "| B1. | Reworded |\n", [none]),
    ]
    # K1 and K2 are adversaries, K9 is nothing, B3 has a case's letter, and no case has the letter C.
    cites = "\nThreat model A1, K1, K2, K9, B3, B91 and C91, and the C92 row of the threat model.\n"
    cases = ("K9", "B3", "B91", "C91", "C92")
    for source in ("docs/design/README.md", "docs/design/b.md", ".claude/rules/x.md"):
        text = (root / source).read_text(encoding="utf-8") + cites
        unknown = [
            f"{source}: cites {case}, which is no case or adversary of the threat model" for case in cases
        ]
        trees.append((source, text, unknown))
    # An adversary's letter is not a case's: a bracket with it cites nothing.
    rule = ".claude/rules/x.md"
    text = "# The threat model\n\nA guest (K9) is kept out (B91).\n"
    unknown = f"{rule}: cites B91, which is no case or adversary of the threat model"
    trees.append((rule, text, [unknown]))
    for source, text, expected in trees:
        whole = (root / source).read_text(encoding="utf-8")
        (root / source).write_text(text, encoding="utf-8")
        got = problems(root)
        (root / source).write_text(whole, encoding="utf-8")
        if got != expected:
            sys.exit(f"check-design-index self-test failed on a changed {source}: got {got}, not {expected}")


def main() -> None:
    self_test()
    found = problems(Path(__file__).resolve().parent.parent)
    if found:
        print("\n".join(found), file=sys.stderr)
        sys.exit(
            "The design index, a link into the notes, a path rule or a threat model case is broken "
            f"({len(found)} found)."
        )
    print("Design index, links into the notes, size of the path rules and threat model cases hold.")


if __name__ == "__main__":
    main()
