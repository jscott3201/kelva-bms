# Design note: engineering workflows from written sequence to daily use

Status: accepted by the owner on 2026-12-22, with all three questions answered as recommended. Design
only; nothing here is built. Linear issue AIO-1067; the build issues are at the end.

## Summary

[`graph-views.md`](graph-views.md) settles how a program is drawn, and
[`sequence-deployment.md`](sequence-deployment.md) how it reaches equipment. This note settles the
work around the drawing, for the people whose hands a program passes through:

| Person | Their work | What this note adds |
| --- | --- | --- |
| Controls engineer | Turns a written sequence into blocks, tests it, tunes it | Seeing what an edit changes in behaviour, a stretch of replay kept as a test, checks for likely mistakes, the written sequence beside the blocks |
| Integrator | Fits one program to many units and keeps them current | Values for each unit, one page of where a program runs, a roll out from one confirmation |
| Installer | Connects devices, checks points, proves that outputs move | A place to write what is wrong and who has to fix it |
| Technician | Finds why a unit misbehaves, fixes it, proves it | The sequence in words beside the live blocks, a printed sheet that can be read on site |
| Commissioning agent | Tests, records what is wrong, signs off | Findings that close only after a retest, a trend review, counted test attempts, tests put off to a season |

Three rules hold across all of it:

1. **No accepted safety rule changes.** A drawing writes to nothing. Only a named person promotes.
   Every write goes through command authority.
2. **Words, layout, notes and answers are outside the program.** None of them changes a program key, a
   content id or a shadow period.
3. **A person vouches; an agent proposes.** Nothing here lets an agent accept, answer, verify, waive,
   review or promote. With AI off every task works the same.

## Owner decisions

| # | Question | Answer (owner, 2026-12-22) |
| --- | --- | --- |
| 1 | Add a release, v0.10.1 Engineer, for the drawn editor and its workflows? | Yes. Sequences run, shadow and promote at v0.10; the editor, replay, "Open as blocks" and the "How it is meant to run" tab move to v0.10.1, so v0.10 does not wait for the engine version that replay needs |
| 2 | Give commissioning findings their own list, closed only after a retest? | Yes, on the commissioning job, from v0.7.1 |
| 3 | Let one confirmation roll a program out to many units? | Yes, one unit at a time, stopping at the first trouble |

Everything else below is a design lead call that the owner can change.

## Values for each unit

A number that differs from unit to unit, such as a box's design airflow, is an input of the program and
not a parameter ("Tuning and per-unit values" in the sequence deployment note), so that forty boxes
share one program. The site model holds the number.

**The value** (AIO-1069, v0.10). A row on equipment:

| Field | Rule |
| --- | --- |
| Name | `FieldText`, unique on the unit. A program asks for it by this name |
| Value | A number or a Boolean. A number has a unit from the vocabulary the points use |
| Limits | Low and high, required for a number; a value outside them is refused |
| Source | Where the number came from, in words: a drawing, a nameplate, a balancing report. Required |
| State | Proposed or accepted, like every fact. An accepted value also says `confirmed` or `assumed` |

- It changes through a draft and a publish, never on a screen that acts at once. The publish plan lists
  each running deployment that reads a changed value, with the old and the new number.
- A publish that removes a value which a deployment in shadow or active reads is refused, and names the
  deployment.
- An agent, a file or a template may propose one. Only a person accepts it, and only a person marks it
  confirmed.
- It leaves in the site directory and the CSV round trip. It stays out of the exported graph until the
  ontology has a term for it.
- The capacity facts that measured faults need (AIO-80) are rows of this table. A figure is not worked
  out from an assumed one.

**A program reads it** (AIO-1077, v0.10).

- An input of a binding revision may name a unit value as its source. The binding holds the name, never
  the number. Unit and type are checked at binding, and the value's limits against the input's own.
- The value enters each frame with quality ok and no age. All deployments read the values of one site
  revision, and a publish that changes one takes effect at a frame boundary.
- A missing value refuses the start and is named. It is never zero and never a silent default.
- A deployment in shadow may run on an assumed value. Promotion needs each one confirmed, or accepted by
  name by the person who promotes. That acceptance is part of the promotion record.
- A replay takes the value that was in force at each frame, from the site revisions, and marks where it
  changed.
- Until the engine's binder takes inputs that the host provides, a person binds these inputs by hand.

**The values sheet** (AIO-1078, v0.10.1). One row a unit, one column a value, over a filter of equipment
or the units of one program. A person pastes a block of cells, copies a value down, or brings a CSV back,
and each road ends in a draft with a preview. Missing, assumed, out of range and changed are told apart
by text and mark. A file that names a unit or a column the site does not have fills nothing in it.

## Commissioning findings

A finding is a thing found wrong while commissioning: "the damper runs backwards, the controls
contractor has it" (AIO-1070, screens AIO-1084, v0.7.1). It is not a work item: a work item closes when
somebody says the work is done, a finding when somebody shows it.

**The record.** A finding (`fd_`) belongs to a job and names its subject: equipment, a point, a checkout
record, a functional test step, or a clause of the written sequence. It has a title, a note, whether it
stops sign-off, who has to act, photos through the file store, and may cite a fault case. It is a ledger
record: each change is a new entry with a person and a time, and nothing is edited or deleted.

| From | To | By |
| --- | --- | --- |
| open | fix claimed | Any person with the Commissioning findings right |
| fix claimed | verified | A passing checkout, sensor check or functional test on the same subject, newer than the claim; or a person other than the one who claimed the fix |
| open, fix claimed | accepted as it is; put off until a date | A person with Commissioning records, with a reason |
| any but open | open again | Any person with the Commissioning findings right, with a reason. A date that passes opens a finding again by itself |

- Where the claimant's own newer record verifies it, the finding says "same person". Small crews are one
  person, and the package then shows it.
- A finding that stops sign-off holds it back until it is verified, accepted as it is or put off. The
  sign-off is refused with the findings named, on the screen and through the API.
- An agent may open a finding and add a note under a grant, shown as opened by an agent. It never says
  that a finding stops sign-off, and changes no state.
- Open findings are items on the worklist and counts on the readiness board. The list exports as CSV, and
  the handover package carries it under Open items (AIO-261).
- From v0.9 a work item may be raised from a finding. Closing the work item moves the finding to fix
  claimed and no further.

**On a phone.** "Raise a finding" stands on a failed checkout, a point, a unit's page and the job. The
subject and the present value are filled in, and the text survives a lost connection.

## Checks on a drawing

The engine's validator refuses a program that cannot run. These checks look for one that runs and is
probably wrong (AIO-1071, v0.10.1). The node runs them on every draft; they change nothing.

| Code | Finds | Kind |
| --- | --- | --- |
| `unread_output` | A block output that nothing reads | For information |
| `unlimited_output` | A program output with no limit before it | Needs an answer |
| `integrator_never_reset` | An integrating block with neither reset nor enable wired | Needs an answer |
| `timer_below_frame` | A timer or delay shorter than the frame period | Needs an answer |
| `repeated_number` | The same number typed in three or more places | For information |
| `clause_not_covered` | A written clause with no block or no test | Needs an answer |

- A person fixes the program or answers with a reason. The answer keeps the name and the time, and goes
  to the next revision only while the block and its wires are the same.
- Promotion of a site program is refused while a finding that needs an answer has none, with the same
  reasons on the screen and through the API. This is a line of the promotion checklist.
- A library program shows its findings read-only and is never held back by them: its evidence is the
  library's.
- They show on the block and at the line of text with the marks that validator findings use.

A check that is true for every host belongs in the engine. When the validator has one, the node drops its
own.

## The written sequence

A sequence is written in words by a designer and drawn as blocks later. The node keeps the words beside
the program, clause by clause (AIO-1073, v0.10.1).

- **The record.** Numbered clauses, each with its words, an optional citation and links to blocks, site
  vectors and functional tests. Each save is a new text version with a person and a time. It is plain
  text; markup shows as it was typed.
- **Beside the program, not in it.** It belongs to one program revision and changes neither its key nor
  its shadow period. A new revision starts from the text before it, and a link to a block that is gone is
  marked. The promotion record keeps the digest of the text in force.
- **Licensed text.** A clause cites a standard by its number. The page says so where a person types.
- **Library programs** show the library's own description, read-only.
- **An agent's draft** is marked as a draft, and nobody reads it as the site's sequence until a person
  accepts it.
- **On the canvas** a panel lists the clauses. Choosing one marks its blocks, and choosing a block shows
  its clause. A clause with no block or test is marked.

Operators read the same words on the equipment page, "How it is meant to run" (AIO-941). For a program
with no text the tab says "no written sequence". Before a handover the as-commissioned values there read
"not recorded".

## Comparing behaviour

The diff shows which blocks changed. This shows what the change does (AIO-1074, v0.10.1).

- **One run, two revisions.** One job in the single canvas slot runs both on the same frames, inputs and
  unit values. Frames count once for each revision, and the two traces share the trace limit of one run.
  A missing binding refuses it, and inputs that only one revision has are listed first.
- **The result.** For each output: the share of time apart by more than a tolerance the person sets, the
  largest gap, the first moments apart, and how often each switched on and off. Warm-up is left out of
  every figure. Choosing a moment opens both graphs there.
- **A report may be kept.** A run with nothing forced can be saved by a person on the new revision: the
  figures, window, tolerances and name, never the trace. The promotion screen shows it if there is one.
  It is not evidence: it raises no evidence level and neither opens nor closes a promotion.

## Keeping a replay as a test

A replay already holds the inputs and outputs of a case somebody cared about (AIO-1075, v0.10.1).

- From the scrub bar a person picks a start and an end, the outputs to check and a tolerance for each,
  names the test and confirms that the outputs are right. Without that confirmation nothing is saved.
- It is saved in the engine's own vector format with the site vectors of the program's draft, holds the
  warm-up it needs, and every later revision runs it at admission.
- It is marked "recorded from a run", with the revision, window, person and any forced input. Like every
  site vector it leaves the evidence level alone.
- An expected value is never edited to make a test pass. A person saves another test and retires the old
  one, with a reason.

**Run until.** A replay may stop at a condition on one connector: above, below, turns on, turns off. If it
is not met in the window, the answer says so.

## Palette and patterns

**The palette** (AIO-1080, v0.10.1) lists what the pinned engine can author and nothing else. A person
keeps favourites and sees the last twelve blocks they used. Search also finds a block by trade words
("deadband", "one shot", "lead lag") through a table in the workspace that maps words to classes; a test
holds each entry to the pinned catalog. Help shows a block's purpose, connectors, parameters with bounds
and behaviour at start, from the engine's catalog, and "no description" where that has none. An example
opens in a draft of its own.

**A pattern** (`pn_`; AIO-1076, v0.10.1) is a group of blocks saved for use in another program: a lead
and lag pair, a proof of flow with a delay.

- It holds blocks, the wires between them, their layout, a name, a purpose, and one typed open connector
  for each wire that was cut. It holds no point, binding or unit value.
- Using one pastes a copy through the ordinary edit operations, with new block names. From then on they
  are plain blocks, and a change to the pattern reaches no copy. The layout record notes where they came
  from.
- Patterns are content of the site directory, one file each, and travel to another site that way. A file
  from outside is hostile input: bounded, refused with a typed error, and fuzzed. Before anything is saved
  the import lists the classes it needs and those the node's engine lacks; a missing class refuses it.

Kelva ships no patterns, for the reason it ships no control content: the engine and the library own that.

## Where a program runs, and rolling it out

**The page** (AIO-1079, v0.10.1) has a row for each unit a program runs on: its revision and whether a
newer one exists, shadow, active or held, evidence level, missing and assumed values, and when its soak
period ends. A unit that is offline is still a row.

**The roll out** (`ru_`; AIO-1072, v0.10.1). A person picks units and a revision. Each unit gets its own
deployment and its own shadow run, as for one unit. Then one confirmation promotes them, one after the
other:

1. The confirmation names the revision, what differs from what runs now, the units in order, and those
   that would be refused, with the reason.
2. The node checks each unit again just before it, exactly as it does for a single promotion, the
   person's Promote right on that unit included.
3. The next unit waits until the one before it has run a live frame and had its outputs accepted by
   command authority.
4. "One unit first" is on by default: after the first unit the node waits until a person says to go on.
5. It stops at the first unit that is refused or held, at a stop switch, at a restart, or when a person
   who may hold a deployment stops it. It never goes on by itself. A person resumes it.

A unit is on one revision or the other, never between: each promotion is the one step it is today, with
its own journal entry that names the roll out. Units already promoted stay so when a roll out stops, and
the page says which. Putting the earlier revision back over the same units works in the same way through
each unit's own roll back. An agent may read a roll out and never starts, confirms or resumes one.

## The logic sheet

A program as one self-contained HTML file that prints from any browser (AIO-1081, v0.10.1), made by the
renderer of the handover report. The drawing is split by frame, and each wire that leaves a page carries
a label and the page it goes to. After it come the parameters, the values of a chosen unit with their
state, the written clauses, the evidence level, and the tests with their results. Every page names the
program key, the revision and the date. It opens with no network. The handover package may carry the sheet
of each deployed program (AIO-261).

## Trend review and retests

**The trend review** (AIO-1082, v0.10.1). Each equipment class has a standard set of charts, kept as data.
A person with Commissioning records goes through the units of a job on the same window and marks each
reviewed. The review keeps the unit, the window, the share of missing data, the person and the time.
Points the set asks for and the unit lacks are named. A finding opened from a chart takes the unit, the
points and the window with it. The node judges no chart: that is what fault rules are for.

**Test attempts** (AIO-1083, v0.10.1).

- Each run of a functional test on a unit is a counted attempt, and every attempt stays.
- A pass counts for the program revision, binding revision and unit values it ran on. When one of them
  changes, the test reads "needs a retest" with the change that caused it.
- A test may be put off to a date or a season, with a reason and a name. It stays on the job after the
  handover, with a reminder when the date comes. For a season the person gives the date it starts.
- The test plan may sample like units: the share to test, the units picked, and "test all" once more than
  the allowed number fail. A unit that was not picked never reads as tested.

## Records, limits and rights

The kinds are those of [`data-and-service-patterns.md`](data-and-service-patterns.md).

| Record | Id | Kind | Where |
| --- | --- | --- | --- |
| Unit value | Its equipment and name | Entity | Site model section of the site revision |
| Finding | `fd_` | Ledger record | Node store, the commissioning tables |
| Trend review; test attempt | Through its job; `tr_` | Append-only log | Node store, the commissioning tables |
| Test plan: sampling, tests put off | Through its job | Entity | The commissioning section of the site revision |
| Written sequence version; answer to a check; kept comparison | Through its program revision | Append-only log | Node store, beside the program revision |
| Pattern | `pn_` | Content revision | Site revision and site directory |
| Roll out | `ru_` | Ledger record | Node store, beside the deployment records |
| Favourites, blocks used last | The person | Operated record | Node store, with the person's other preferences |

Each limit is a fixed floor of the settings register that nobody changes. The figures are starting values.

| Limit | Value |
| --- | --- |
| Values on one piece of equipment | 64 |
| Units in one roll out; roll outs at once on a node | 200; 1 |
| Clauses in a written sequence; words of one clause | 200; 4 KiB |
| Blocks in a pattern; patterns on a site | 200; 200 |
| Two traces of a comparison | The trace limit of one replay run |

One right is new: **Commissioning findings**, to open a finding, claim its fix, verify one that another
person claimed and open it again. Technician and up hold it, and an agent may hold it under a grant only
to open one and add a note. The rest use rights that exist:

| Act | Right |
| --- | --- |
| Propose or draft a unit value, a written sequence, a pattern, a kept test | Edit drafts |
| Publish them | Publish; for an agent, never a unit value or a clause that no person accepted |
| Accept a proposed value or an agent's clause; answer a check | Accept |
| Confirm, go on with or resume a roll out | Promote, on each unit |
| Stop a roll out | Any person who may hold one of its deployments |
| Compare two revisions; keep the report | Run replay; keeping it is for a person |
| Accept a finding as it is, put it off, review a trend, change the test plan | Commissioning records |
| Print a logic sheet | Read logic |

## What stays out

After 1.0, each listed in Linear without a release so that feedback from the open repository can shape it:

| Left out | Why now |
| --- | --- |
| Patterns shared between sites, and patterns whose copies follow them (AIO-1085) | A copy that follows needs composite blocks in the engine |
| Building a program from answers to questions (AIO-1086) | It needs routines that people have used first |
| A simulated unit on the node (AIO-1087) | The bench has the plants; a node build of them is its own piece |
| A helper for balancing (AIO-1088) | The owner left a balancing workflow out of the first release; group overrides that expire cover the basic need |
| Two people on one drawing (AIO-1089) | Work is split by draft |
| Reviews through the first year (AIO-1090) | Tests put off to a season cover the largest part |

Not planned: a script block, blocks installed while the node runs, a button that puts a value into a
running program, and changing part of a running program. Flow-based programming tools offer all four,
and each goes round the review, the shadow run or command authority.

## What this asks of the engine and the library

None of it blocks an issue below; each has a plain fallback.

- **Engine:** a plain description of each class and its behaviour at start, with a small example, served
  beside the catalog facts already asked for. Until then help says "no description".
- **Engine:** the checks above that are true for every host, as validator findings.
- **Engine:** the binder taking inputs that the host provides, so a unit value binds without a hand
  choice.
- **Library:** the description and clauses of a routine as data on its card, and the unit values it
  needs, with units and limits.

## Build issues

| Issue | Project | Release |
| --- | --- | --- |
| Findings on the commissioning job (AIO-1070) | Node platform | v0.7.1 Commission |
| Findings list, and raising one from where you stand (AIO-1084) | Web workspace | v0.7.1 Commission |
| Values for each unit in the site model (AIO-1069) | Site model | v0.10 Sequences |
| Programs read a unit's values (AIO-1077) | Runtime and sequences | v0.10 Sequences |
| The editor, text view and diff, replay, forms as blocks (AIO-881 to AIO-884); "How it is meant to run" (AIO-941) | Web workspace | v0.10.1 Engineer |
| Drawing checks (AIO-1071), roll out (AIO-1072), the written sequence (AIO-1073), compare behaviour (AIO-1074), keep a replay as a test (AIO-1075), patterns (AIO-1076), test attempts, retests and tests put off (AIO-1083) | Runtime and sequences | v0.10.1 Engineer |
| Values sheet (AIO-1078), where it runs (AIO-1079), palette (AIO-1080), logic sheet (AIO-1081), trend review (AIO-1082) | Web workspace | v0.10.1 Engineer |
| Close the release: one engineer's path from a written sequence to a roll out (AIO-1068) | Node platform | v0.10.1 Engineer |

## Sources, and what was not checked

- [Modernization survey results](https://nodered.org/blog/2025/12/01/modernization-survey-results) of one
  flow-based programming tool, December 2025: 42% of production users name version control and comparing
  versions as a frustration, 32% managing large flows. The page does not say how many answered. It is why
  comparing behaviour, the checks and the page of where a program runs come first.
- [Building control problems, a review of case studies](https://aceee.org/files/proceedings/2002/data/papers/SS02_Panel3_Paper01.pdf),
  2002: more than 450 problems in over 70 buildings, 32% software, 29% human, 26% hardware and 13% not
  stated. Old, and still the broadest count this pass found.
- Not checked: no practitioner has used these screens, and the limits have not been measured on the bench.
