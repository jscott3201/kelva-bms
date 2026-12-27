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
| Commissioning agent | Tests, records what is wrong, signs off | Findings that close after a retest, a trend review, counted test attempts, tests put off to a season |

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
| 2 | Give commissioning findings their own list, closed only after a retest? | Yes, on the commissioning job, from v0.7.1. Asked again after the review: a retest closes a finding wherever a test exists for it. Only where none exists, a second person records what they checked and how |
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

- It changes through a draft and a publish, never on a screen that acts at once. Each change to a value is of the
  class read behaviour, so a person publishes it and an agent never does. The publish plan lists each running
  deployment that reads a changed value, with the old and the new number.
- **While a deployment in shadow or active reads a value**, a publish is refused, and names the deployment, when it
  removes or renames the value (the binding holds the name, so a rename takes it away), changes its kind or unit,
  sets it back to proposed, or moves its limits outside the input's. This is judged on the new revision, so one
  draft may take the value away and retire its reader. An import, a reversed revision and a returned CSV pass the
  same check.
- **An assumed number for an active deployment** needs more than a publish. Where the new row is assumed, the
  publisher also needs Promote on that unit and accepts the number by name, and the journal entry keeps that.
  Otherwise a publish right after a promotion could put in a number that nobody vouched for.
- An agent, a file or a template may propose one. Only a person accepts it, and only a person marks it
  confirmed. A person may accept or confirm a selection of rows at once, with one source for all. Each row gets its
  own entry, and one that is out of its limits or has changed since it was shown is left out and named.
- It leaves in the site directory and the CSV round trip. It stays out of the exported graph until the
  ontology has a term for it.
- The capacity facts that measured faults need (AIO-80) are rows of this table. A figure is not worked
  out from an assumed one.

**A program reads it** (AIO-1077, v0.10).

- An input of a binding revision may name a unit value as its source. The binding holds the name, never
  the number. Unit and type are checked at binding, and the value's limits against the input's own.
- The value enters each frame with quality ok and no age. All deployments read the values of one site
  revision, and a publish that changes one takes effect at a frame boundary.
- A missing value refuses the start of that deployment, never of the node, and is named. It is never zero and never
  a silent default. The same holds at a restart when the value cannot be read because its part of the store is
  damaged: that deployment does not start, says why, and its points follow their behaviour on loss.
- A deployment in shadow may run on an assumed value. Promotion needs each one confirmed, or accepted by
  name by the person who promotes. That acceptance is part of the promotion record.
- A replay takes the value that was in force at each frame, from the site revisions, and marks where it
  changed.
- The engine's binder takes such an input today where the program declares it: the input has a class and a
  derivation that is a computation with no inputs. The host then gives a site node of that class with its kind and
  range, a scope and a recipe with no points, and for an input with a role its constraint too (engine answer,
  2026-12-23). Its report marks the input as a derivation and never shows the number, so the node shows the number,
  its state and its source itself. An input without that declaration, the library's reference routines' until
  library #288 among them, a person binds by hand. How an input of a program drawn on the site gets its class is
  still open and is settled when AIO-1077 is shaped.

**The values sheet** (AIO-1078, v0.10.1). One row a unit, one column a value, over a filter of equipment
or the units of one program. A person pastes a block of cells, copies a value down, or brings a CSV back,
and each road ends in a draft with a preview. Missing, assumed, out of range and changed are told apart
by text and mark. A file that names a unit or a column the site does not have fills nothing in it. A column has
one unit of measure, stated in its header on the sheet and in the CSV. A pasted block takes the header's unit, which
the preview shows, and a file with another unit or a mix in one column is refused.

## Commissioning findings

A finding is a thing found wrong while commissioning: "the damper runs backwards, the controls
contractor has it" (AIO-1070, screens AIO-1084, v0.7.1). It is not a work item: a work item closes when
somebody says the work is done, a finding when somebody shows it.

**The record.** A finding (`fd_`) belongs to a job and names its subject: equipment, a point, a checkout
record or a sensor check, from v0.10 a functional test step, and from v0.10.1 a clause of the written sequence. It
has a title, a note, whether it stops sign-off, who has to act, photos through the file store, and may cite a fault
case. It is a ledger record: each change is a new entry with a person and a time, and nothing is edited or deleted.

| From | To | By |
| --- | --- | --- |
| open | fix claimed | Any person with the Commissioning findings right |
| fix claimed | verified | Where a test exists for the subject: a passing one that names this finding and began after the claim. Only where none exists: a person other than the one who claimed the fix, who records what they checked and how. The finding then says "verified by inspection" |
| open, fix claimed | accepted as it is; put off until a date | A person with Commissioning records, with a reason |
| any but open | open again | Any person with the Commissioning findings right, with a reason. A date that passes opens a finding again by itself |

**Whether a test exists** is worked out by the node, when the finding is opened and again at each change. Nobody
answers it by hand (owner, 2026-12-22, for the rule; design lead for the table).

| Subject | The test |
| --- | --- |
| A point on the allow list, or its checkout record | A checkout of that point |
| A sensor on the checkout list, or its check | A sensor check of that point |
| A step of a functional test (v0.10) | A run of that script on that unit |
| A clause of the written sequence (v0.10.1), with the unit it was found on | A run on that unit of a functional test the clause links to; none where it links to none |
| Any other point | None |
| Equipment | None by itself. A person may name a point or a script of the unit as the test, at any time before it closes, and it then counts as one. Only a person with Commissioning records takes it off again, with a reason |

- **Nobody picks the test for their own fix.** The person who claimed the fix cannot name the test. One that they
  named before the claim, or a clause's link added after the finding was opened, counts only when another person with
  Commissioning findings, or a person with Commissioning records, agrees to it. That is recorded with their name.
- **The test names the finding.** "Retest" on the finding starts the checkout, check or run for it. A person who
  runs one from elsewhere is shown the claimed findings it could settle and ticks them before the verdict. So a pass
  on AHU-1 closes what it was run for and nothing else on AHU-1. A test that judges nothing or fails leaves the
  finding claimed.
- Where the claimant's own newer test verifies it, the finding says "same person". A crew of one has nobody to
  inspect: whoever holds Commissioning records then accepts the finding as it is, with a reason, and the package
  shows that and not "verified".
- **Stops sign-off.** Any person who may open a finding may set it. Only a person with Commissioning records takes it
  off, with a reason. Such a finding holds sign-off back until it is verified, accepted as it is or put off. The
  sign-off is refused with the findings named, on the screen and through the API.
- **After the sign-off** a finding may still be opened, and a date may pass. The sign-off stays, as the record of
  what was known that day. The board then says "signed off, 2 findings since", the package lists them, and the page
  on which the owner accepts the handover names those that would stop a sign-off.
- An agent may open a finding and add a note under a grant, shown as opened by an agent. It never says
  that a finding stops sign-off, and changes no state (limits: [`agent-tools.md`](agent-tools.md), "Limits on
  notes").
- Open findings are items on the worklist and counts on the readiness board. The list exports as CSV, and
  the handover package carries it under Open items (AIO-261).
- From v0.9 a work item may be raised from a finding. Closing the work item moves the finding to fix
  claimed and no further.

**On a phone.** "Raise a finding" stands on a failed checkout, a point, a unit's page and the job. The
subject and the present value are filled in. A finding is not one of the four kinds of input that may wait on a
phone ([`operator-workspace.md`](operator-workspace.md), "Unsent input on a phone"). With no connection the page says
so and keeps what was typed while it stays open, and closing it asks first. What the person saw at a failed checkout
waits as an observation, as today, and the finding is raised from it later. From v0.8.1 the page also offers to keep
the text as a note on the point or the equipment.

## Checks on a drawing

The engine's validator refuses a program that cannot run. These checks look for one that runs and is
probably wrong (AIO-1071, v0.10.1). The node runs them on every draft; they change nothing.

| Code | Finds | Kind |
| --- | --- | --- |
| `unread_output` | A block output that nothing reads | For information |
| `unlimited_output` | A program output with no limit before it | Needs an answer |
| `integrator_never_reset` | An integrating block that nothing can reset: a class with no reset, or a reset wired to a constant | For information |
| `timer_below_frame` | A timer or delay shorter than the frame period: on a draft the shortest period a sequence may have, on a deployment its own | Needs an answer, on the deployment |
| `repeated_number` | The same number typed in three or more places | For information |
| `clause_not_covered` | A written clause with no block or no test | Needs an answer |

- A person fixes the program or answers with a reason. The answer keeps the name and the time, and goes
  to the next revision only while the block, its parameters and its wires are the same.
- Promotion of a site program is refused while a check that needs an answer has none, with the same
  reasons on the screen and through the API. This is a line of the promotion checklist.
- A **site program** here is one that a person or an agent wrote or copied on this site. The programs that the forms
  generate are not: like a library program, they show their checks read-only and are never held back by them.
  "Copy to site program" makes one a site program.
- What a check says shows on the block and at the line of text, with the marks that validator findings use.

`integrator_never_reset` is for information (changed 2026-12-23, design lead). It is true of every
`CDL.Reals.PID` in PI or PID mode, today the only integrating class with no reset, and a question on every loop
would teach people to answer without reading. A class that has a reset cannot be left with it unwired: the engine
refuses that program. It accepts a reset wired to a constant, so this check finds that one.

A check that is true for every host belongs in the engine. When the validator has one, the node takes the finding
from there. Only the finding moves. Its kind, the answer and the refusal of promotion stay with the node, which
keeps its own check where the validator's does not cover a deployment's frame period. The engine takes
`unread_output` and `timer_below_frame`, by its estimate after 0.15.0. It declined the other two it was
asked for, `integrator_never_reset` and `repeated_number`, as too noisy for every host, so those stay here.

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
  accepts it. From then on it shows with that person's name.
- **Saving** is an act of a person with Edit drafts. It is stored at once and never part of a site revision.
- **On the canvas** a panel lists the clauses. Choosing one marks its blocks, and choosing a block shows
  its clause. A clause with no block or test is marked.

Operators read the same words on the equipment page, "How it is meant to run" (AIO-941). For a program
with no text the view says "no written sequence". Before a handover the as-commissioned values there read
"not recorded".

## Comparing behaviour

The diff shows which blocks changed. This shows what the change does (AIO-1074, v0.10.1). It is the behavioural
diff of [`fault-detection.md`](fault-detection.md) ("Behavioural version control"), on the canvas and for any two
revisions of a program.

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
- **When one fails.** Admission records which kept tests pass and fail, and refuses no revision for one, since a
  change may be meant to change behaviour. Promotion of a site program is refused while a kept test fails and is not
  retired. That is a line of the promotion checklist.
- An expected value is never edited to make a test pass. A person saves another test and retires the old
  one, with a reason.
- A test kept from a run with a forced input does not count toward the vectors that a site-written fault rule needs
  before it goes live ([`fault-detection.md`](fault-detection.md)). A forced run never reaches a rule's trial.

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
- Patterns are rows of the `control` section, one file each in the site directory, and travel to another site that
  way. A change to one is of the class label, since nothing that runs reads it. A file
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

1. **The confirmation** names the revision, what differs from what runs now, the units in order and each assumed
   value the person accepts. Units that would be refused now are shown with the reason and are not on the list. It is
   stored: the program revision, and for each unit the binding revision, the deployment it replaces, its unit values
   with their state, and what was accepted by name. A plan token lives for minutes and cannot carry this.
2. **Before each unit** the node makes the plan again, exactly as for a single promotion, and compares it with what
   was stored. A condition that is no longer met, or a difference in what was stored, is trouble.
3. **A unit is done** when for the whole **proving time**, without a break, its instance was running and each output
   was in force, released because the program asked for it, or shadowed by a stronger claim that is not contested, with
   at least one in force. A frame that is held is no break until the lease lapses. The list names each released and
   each shadowed output, because nothing was proven on that equipment. The next unit starts then.
4. **"One unit first"** is on by default: after the first unit is done the roll out waits until a person says to go
   on. The wait ends after 7 days or when the first unit's soak ends, whichever comes first, and then it stops.

The proving time is a setting of the Runtime and sequences group: 5 minutes by default, 1 minute to 24 hours, longer
being the safer direction. A frame is 1 to 60 seconds, so without it 200 units could change before a bad effect shows.
The setting is held for each deployment. A roll out uses one value, the longest of its units, stored with the
confirmation.

**Trouble** is any of these, on the unit in work or on one already done while the roll out runs or waits:

- the promotion is refused, for any reason but a busy publish, which the node tries again;
- the instance holds until its lease lapses, parks or is warming;
- an output is refused, failed or contested. A write that is still unconfirmed is waited for;
- the deployment was changed, held, rolled back or retired by hand;
- the unit in work is not done within twice the proving time. So a device that is offline stops the roll out, and
  does not leave it waiting.

At the first trouble the roll out stops. The unit in work stays as it is: an instance that runs goes on, and where one
holds or parks its points follow their behaviour on loss. **Nothing is rolled back by itself**, and units already done
stay done.

**Resuming** promotes no unit a second time. A unit that is promoted and not done, or has been in trouble since,
only starts its proving time anew, and is done before the next one is promoted. The person may take any unit in trouble
off the list, an earlier one too. It then stays on the new revision, marked as not proven, and going back still covers
it. The record keeps what was taken off, by whom and why.

**A unit that a person stopped stays stopped.** One that a person has held, rolled back or retired by hand is off the
list. Neither a resume nor going back touches it, unless the person who confirms names that unit, after the page has
shown who stopped it, when and why.

| State | Means | Left by |
| --- | --- | --- |
| Running | A unit is in work | The first unit done, to waiting, with "One unit first"; the last one done, to finished; trouble or a stop, to stopped |
| Waiting | The first unit is done and a person has to go on | Going on, to running; trouble, a stop or the end of the wait, to stopped |
| Stopped | Nothing is promoted | Resuming, to running, unless it has gone back; going back; a person who gives it up, to closed |
| Finished | Every unit is done | Going back |
| Going back | Units get their earlier revision again | The last unit answered for, a stop or a start of the node, to stopped |
| Closed | Given up, or came with an older store | Nothing |

- **One at a time.** Running, waiting and going back count as under way, a stopped one does not. A second start is
  refused with the name of the one under way. So is a promotion by hand of a unit on its list. A roll back, a hold or
  a retirement by hand is never refused: it goes ahead and stops the roll out. While a roll out goes back, it takes
  that unit off the list and the others still go back.
- **Whose act it is.** Each promotion is in the name of the person who confirmed or last resumed. The roll out stops
  when they are disabled or lose Promote on a unit that is left and, where they acted from a remote session, when what
  allowed that session ends: the window, the flag, the grant or the remote access switch. Signing out does not stop
  it. Going on and resuming are each a new confirmation of the units left, with a fresh plan, in the name of whoever
  does it. What an earlier person accepted by name does not carry over.
- **Who may stop it.** Anyone with Trip Stop automation, and anyone with Promote on one of its units, going back
  included. A stop holds at once and waits for no store.
- **Stop automation** stops it while it runs or waits, and while that switch is tripped nobody starts one, goes on or
  resumes. Stop agents does not touch it, since no agent has a part in it.
- **A start of the node** sets every roll out that is under way to stopped before anything is promoted, so a crash
  before a stop was stored changes nothing. An update stops it in the same way.
- **An older store.** The first start on a store that a return, a rollback or a restore put in place closes every
  roll out in it that is not finished, since that store does not know what a person has stopped in the meantime. A
  person starts a new one for the units left.

A unit is on one revision or the other, never between: each promotion is the one step it is today, with
its own journal entry that names the roll out. An agent may read a roll out. It never proposes, starts, confirms,
resumes or stops one, and never proposes a list of units for one.

**Putting the earlier revision back** is an act on the same record, from any state but closed. A roll out under way
stops first.

- It covers the units that this roll out moved and that still run what it gave them, but for those that a person
  stopped by hand. The person needs Promote on each; the others are listed and left.
- It is each unit's own roll back, warm, one after the other, with no proving time between them. **It goes on past a
  unit that fails and lists it.** Stopping at the first trouble would leave the rest on the bad program.
- An unanswered check, a failing kept test or an assumed value refuses no warm roll back inside the soak period, here
  or for one unit: those conditions guard the way to a new revision, not the way back. A later return to an old
  revision is a promotion and meets them all.
- It works while Stop automation is tripped. It writes nothing then, and the reset finds the earlier program.
- After the soak period a unit has no warm way back, and one that ran nothing before has nothing to go back to. The
  page says so for each, before the roll out and after it. These would stay on the new program and command again after
  a reset of Stop automation, so while the switch is tripped the page lists them first and offers to retire them.
- **The reset** of Stop automation says when a going back is not finished, and names the units still on the new
  revision.
- It is not resumed as a roll out afterwards. Who still wants the new revision starts a new one.
- A restart ends it. The page shows which units went back, and a person starts it again for the rest.

**How many.** Each unit takes a place for a shadow from the start of its shadow run until its soak period ends, 7 days
after its promotion by default. A box has 40, 200 or 800 such places
([`performance-budget.md`](performance-budget.md)), so a roll out has at most as many units as places are free when
their shadows start, and never more than 200. The page shows the free places and when the next ones come free. A
larger set goes in several roll outs. Ending a soak early frees a place and gives up that unit's warm way back.

## The logic sheet

A program as one self-contained HTML file that prints from any browser (AIO-1081, v0.10.1), made by the
renderer of the handover report. The drawing is split by frame, and each wire that leaves a page carries
a label and the page it goes to. After it come the parameters, the values of a chosen unit with their
state, the written clauses, the evidence level, and the tests with their results. Every page names the
program key, the revision and the date. It opens with no network. Text in it is escaped and it has the content policy
of the findings report: no script, no link and no outside load. The handover package may carry the sheet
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
- **On the board** the Test stage is done when each planned test has a current pass, a waiver or a date it is put off
  to, and the cell says how many of each: "done, 1 put off to 1 June". A test that needs a retest counts as not
  passed, so a stage that was done opens again. A unit that the sample left out reads "not in the sample".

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

Each limit below is a fixed floor of the settings register that nobody changes, but for the trace limit, which is a box
setting. The figures are starting values. Past one the node refuses with a typed error that names it.

| Limit | Value |
| --- | --- |
| Values on one piece of equipment | 64 |
| Words for the source of a value; any reason in this note | 200 characters; 500 characters |
| A pasted block or a CSV of values | 2,000 rows, 64 columns, 1 MiB, and at most 60,000 changed values, the limit of a draft. The page sends them in calls of 1,000 |
| Findings on a job; entries on one finding | 5,000; 200 |
| Title of a finding; note or inspection text; photos | 120 characters; 2,000 characters; 20, as for every record |
| Units in one roll out; roll outs under way on a node | 200 and the free places for shadows; 1 |
| Clauses in a written sequence; words of one clause; versions kept | 200; 4 KiB; 200 for each program revision |
| Pattern: blocks, wires, open connectors, file; patterns on a site | 200, 1,000, 100, 256 KiB; 200 |
| Kept tests of a program; length of one | 100; 10,000 frames, warm-up included |
| Kept comparisons of a program revision | 20 |
| Attempts of one test on one unit in a job | 200 |
| Two traces of a comparison | The trace limit of one replay run |

**Text from people and files.** The title and note of a finding, a reason, the source of a value, the name and purpose
of a pattern and the words of a clause are cleaned and capped as `FieldText` is, and show as plain text everywhere. A
cell of a CSV that a spreadsheet would run as a formula gets the prefix that the findings report uses. The pattern file
is one more parser that fuzzing covers before v0.10.1 closes ([`threat-model.md`](threat-model.md), S2).

One right is new: **Commissioning findings**, to open a finding, claim its fix, record the inspection of one that
another person claimed and that no test can settle, and open it again. Technician and up hold it, and an agent may hold
it under a grant only to open one and add a note. The rest use rights that exist:

| Act | Right |
| --- | --- |
| Propose or draft a unit value; draft clauses | Edit drafts; an agent under a grant |
| Save a written sequence, a pattern or a kept test | Edit drafts, a person. A kept test also needs Run replay |
| Publish a unit value or a pattern | Publish, held by a person for both. Promote on the unit as well, where an active deployment reads the value and the new row is assumed |
| Accept or confirm a value, accept an agent's clause, answer a check, retire a kept test | Accept |
| Confirm, go on with or resume a roll out; put the earlier revision back | Promote, on each unit |
| Stop a roll out | Trip Stop automation, or Promote on one of its units |
| Compare two revisions; keep the report | Run replay; keeping it is for a person |
| Accept a finding as it is, put it off, take "stops sign-off" or a named test off it; review a trend, change the test plan | Commissioning records |
| Print a logic sheet | Read logic |

## What stays out

After 1.0, each listed in Linear without a release so that feedback from the open repository can shape it:

| Left out | Why now |
| --- | --- |
| Patterns shared between sites, and patterns whose copies follow them (AIO-1085) | A copy that follows needs composite blocks in the engine |
| Building a program from answers to questions (AIO-1086) | It needs routines that people have used first |
| A simulated unit on the node (AIO-1087) | The bench has the plants; a node build of them is its own piece |
| A helper for balancing (AIO-1088) | The owner left a balancing workflow out of the first release (2026-12-19, question 6 of the commissioning note). Group overrides that expire help with part of it (design lead) |
| Two people on one drawing (AIO-1089) | Work is split by draft |
| Reviews through the first year (AIO-1090) | Tests put off to a season cover the largest part |

Not planned: a script block, blocks installed while the node runs, a button that puts a value into a
running program, and changing part of a running program. Flow-based programming tools offer all four,
and each goes round the review, the shadow run or command authority.

## What this asks of the engine and the library

None of it blocks an issue below; each has a plain fallback.

The engine and the library answered on 2026-12-23. Their releases are estimates.

- **Engine:** a plain description of each class and its behaviour at start, with a small example, served
  beside the catalog facts already asked for. Agreed: the behaviour at start first (engine #1276, 0.15.0), the
  text and the examples in later batches. Help says "no description" for what is not there yet.
- **Engine:** checks as validator findings. Agreed for two of four, after 0.15.0 ("Checks on a drawing").
- **Engine:** a unit value bound without a hand choice. The binder does it today ("Values for each unit"); a guide
  and an example come in 0.14.0. The table for inputs that the host provides, such as the continuity flag
  (engine #1273), is a separate thing.
- **Library:** the clauses of a routine as data on its card. Agreed, a design note first, after library 0.6.0. The
  answer is about the clauses only. The description stays what it is today, the prose of the routine's card, and
  the node shows that text as it is.
- **Library:** the unit values a routine needs, with units and limits. Agreed as one marking that tells a tuning
  number from a value of one unit (library #302, proposed for 0.6.0).

## Build issues

| Issue | Project | Release |
| --- | --- | --- |
| Findings on the commissioning job (AIO-1070) | Node platform | v0.7.1 Commission |
| Findings list, and raising one from where you stand (AIO-1084) | Web workspace | v0.7.1 Commission |
| Values for each unit in the site model (AIO-1069) | Site model | v0.10 Sequences |
| Programs read a unit's values (AIO-1077) | Runtime and sequences | v0.10 Sequences |
| The editor, text view and diff, replay, forms as blocks (AIO-258, with AIO-881 to AIO-884); "How it is meant to run" (AIO-941) | Web workspace | v0.10.1 Engineer |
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
