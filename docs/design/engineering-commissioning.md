# Design note: engineering and commissioning workspace (AIO-176)

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Status: accepted by the owner on 2026-12-19, with all six decisions answered (a seventh was added and answered on 2026-12-21); build issues AIO-247 to AIO-262 are cut. Design only; nothing here is built or tested. Linear issue AIO-176.

**Amended by [graph-views.md](graph-views.md) (AIO-258, owner, 2026-12-21).** The sequence editor is the edit mode of one shared graph component. Its read-only half, with live mode for fault rules and programs and a fault case "Why" tab, ships at v0.7 Diagnose; the editor came later, at v0.10 as decided then and at v0.10.1 Engineer since 2026-12-22. The layout record also holds named frames, notes and a view-only fold. Replay with sandbox forcing and "Open as blocks" for form-generated programs join the editor.

**Amended by [engineering-workflows.md](engineering-workflows.md) (AIO-1067, 2026-12-22).** Decided by the owner: commissioning findings get their own list on the job from v0.7.1. A retest closes one wherever a test exists for it, and only where none exists does a second person record what they checked and how. The drawn editor moves from v0.10 to v0.10.1 Engineer. Design-lead calls: the trend review, counted test attempts, tests put off to a season, the sampling plan, and that an unanswered check on a drawing holds back promotion of a site program.

**Amended by [remote-administration.md](remote-administration.md) (AIO-560, owner, 2026-12-20).** The local witness must be local by the same definition: console or site network, never a remote road. Device actions may be used remotely by whoever holds the right; a local witness per action is a site setting, off by default.

**Amended by [device-onboarding.md](device-onboarding.md) (AIO-871, owner, 2026-12-21).** Classification review by equipment, accepting or rejecting proposed facts one at a time, arrives in v0.5.1 Faults with a proposer for device profiles and naming rules; template apply, bulk accept by template and the exception list stay in v0.7.1. From v0.7.1, Drivers offers a guided "Add a device" flow through scan, accept, enable, describe, publish and bind for one device or one profile batch, writing the same records as the tab pages. The device page carries a computed onboarding strip, the per-device twin of the readiness board.

**Amended: sensor checks (AIO-929, owner, 2026-12-21).** Point checkout at v0.7.1 also covers the sensors in the job's scope. A person on site records an instrument's reading beside the node's, the node judges the difference by a tolerance per class, and readiness counts it. Before this, the list held only the points the node may write, so equipment could be signed off with no sensor ever compared with an instrument ("Sensor checks").

**Amended on 2026-12-21 (owner, AIO-951).** A file pack may also carry a site’s fault rule choices and tuned values, from v0.17; importing them starts nothing (“Fault rule choices in a pack”). File packs (AIO-260) are at v0.17 Integrate, after the first release (owner, 2026-12-22; first planned for v0.10): they matter from the second site on.

**Amended on 2026-12-23 (owner, AIO-864).** A device profile travels alone as one file from v0.11.1, before the packs ([driver-binding.md](driver-binding.md), “Device profiles”).

## Summary and recommendation

Commissioning on a Kelva node is one job per site that ends in a handover the owner accepts in the node. Every step it uses is already designed in an accepted note; this note ties them into one job and adds four things: a point checkout that records the physical effect as well as the read-back, functional tests, a readiness board per piece of equipment, and the handover package. The recommended design, in seven points:

1. **The job is a view, not a second state machine.** Readiness is computed from records the node already keeps: enabled, classified, published, allow-listed, checked out, bound, in trial or shadow, tested, live. Nobody ticks a box the node can compute. The job itself stores only its scope, its sign-offs, its waivers and its package.
2. **Checkout per point, ordered by equipment, usable from a phone.** Each test write is the decided sequence (inspect, apply, read back, release, read back) at the Operator level. Each record adds the physical effect: judged by the node from a paired feedback point where one exists, attested by the person on site where none does (AIO-185). Each sensor in scope is checked against an instrument, and that check writes nothing (AIO-929).
3. **Functional tests are linear scripts, not a rule engine.** Steps set, wait, expect, conform and release. Each write is a timed claim of the person who started the run. Each check is either a comparison on one point, written like a frame condition of a fault rule gate (AIO-16) with an operator, a value, a unit and a tolerance, or a run of the engine’s commissioning verifier over the recorded window. A result is evidence, never a gate.
4. **All model work goes through drafts and publish.** Work is split into drafts by work package. Bulk edit is a filter plus a change, written into a draft. Meaning fields (class, owner, relation) stay proposals until a person accepts them, as decided. Templates, naming rules and device profiles are checked text an integrator can write and carry to the next site.
5. **The sequence editor is a drawn block canvas with the engine’s text form beside it** (owner decision), built on React Flow. Both are views of one draft; the node applies every canvas edit to the engine’s model and validates it, and block positions live outside the content id. Saving changes nothing that runs; admission, shadow and promotion are unchanged. The promotion screen shows every precondition other decisions already set, computed.
6. **Handover is a package with a digest.** It holds the checkout records, deployments and their evidence, test runs, open items and the configuration handover checklist (AIO-17). It fixes the as-commissioned baseline. A person who holds Accept handover, the site's Owner or its own Administrator and never an outside party, accepts it in the node, named and dated.
7. **One `kelva` tool.** It is a client of the public API plus offline commands on files, with no private route. `kelva-node` stays the tool for the box itself.

The note asks nothing new of the engine or the library. It needs three things from sibling notes: the shared shell, point display and report view from the operator workspace (AIO-175), and a listener certificate a phone accepts on the site network from node lifecycle and security (AIO-177). Seven owner decisions are listed at the end, in card order.

## Decisions this note inherits, and its scope

These are settled and the note builds on them without reopening any.

| Topic | Decided | Where |
| --- | --- | --- |
| Scan, record, review, enable; only enabled points are collected; device profiles | Yes | AIO-8 |
| A replaced device suspends its bindings and automation writes until a person confirms it, and asks for a new test write. When the known one is back, its bindings act again and automation writes still wait for a person (since 2026-12-27) | Yes | AIO-8 |
| Classes, owners and relations are proposed then accepted; only people accept, in bulk by template; a site may name its own types, each under one released class (since 2026-12-24) | Yes | AIO-9 |
| Model changes go through drafts and published revisions; a publish that undercuts a binding flags fault rules and shadows, and the publisher chooses hold or run for each active sequence | Yes | AIO-9 |
| Binding by hand when the binder refuses, named and checked for kind, unit and range; bulk binding is binder-only; outputs are bound by hand in the first release | Yes | AIO-31, AIO-9 |
| Shadow first; promotion by a named person with an accepted evidence level, a minimum shadow period and a divergence report; agents may not promote; tuning is a new revision; failure holds, a person rolls back | Yes | AIO-31 |
| Allow list; the test write mechanics (inspect, apply, read back, release, read back); a test write before automation or an agent may command a point, people exempt | Yes | AIO-15 |
| Automation and agents drive a direct output only where the device has a fallback or the point is flagged safe to hold | Yes | AIO-15 |
| The test write must also show a physical effect where a feedback point exists, and recorded commissioning evidence where none does | Yes, 2026-12-19 | AIO-185 |
| Level table shipped as 7, 8, 10, 12, 13, 14, 15, writes off until confirmed on site; Emergency is local only; two stop switches | Yes | AIO-15 |
| Priority slot survey before the table is confirmed; one automation owner per piece of equipment; five stages beside a building management system (BMS) that is already there | Yes | AIO-19 |
| The store is the authority, the site directory a two-way text view; change classes; built-in roles, with test writes and commissioning actions in Technician; outside-party grants end (90 days default); the handover checklist | Yes | AIO-17 |
| A fault rule goes live after a trial and a named person, with a gate or a named waiver | Yes | AIO-16 |
| An alarm can be set out of service, a separate right with a review date | Yes | AIO-10 |
| First release graphics: generated pages and simple floor plans; drawn editor later | Yes | AIO-175 |
| The workspace is React 19 with Vite, an API client with no private route | Yes | Platform outline, AIO-18 |

**In scope.** Everything from an enabled point to the owner’s acceptance: classification review, templates, drafts and bulk edit, binding work, the allow list, the level table confirmation screen, point checkout, functional tests, the sequence editor, the promotion screen, the evidence package, the handover report and the `kelva` tool.

**Out of scope.** The Drivers pages themselves (discover, review, enable) are drawn in the operator workspace note (AIO-175); this note starts where they end. Programming tools for other vendors’ field controllers stay out, as the feature map chose. The deployment lifecycle rules and the test write mechanics are accepted and not touched here.

## The commissioning job

A commissioning job is a named scope (the whole site, a building, or a set of equipment) with a lead person, a start date and a planned handover date. Most sites have one job; a phased retrofit has one per phase, and a unit-by-unit handover beside an existing BMS (AIO-19) is a job per group of units.

### What the job stores

Only what the node cannot compute. Everything else is read from the records other subsystems keep.

| Record | Holds | Written by |
| --- | --- | --- |
| Job | Scope, lead, dates, the test plan (which functional tests apply to which equipment; from v0.10.1 also the share of like units to test and tests put off to a date, [engineering-workflows.md](engineering-workflows.md), “Trend review and retests”) | A person with Commissioning records |
| Waiver | One stage of one piece of equipment, or one point of its Check out stage, that will not be met, with the reason, the person and a review date | A person with Commissioning records |
| Sign-off | A piece of equipment declared commissioned: the readiness it had at that moment, the person and the time | A person with Commissioning records |
| Finding | A thing found wrong, its subject, who has to act and its states (`fd_`, AIO-1070, [engineering-workflows.md](engineering-workflows.md), “Commissioning findings”) | A person with Commissioning findings; accepting one as it is or putting it off needs Commissioning records; an agent may only open one or add a note |
| Trend review | A unit reviewed on its standard charts, with the window and the share of missing data (v0.10.1, AIO-1082) | A person with Commissioning records |
| Package | The handover archive, its digest and the owner’s acceptance | Node builds; the owner accepts, with Accept handover |

All of these live in the node store. The job, waivers and sign-offs are configuration of the site in a new commissioning section of the site revision stream (AIO-17); the package acceptance is an audited act, a finding is a ledger record and a trend review an entry in a log, so none of the three moves a site revision. A sign-off is refused until each finding that stops it is verified, accepted as it is or put off, with the findings named.

### Seven stages

The stages overlap in time: a VAV box can be in checkout while its air handler is in shadow. Order is enforced only where an accepted decision already enforces it, such as the allow list before a test write and a test write before an automation claim.

1. **Connect.** Networks configured, devices scanned, reviewed and accepted, points enabled (AIO-8, AIO-19 survey and watch). Done when every device in scope is accepted and its enabled points read ok.
2. **Model.** Points classified with templates, naming rules, tags and profiles; relations drawn; populations attested; published (AIO-9). Done when every enabled point in scope has an accepted class and owner in a published revision.
3. **Prepare commands.** Points added to the allow list with limits and behaviour on loss; a device fallback or safe-to-hold flag for each direct output; the priority slot survey; the level table confirmed (AIO-15, AIO-19). Done when the table is confirmed and every point the job will command is on the allow list.
4. **Check out.** A test write per allow-listed point, with the physical effect where AIO-185 requires it, and a sensor check per sensor (this note). Done when every allow-listed point in scope has a current checkout record and every sensor on the checkout list has a current check that passed.
5. **Programs.** Fault rules bound, replayed, trialled and made live (AIO-16); sequences bound, run in shadow, reviewed and promoted (AIO-31). Done per deployment.
6. **Test.** Functional tests from the job’s plan (this note). Done when each planned test has a passing run or a waiver. From v0.10.1 the run must still be current, a test put off to a date counts and is named, and a unit the sample left out has no planned test ([engineering-workflows.md](engineering-workflows.md), “Trend review and retests”).
7. **Hand over.** Package built, owner accepts, the configuration handover checklist done (AIO-17). Done when a person with Accept handover accepts.

### The readiness board

The board is the job’s main screen: one row per piece of equipment, one column per stage, each cell computed. It filters by building, floor, system and class, and on a phone it shows one piece of equipment at a time. Three example rows:

| Equipment | Connect | Model | Prepare | Check out | Programs | Test | Hand over |
| --- | --- | --- | --- | --- | --- | --- | --- |
| AHU-1 | Done | Done | Done | 18 of 22 writes, 5 of 6 sensors | 4 rules live; SAT reset in shadow, day 5 of 7 | 1 of 3 passed | Not started |
| VAV-2-14 | Done | Done | Done | Done | 3 rules in trial | Waived: no reheat valve | Not started |
| VAV-2-15 | Done | 2 proposals open | Blocked: not published | Not started | Not started | Not started | Not started |

A cell is one of: not started, in progress with a count, done, waived (named, with a review date) or blocked with its reason. From v0.10.1 the Test cell may also read “not in the sample”, and a done cell counts the tests put off. A Hand over cell of a piece that is signed off says how many findings were opened since. A blocked cell links to the record that blocks it.

The board has one row per piece of equipment, so a device whose points are on no equipment yet shows instead in the onboarding strip of its device page ([device-onboarding.md](device-onboarding.md)). The board is under Checkout in Engineering mode, from v0.7.1 Commission. Engineering opens on Open work, which shows the count of the worklist below and links to it ([operator-workspace.md](operator-workspace.md), "Where each page lives").

Beside the board, a **worklist** sorts the next actions by what they unlock, in the way the site model note’s applicability view sorts missing facts by the number of rules they unlock. “Accept the class of 12 points on VAV-2-15” is above “name a waiver”. Open findings are items on it, those that stop a sign-off first.

### Equipment in commissioning

Equipment under commissioning misbehaves on purpose: dampers are stroked, fans start and stop, values go out of range. Without a marker its alarms and fault cases reach operators who cannot act on them.

Decided (owner, 2026-12-19, question 2): an Engineer (the right Commissioning records) may mark equipment “in commissioning” with an end date (default 30 days, at most 90). While marked:

- its point alarms are set out of service with the end date as the review date (AIO-10). They are still evaluated and recorded, and are routed only to the job’s team;
- its fault rules stay in trial and open no case;
- every page that shows it, and the point display of each of its points, carries the marker.

The mark ends at sign-off, by a person, or at the end date. At the end date alarms return to service and a node alarm says the date passed without a sign-off. Agents cannot set or clear the mark.

## Point checkout

Checkout is the test write of AIO-15 run at the scale of a building, with the physical effect recorded as AIO-185 requires. The read-back proves the controller took and released the value; it does not prove the damper moved. A checkout record holds both. Checkout also proves the sensors, by a check that writes nothing ("Sensor checks").

### The list

The node builds the checkout list from the allow list and the sensors inside the job’s scope, grouped by equipment. Within one piece of equipment the order is: sensors, then enables and modes, then setpoints and requests, then direct outputs. Sensors come first because the writes that follow are judged partly by what they read. The order is a suggestion; a person may take any point next. Each direct output shows its feedback point when the site model pairs one (the pairing relation of AIO-9), such as a damper command and its position feedback, or a fan start command and its status.

A **direct output** is an actuator command: a position, speed or start and stop command on a valve, damper, fan, pump or compressor. Which Brick classes count is a list in the vocabulary pack, reviewed once and shipped as data (proposed; the list is not written yet).

**Manual slots (amendment, 2026-12-19).** The priority slot survey before the command level table is confirmed (AIO-144, AIO-253) also records which slots people use for manual overrides at this site. Slot 8 is preselected; the commissioning person adds any other slot, with an optional exception per device whose vendor uses different slots. The list feeds the AHU-0027 override flag (fault note, amendments), and a change is recorded like any other commissioning fact. A change is treated as a rebinding of the affected points: their fault rule instances restart, and a case that clears because of the change cannot close as verified (fault note, amendments). The same holds for any binding or commissioning change: a clear that follows it is not proof of a fix.

### One point

1. **Values.** The node proposes test values by kind, inside the allow-list limits: for a binary point the opposite state; for a direct analog output two positions (25% and 75% of range by default); for a setpoint the present value plus and minus a step (2 °F or 1 °C by default for temperatures). The person may change them within the limits.
2. **The write.** Inspect, apply at the Operator level with a short expiry, read back, release, read back, as decided. The record keeps the priority array before and after where the protocol has one.
3. **The physical effect.** Judged as in the table below.
4. **The verdict.** Passed, failed with a reason, or stopped. A failed point stays unqualified and can raise a light work item for the fix (FS-17; work items exist from v0.9).

| Point | Physical effect | How it is judged |
| --- | --- | --- |
| Setpoint, mode, enable, request | Not required by AIO-185 | Read-back only. The person may add an observation |
| Direct output with a paired feedback point | Required | By the node: after the apply, the feedback moves toward the command and settles inside a band within a settle time, and returns after the release. Defaults: position within 10% in 120 s; status matches in 60 s; speed within 10% in 120 s. The feedback samples are kept with the record |
| Direct output with no feedback point | Required | By the person on site, who records what they saw from a short list for the class (moved as commanded, moved partly, did not move, could not see), with an optional note and photo. Only “moved as commanded” passes |

The defaults are guesses, not measurements; a site may change them per class. A feedback judgement that fails can be overridden by the person’s on-site observation, recorded as such with a reason, because feedback sensors are themselves sometimes wrong.

### Sensor checks

Decided (owner, 2026-12-21): checkout proves sensors as well as outputs, at v0.7.1 Commission. Fault rules and sequences act on these readings, and a sensor that is wrong looks like a room that is wrong: in a 2022 study of field fault data, a faulty zone temperature sensor or an abnormal zone temperature was reported on 46% of air terminal units at some point. The study does not separate the two, and its sample does not represent the whole country (["What We Learned From Analyzing 18 Million Rows of Commercial Buildings' HVAC Fault Data"](https://eta-publications.lbl.gov/sites/default/files/what_we_learned_from_analyzing_18_0.pdf)).

**Which points.** Every enabled point in scope whose accepted class is a measured input, whether or not it is on the allow list. Four kinds are left out: a point the node calculates or takes from a service, a point whose value is a setpoint or a command, a point whose class has no tolerance and no states to match until the site sets one (“Tolerances” below), and a feedback point that a current, passing output checkout judged. That last one has already been seen to follow its output. Where a person overrode the feedback judgement, the feedback sensor is in doubt, so it is listed.

**One check.**

1. The person measures at the sensor, names the instrument (and its calibration date, if known) and enters its reading. For a binary input they enter the state they see.
2. When the reading reaches the node, the node makes one fresh read of the point and keeps both values with their units and times. The read is charged to the person's account inside the network's diagnose share, as a probe is ([troubleshooting-toolbox.md](troubleshooting-toolbox.md)). The node judges the check only when that read succeeded within 30 seconds of the reading arriving, with quality ok, and the device does not flag the value as in fault, overridden or out of service. Anything else gives “could not measure” with its reason, an exhausted share included. The page being live is a help to the person and never part of this rule.
   A reading is **late** when it was typed more than 30 seconds before the node received it. “Late readings” below says how it is judged.
3. The node compares the two. A difference at or inside the tolerance passes; a binary or multistate input passes when the states match.
4. The verdict is passed, failed, or could not measure with a reason, with an optional note and photo. A failed check can raise a light work item once work items exist (v0.9), as a failed write can.

**Which check is current.** The latest judged check by the time the node received it, so a failure after a pass reopens the point. “Could not measure” judges nothing and leaves an earlier result standing. A late check is the exception, below.

**Late readings.** A reading typed with no signal waits on the phone and is sent later ([operator-workspace.md](operator-workspace.md), “Unsent input on a phone”). No fresh read can answer it, so the node judges it against the sample its history holds for the time it was typed, under the same conditions and within the heartbeat rule of [histories.md](histories.md).

- The record keeps the sample's own time and says “judged from history” wherever the check is shown, the handover package included.
- History keeps a sample only when the value moves by the point's dead-band. Where that dead-band is more than a quarter of the tolerance, the verdict is could not measure. So it is with no such sample, or with a typed time marked uncertain, and the person checks again.
- A late check never replaces a judged check the node received before it, whichever was typed first. It becomes current only where the point has no judged check that still stands, and only if it was typed after whatever last ended one. Otherwise it is kept beside the current check. Where the two verdicts differ, the list and the board mark the point “check again” and the count does not move.
- Several late readings are taken in the order the node receives them, under the same rule.

**Where it is recorded from.** The origin of a check is the origin of the session that delivers it to the node, decided by the node ([remote-administration.md](remote-administration.md)). Nothing in the request states an origin, and a field that claims one is ignored. So a reading typed in a plant room and sent over a cellular connection comes from a remote session and is refused. It stays on the phone with that reason, and is accepted when the same person sends it from a local session.

**Tolerances.** They are data in the vocabulary pack, one per class, and a site may change them per class. A tolerance is a difference in the sense of [units-locale-time.md](units-locale-time.md), so it converts without an offset. One given as a percentage is of the instrument's reading and carries a floor, so a reading near zero can still be judged. A smaller tolerance is the safer direction. The site may set one from zero up to twice the shipped default and no further, and a larger one is a looser change ([settings-and-rights.md](settings-and-rights.md)). Each check keeps the tolerance it was judged by, and a later change judges nothing again. A class with no shipped tolerance and no states to match, such as a power reading, is not on the list until the site sets one, from which point it is judged. Until then the board counts those points apart as “no tolerance set”, and they do not hold the stage open. The defaults below are guesses, not measurements, to be set on the bench and corrected at real sites, like the feedback bands.

| Class of reading | Default tolerance |
| --- | --- |
| Air temperature | 1 °C difference (shown as 1.8 °F) |
| Water temperature | 0.5 °C difference (shown as 0.9 °F) |
| Relative humidity | 5 percentage points |
| Carbon dioxide | 100 ppm |
| Pressure and flow | 10% of the instrument's reading, with a floor per class |
| Meter register, energy or volume (from v0.11.1) | 1% of the reading on the meter's display, with a floor per class |

**What it changes.** Nothing in the device. A person corrects the sensor or its offset in the controller, with the controller's own tool, and checks again. The check blocks no write, no fault rule and no promotion: it is evidence that readiness counts and the handover package carries. One reader asks for it: from v0.11.1 the energy ledger takes a register read over Modbus only with a check that passed and still stands, or a waiver ([metering-energy-emissions.md](metering-energy-emissions.md), “A register read over Modbus”). It also **qualifies nothing**. It is a record kind of its own (`sk_`), and the qualification gate of [command-authority.md](command-authority.md) reads only test write records (`ck_`), so a passing sensor check on an allow-listed point leaves that point unqualified. A sensor nobody can reach is waived by itself: a waiver of the Check out stage may name one point, with a reason and a review date. The other points of the equipment stay owed, and the board shows open and waived counts side by side.

**Not in the first release:** checking a sample of like sensors in place of each one, and a calibration schedule.

### Many points at once

Twenty VAV dampers of one class can be stroked as one step: the person picks the points, the node paces the writes inside the network’s request budget, at most 10 at once by default (site setting), and judges each from its feedback. Points without feedback cannot be batched, because each needs its own observation, and neither can sensor checks. The person chooses the batch, since stroking many dampers at once moves the air system.

### The states of a run

A checkout run is in one of four states (design lead, 2026-12-22, AIO-252, AIO-521). The node decides the state, stores it with the people in the run, and every page shows the same one.

| State | What it means | What moves it on |
| --- | --- | --- |
| Under way | Steps may be applied | To paused, when the run has a remote writer and its local witness leaves or stops answering. To finishing or sealed, when a person ends the run |
| Paused | No test write is applied and none is accepted. The release of whatever a step had applied was asked for at once, and that step is recorded as stopped | To under way, when a local witness has answered for 30 seconds without a miss, or when the last remote writer leaves the run. To finishing or sealed, when a person ends the run |
| Finishing | The run has ended. A release has not landed yet, or an observation window is still open (“When a run's record is sealed”) | To sealed, when the last release has landed or is marked abandoned and the last window has closed |
| Sealed | The record is complete and never changes | Nothing |

**A remote writer.** A run has one from the first test write the node accepts from a remote session until that person leaves the run. Only such a run can pause. A remote write with no local witness answering is refused and changes no state. Where a site has waived the witness for a class of point ([remote-administration.md](remote-administration.md)), a run that has taken only points of that class never pauses; in any other run a pause holds every step.

**Answering.** The witness's run page answers each heartbeat of the event stream, one every 15 seconds, with a small request of its own, and only while the page is on the screen. The witness is answering while the node received the last of these, from a local session, no more than 35 seconds ago on its own monotonic clock. That is the two missed heartbeats of the “not live” rule ([operator-workspace.md](operator-workspace.md)) and 5 seconds for a slow network, so one lost answer costs no step and two do. The 35 seconds, and the 30 before a run resumes, are constants and not settings. An answer is not an act: it is not journaled and does not hold off the session's idle limit. Recording an observation is an act and does. The run page warns the witness 2 minutes before that limit and offers one button to stay, which is an act too. It shows that the page is in front of the person, not that they are looking at the equipment.

- **A locked phone is not answering.** Neither is a phone showing another app, its camera included, a hidden browser tab, or a phone with no signal. The run pauses at most 35 seconds after the last answer.
- **Leaving counts at once:** the witness leaves the run, signs out, loses the right to witness, or their session ends or turns remote.
- **The page says so first.** While a person is the witness, the run page keeps the screen on where the browser allows it, and says that locking the phone or opening another app pauses the run and releases the step.

**What a pause does.** Nobody on site is watching the equipment, so the node ends the step's claim at once, through the ordinary release of [command-authority.md](command-authority.md), and commits “stopped” with it. The release may land later. On a binary or multistate point of a virtual array it waits for the point's minimum interval, so a pause cannot short-cycle a fan or a compressor. If the device does not answer, the step reads “stopped, release pending” until the release lands or is marked abandoned. The record keeps when the release was asked for and when it landed.

**Resuming applies nothing.** A step that a pause stopped is made again only by a person's new act, once the run is under way. The 30 steady seconds keep a witness on a weak signal from swinging the run between states.

**The remote writer drops and the witness stays.** The run stays under way, because somebody on site is watching. The step is released at its own expiry, or earlier by anyone in the run.

**Nobody remote.** A person on site who does both jobs and locks the phone leaves the run under way: nothing new is applied without them, and a step already applied is released at its own expiry.

**A restart of the node.** While the node is down the device keeps what the step wrote. When it starts:

- A run with a remote writer that was under way or paused comes back paused, because its witness has to answer again. An applied step is recorded as stopped and its release is asked for as soon as its claim has been checked against the device, with no wait for the time sync (“Leases across a restart” in [command-authority.md](command-authority.md)).
- A run with nobody remote comes back under way. Its step keeps its claim to its own expiry, as the ledger decides after a restart. A step the node was judging from feedback is recorded as stopped, since the samples have a gap. A step with no feedback stays open and can still receive its observation until its release.
- In either run a restart closes every observation window, the 2 minutes that follow a failed feedback judgement, and nothing else: a step that is not released yet has no such window. A finishing run is therefore sealed once no release is pending.

**A run left open.** A run with nothing applied and no act by a person for 12 hours, a constant, ends by itself, so a forgotten run is sealed and its line leaves Now.

The tests must cover, by these names or better ones:

| Scenario | Required behaviour |
| --- | --- |
| The witness locks the phone in the middle of a step | Paused within 35 seconds; the release asked for at once; the step recorded as stopped |
| The witness unlocks the phone | Still paused until they have answered for 30 seconds; the step is not applied again |
| One answer is lost, and later two in a row | Still under way after the one; paused after the two |
| The witness's signal comes and goes | No resume until 30 seconds without a miss |
| The witness's answers start to come from a remote session | They do not count; paused |
| The remote engineer writes while no witness is answering | Refused; the state does not change |
| The remote engineer's connection drops while the witness answers | Under way; the step released at its own expiry |
| The node restarts in the middle of a step of a remote run | Paused; the step stopped and released without waiting for a trusted clock |
| The node restarts in the middle of a step with nobody remote | Under way; the step released at its own expiry; a feedback judgement ends as stopped |
| The node restarts while a step with no feedback waits for its observation | With nobody remote, the step stays open and an observation before its release judges it. In a remote run the step is stopped, and a later observation is a note |
| The node restarts in the 2 minutes after a failed feedback judgement | The window closes; the verdict stays failed; a later observation is a note |
| The witness's session reaches its idle limit | The page warned 2 minutes before; the session ends and the run pauses |
| A pause comes while the device is not answering | “Stopped, release pending”; the run is not sealed until the release lands or is marked abandoned |
| A pause comes inside a binary point's minimum interval | The release is recorded at once and written after the interval |

### The record

The checkout record (`ck_`) is the test write record of AIO-185, extended. One record per run, append-only; the latest passing record is the current one. A sensor check is a separate kind of record (`sk_`), append-only, one per check.

| Field | Holds |
| --- | --- |
| Point and device | Point id; the device’s instance, vendor, model, firmware and object id at the time |
| Who and where | The person who wrote and the witness on site (or one person doing both), the time, and each session’s origin (local or remote, per AIO-17) |
| Write | Values, read-backs, release verified, priority array before and after |
| Physical effect | Not required, judged by feedback (with the samples), or attested (with the observation and note) |
| Verdict | Passed, failed with reason, stopped |
| Job | The commissioning job it belongs to, if any |

| Field of a sensor check | Holds |
| --- | --- |
| Point and device, job | As above |
| Who and where | The person, the delivering session's origin (always local), the time received, and for a late reading the time typed |
| Values | The node's and the instrument's, each with its unit and time; whether the node's came from a fresh read or from history; the instrument and its calibration date |
| Judgement | The tolerance used, the difference, and passed, failed, or could not measure with its reason |
| Extras | The note, and the idempotency key |

A photo is an attachment that names the record, never a field of it, so either record is whole without one ([file-store.md](file-store.md)). The run's id is made when the run starts, so a photo taken during a step has a record to name.

**When a run's record is sealed.** At the later of two moments: the release of its last step has landed or is marked abandoned, and every observation window has closed. A step whose feedback judgement failed opens one for 2 minutes, which closes early when the observation arrives, so an earlier step can hold the record open as well as the last one. Until then the run shows “finishing” and its verdict is the one the feedback gave, failed, so nothing is qualified early. A restart of the node closes every such window (a step not released yet has none), so a record that waited only for one is sealed as it stands. A sealed record never changes: a later observation or photo is added beside it. A sign-off covers the records and files the node received before it.

Each check writes the journal kind `checkout.sensor_checked` in the same transaction, with the point, the verdict, whether it is late and whether it became current.

A record stops being current when the device is replaced (decided), when a rescan shows the point’s object identifier, kind or unit changed, when its paired feedback point changes, or when a person revokes it. A sensor check also stops being current when the point’s accepted class or its scaling in the node changes, or, for a Modbus point, its data type, word order or byte order, or when a publish changes the accepted multiplier of its scale register ([driver-binding.md](driver-binding.md), “Modbus”). It does not expire with time: nothing physical ages on a calendar, and a time limit would only produce re-tests nobody needs (proposed).

### Who and where

A test write needs the Technician role or above. Decided (owner, 2026-12-19, question 1): a remote engineer may make test writes while a named person on site watches. The witness signs in from a local session (site network or console, as the Emergency level defines local), holds Operator or above (proposed), and joins the checkout run on a phone. The node refuses a test write from a remote session while no local witness is in the run and answering, and pauses the run when the witness leaves or stops answering (“The states of a run” says what answering is). Where a point has no feedback, the observation is the witness’s, not the remote engineer’s. The record carries both names and both origins; one person on site may be both. Agents never make a test write or record an observation.

A sensor check needs the same role, and always a local session: the person who records it is the person who measured. “Where it is recorded from” above says how the node decides that. A remote engineer can follow the run but cannot record a check, and agents and service tokens never do.

### On a phone

The checkout page is the first page built phone-first: one piece of equipment per screen, the list in order, large controls, the live value and a feedback trace for the point under test, and the observation choices as buttons. A sensor shows its live value beside one number field for the instrument’s reading, in the person’s display units. The trace follows the workspace’s “not live” rule: when two 15 s stream heartbeats are missed, the value and trace grey out with their age, and the node does not judge feedback from a trace that is not live.

An observation or a reading typed while the signal is down waits on the phone and is sent later (AIO-935); a test write never waits. **A late observation never judges a run.** An observation is an answer to one step of one run, and names both. It counts only when the node receives it while that step is open, over a local session, from a person in the run. A step opens at its apply and closes at its release. A step whose feedback judgement failed stays open for 2 minutes more, a constant, so the person on site can override the judgement with what they saw. At any other time the node keeps the observation as a note on the record: the run's verdict and the point's qualification stay as they were, and the person makes the quick test write again. The node uses its own time of receipt for this, never the time the phone says it was typed. An observation from a person who was not in the run is refused.

The page uses the operator workspace’s phone layout and point display (AIO-175). It runs over the site network, so it needs a listener certificate a phone accepts without a warning. AIO-177 proposes a small authority the node makes at first boot, limited to its own names and addresses: a phone installs it once from a QR code on the setup page, and renewals do not change it (pending that note’s owner question 2).

## Functional tests

A functional test puts real equipment into a condition and checks that it responds as its sequence says: step the supply air setpoint and watch discharge temperature follow, switch a zone to unoccupied and watch the box go to its minimum. On a site node the sequence under test is usually in the field controller; sometimes it is a node deployment that is already active. The test is the same in both cases.

### A script, not a language

A test is a script: a schema-checked text file in the site configuration, beside templates and naming rules, with an id, a revision and an author. It names the equipment class or unit it applies to and holds:

- **Preconditions.** Comparisons that must hold before the start, such as outdoor air between 50 and 75 °F and the unit in occupied mode.
- **Abort conditions.** Comparisons that stop the run at once, such as discharge air below 40 °F.
- **A maximum duration** for the whole run.
- **Steps**, run in order, each once.

| Step | Does |
| --- | --- |
| set | Writes a value to a point and holds it for a time. The write is a claim at the Operator level owned by the person who started the run, ending at the end of the step or of the run, whichever comes first |
| release | Ends one of the run’s claims |
| wait | Waits a fixed time |
| expect | A comparison that must become true within a time: a point, an operator, a value with its unit and a tolerance, written like a frame condition of a fault rule gate (AIO-16) |
| conform | Runs the engine’s commissioning verifier over the window just recorded: the sequence’s program revision fed the trended inputs, its computed outputs compared with the trended outputs within tolerances. It issues the verifier’s receipt |
| observe | Asks the person to confirm something only eyes can see, from a short list, as in checkout |

There are no branches, loops, variables or arithmetic. A test that needs them is a sequence: admitted as a program and run in shadow, which the node already knows how to verify and explain. This is what keeps functional tests from becoming a second rule engine.

### A run

1. A person with the Technician role or above starts a script on one unit. The node checks the preconditions, the allow list for every point the script writes, and the job’s “in commissioning” mark.
2. The node asks the drivers for the refresh the expect and conform steps need, as the runtime host does for a deployment, so the recorded window is dense enough to judge.
3. Steps run in order. Each result is stored as it happens.
4. The first failed expect, any abort condition, the stop-all-automation switch or the person’s stop ends the run: every claim it holds is released at once, paced like any release, and the run is recorded as failed or stopped.
5. At the end the run releases its claims and stores the result: each step’s verdict, the claims it made, the receipts, and the history window it judged.

From v0.10.1 each run is a counted attempt that stays, a pass reads “needs a retest” once the program, the binding or a unit value it ran on has changed, and a test may be put off to a date ([engineering-workflows.md](engineering-workflows.md), “Trend review and retests”; AIO-1083).

People are exempt from the test write rule, so a script may write a point with no checkout record. The runner warns before the start when it would, and the run record says so.

The conform step needs no engine change. The verifier reads trend sources as CSV bytes; the node writes the window from history (AIO-55) into that form in memory and passes it in.

### Evidence, not a gate

A passing run is evidence for the handover, as a commissioning receipt is in AIO-31: it never promotes, demotes or blocks a deployment by itself. A job’s test plan may require a passing run before an Engineer signs off a piece of equipment; that is the only place a result is required, and a waiver can stand in for it.

### Unattended runs

Some tests only make sense when nobody is there: a morning warm-up, an unoccupied setback. Decided (owner, 2026-12-19, question 3): a run may continue with nobody watching when every set step writes a setpoint, mode, enable or request, never a direct output, and the whole run fits inside the operator override ceiling of 7 days. Any failure or stop switch ends it and releases its claims. A script with a direct output step needs a person on site, in a local session, for the whole run: the person who started it, or a witness when it was started remotely (as decided for test writes).

### Starter scripts

The library ships no functional tests today. The node ships a small starter set for the reference site, written in this format: supply air temperature reset response, duct static pressure reset response, VAV airflow tracking a setpoint step, VAV reheat valve response, and the occupied to unoccupied change. Whether scripts for library routines should later live in the library, beside the routine they test, is a question for the library, raised once the format is built.

## Site model work

The integrator spends most of a job here. Every change goes through a draft and a published revision (AIO-9, AIO-17); this section fixes how that feels at the scale of a building.

### Drafts by work package

A large import is many small drafts, not one: a draft per floor, per system or per template application. Each draft shows its plan before publish: the change classes it holds, the bindings it would undercut, the derived points it changes, the rules it makes applicable or not. A small draft keeps that plan readable and lets two people work at once. The workspace offers to split a draft that grows past a few hundred changes (a suggestion, not a limit).

### Bulk edit

Bulk edit is a filter, a field and a change, written into a draft.

1. Select rows with the site model’s one filter language (AIO-9), such as every enabled point on VAV boxes of floor 2 whose name ends in DaTmp.
2. Choose a field and a change: set a value, or rewrite a label by pattern.
3. Preview every row’s before and after.
4. Write the changes into a draft; the plan and publish follow as usual.

Fields that carry no meaning for binding (labels, descriptions, declared site tags, poll class, range, stale-after, history settings) change directly in the draft. Fields that carry meaning (class, site type, owner, relation, population) are written as proposals with the source “person, bulk edit”. They are then accepted one by one or, where a template matched, in bulk by template, as the owner decided. Bulk edit cannot accept anything.

Alarm rule fields are refused here with a typed error, in the filter edit and in a returned sheet. Alarm rules are edited live, not through a draft, and changing several in one act needs a plan that names the active Critical alarms it would end. That plan arrives at v0.10 (AIO-117; [alarms-events.md](alarms-events.md)).

**Spreadsheets.** Integrators work in spreadsheets, so the points and equipment tables export to CSV and come back through the same draft: `kelva site export --csv` and `kelva site apply` produce a plan like any text apply. Meaning fields in a returned sheet arrive as proposals.

### Templates, naming rules and profiles

The first templates are generated from the library’s point dictionaries and are read-only. An integrator writes more in the same schema-checked text: naming rules from v0.5.1 Faults, and templates of their own from v0.10.1 Engineer (owner, 2026-12-24, AIO-1187). Until then a site applies the generated templates. The packs that carry them come at v0.17 Integrate (AIO-260).

- **Copy and change.** Copying a generated template records what it was derived from, so a later library change can be compared with it.
- **Start from a finished unit.** An accepted unit becomes a template: its class, its site type, its parts, the points with their classes, and the relations inside it. Names become patterns that the person edits. Addresses and ids are never taken along.
- **Checked on save.** Every class exists in the vocabulary pack, each point’s kind agrees with its class, each quantity with its unit, each relation with its ends, and a site type is one that the site has ([site-model.md](site-model.md), “Site types”). A failed check names the line.
- **Applied as proposals.** Applying a template to devices or groups of points proposes classes, owners and relations; it accepts nothing. Re-applying a changed template proposes only the difference; equipment already made from it does not change by itself.
- **Carried between sites.** From v0.17 Integrate, templates, naming rules and device profiles export as one file pack with their digests and import on another site as drafts (AIO-260). A pack also carries the site types, tag declarations and own words that its parts use; a type keeps its id, and it arrives as a proposal. The same id with another parent or meaning is shown as a change of the site’s type and never applied by the import. A parent that this node’s vocabulary lacks refuses that type. A key that the other site already uses for something else is shown and settled by a person. An opening of a point to agents never travels in a pack ([command-authority.md](command-authority.md), “Points that agents keep off”). A single device profile already travels as one file from v0.11.1 (owner, 2026-12-23, AIO-864), and a pack carries that same file. Profiles also have a public folder in the repository from v0.5.1 (owner, 2026-12-23, AIO-1107). Apart from that there is no registry or market at v0.17; one may come later. A pack can also carry fault rule choices, below.

#### Fault rule choices in a pack

A provider who tunes rules on one site should not start from the defaults on the next (owner decision of 2026-12-21, AIO-951; at v0.17 since 2026-12-22). So a pack may also carry which fault rules a site runs and how they are tuned. The rest is the design lead’s, 2026-12-21.

**What the part holds**, one row per rule and equipment class: the rule’s bundle id and content id, the suggested gate it ran with, named by its digest, and each tuned parameter with its unit, the card’s default and the value. The part has its own format, `kelva/fault-choices/v1`. A site that has tuned nothing, which is every site until a rule can be tuned there (AIO-950), exports choices only.

**Read as hostile input**, by the pack’s one bounded reader (AIO-260): at most 1 MiB and 2,000 rows, 32 parameters a row, 200 characters for an id, a class or a unit and 500 for a reason. An unknown key, a repeated row or a part over a bound refuses the whole part with a typed error, before any row is looked at.

**What never travels:** names of the site, its equipment or its people, device addresses, bindings, installation facts, waivers, a gate the site wrote itself, trial results, labels and cases. Those are answers about one building. A site-written rule does not travel either: it is a program and not a choice, so the export lists it as left out.

- **Units tuned differently.** One class gets one row per rule. Where its units differ, the export shows each set of values with the number of units that run it, and the person picks one. Until they do, the row carries the rule with no tuned values.
- **Reasons.** A tuning reason is free text and can name a person or a room, so it stays behind unless the person ticks that row after reading it.
- **Preview.** The export shows exactly what the file will hold, and what it leaves out.

**Importing starts nothing.** The node checks each row and puts it in one of these groups:

| Group | When | What the person can do |
| --- | --- | --- |
| Matches | The rule is in this node’s library with the same content id, and each tuned parameter has the same unit and default on its card | Take it |
| Card changed | The same content id, but the unit or the default of a tuned parameter differs. A card whose words alone changed is a match | Take the rule with the card’s defaults, or with the values after reading both. A value whose unit changed is refused and never converted: only the default is offered for it |
| Logic differs | Another content id. An engine or library advance can change many at once | The same choice, for the group or per row. Each value is marked “tuned on other logic”, and the mark stays on its tuning record |
| Not here | The rule, the class or the parameter is not on this node, or the value is not one that parameter may take | Nothing; listed with the reason |

**What a value may be** is one check, the one tuning on this node makes (AIO-950): the type and unit of the card’s default, finite, and inside the range the card allows. The library’s cards give no range yet; until they do, the import says so beside each value.

**The gate’s digest** is only compared. The same digest as this node’s suggested gate for the rule reads “same suggested gate here”, another one “the suggested gate has changed”. Neither records a gate.

What the person takes becomes a selection for the one-step trial start ([fault-detection.md](fault-detection.md), “Enabling in bulk”), with the values as proposed tuning (“Site tuning” there). The start names each value and checks it again for each pair. A value the person took is in the deployment from its first frame, so the trial judges the tuned rule and not the default. The tuning record names the pack’s digest and the person who took it. Gates are recorded here, on this building, and every rule passes its own trial here.

Exporting and importing this part need Fault work, and both are audited. Someone who holds only that right imports this part of a mixed pack; the rest is listed as not theirs to import. An agent may read an import’s preview and propose the set; it imports nothing.

Tests the build owes: a round trip between two simulated sites; each group above, and one content id change over every row; two units of a class tuned differently; an export that holds no name, address, label or reason nobody ticked; a class this site lacks; a value of the wrong type, one that is not finite and one outside a range; a changed unit; a changed gate digest; each bound passed by one, an unknown key and a repeated row, refused with a typed error; an export from a site that tuned nothing; an import that starts nothing and records no gate; the same pack imported twice.

### Binding work

Three screens, all on the site model note’s design:

- **Coverage and worklist.** The applicability table as a worklist: which library rules bind where, and for the rest whether the gap is a missing site fact (fix it here) or a tentative library mapping (bind by hand or wait).
- **Bulk binding.** One program over a selection of units, results grouped by decision pattern, refused units listed by reason. Bulk never binds by hand.
- **Binding by hand.** A first-class screen, not an exception dialog, since it is the common path for some time (41 of 137 fault rules get a complete plan at library `37b6f1f4`). Search candidates by device fact, kind and unit; see the binder’s refusal beside the choice; the checks for kind, unit and range run before save. For an output, the screen also shows the point’s allow-list entry, its fallback or safe-to-hold flag and its checkout record, so a missing one is visible at binding time and not first at promotion.

## Sequences: the editor, shadow and promotion

### The site sequence editor

Decided (owner, 2026-12-19, question 4, not as recommended): the first release has a drawn block editor, where a person places blocks on a canvas and wires them. It ships in v0.10.1 Engineer (owner, 2026-12-22; first planned for v0.10), with the text form beside it as a second view of the same draft.

- **Canvas.** A drawing surface built on React Flow (`@xyflow/react`, MIT; 13.1.0, released 2026-12-10, works with React 18 and 19, so it fits the workspace’s React 19 and Vite stack). Blocks are nodes with one handle per input and output connector, and connections are edges. A palette lists the blocks the engine can author, taken from the class list in the JSON Schema oce-author publishes for its sequence wire form, searchable by CDL name and by what a block does. Selecting a block opens its parameters in the side panel, with types, units and bounds from the same schema. A connection between connectors of different types (Real, Integer, Boolean) is refused as it is drawn, so nobody draws an edge the validator would reject later. The same component, read-only and with live values, is the live logic view of AIO-31 and the graph on a phone.
- **Text.** The oce-author text form in a code editor tab beside the canvas. A person may edit either view; both show the same draft. The validator’s findings, with their stable codes, show at their line in the text and on their block in the canvas. Saving formats to the canonical text.
- **Vectors.** Site vectors in the engine’s vector format sit beside the source and replay at admission. They raise confidence, not the evidence level, as AIO-31 set.
- **Diff.** Between two revisions, the engine’s structural diff, which tells “graph equal, parameters differ” from a logic change.
- **Library programs** open read-only. “Copy to site” makes a site program that records what it was derived from; while its graph stays equal it keeps the library-derived level.

**Owner direction, 2026-12-19:** “We plan to let users build their own routines alongside agents as well using the blocks. The included G36 and library is a starting point.” Site-authored routines are a first-class use of this editor, not an exception. An agent may draft one, run it in shadow under a grant ([agent-tools.md](agent-tools.md)) and propose it; a named person promotes it after the same evidence and shadow run as a library routine (AIO-31). Kelva’s rule that it adds no control content covers what the repository ships, not what a site builds.

### How the canvas edits a program

The text form stays the stored source of a program revision, as AIO-31 set, so admission, the content id, binding, shadow and promotion do not change. The canvas never writes text itself. Each edit (add, delete or rename a block, connect, disconnect, set a parameter) is an operation sent to the node, which applies it to the oce-author typed model, keeps the comments the wire form drops, validates and returns the updated draft with its findings. One validator, in Rust, judges both views. The browser checks only types and required fields from the schema, for quick feedback.

**Layout.** Positions carry no meaning: the engine’s model has no place for them, and moving a block must not change the content id. The node keeps a layout record beside each program (block names to positions, and the viewport), outside the content id. Moving blocks saves the layout without a new revision and without a new shadow period. Renaming a block in either view keeps its position. A program with no layout (a library routine, an import, or blocks added in the text) is laid out automatically, left to right from inputs to outputs, with dagre (`@dagrejs/dagre`, MIT). A person may then move blocks and save. elkjs was considered and left out: its licence (EPL-2.0 or GPL-3.0) does not fit the node’s MIT and Apache-2.0 licence.

**Size and access.** The largest library routine sets the size the canvas must handle; whether React Flow needs to skip drawing what is off screen for it is measured when built. Every canvas action has a keyboard path, and the text tab is the full alternative for a screen reader. On a phone the canvas is read-only.

**What stays out.** No composite blocks or sub-sequences drawn as one block, since the engine’s sequence is flat. No notes, colours or free drawing stored in the program; named frames, notes and a view-only fold live in the layout record instead ([graph-views.md](graph-views.md)). Library programs open read-only until copied to the site.

Saving changes nothing that runs. Admitting makes a program revision; binding, shadow and promotion follow AIO-31 exactly. Operator graphics stay the generated pages decided for the operator workspace; edit mode is for sequences only, and every other graph on the shared canvas is read-only ([graph-views.md](graph-views.md)).

### Shadow and the promotion checklist

The promotion screen shows the decided gate (an evidence level the site accepts, the minimum shadow period, the divergence report reviewed) and every precondition other decisions put on a writing deployment, each computed:

- every output point is on the allow list, with its limits;
- every output point has a current checkout record, with the physical effect for each direct output (AIO-185);
- every direct output has a device fallback or a safe-to-hold flag (AIO-15);
- the level table is confirmed for the site and the slot survey found no other writer in the deployment’s slot (AIO-15, AIO-19);
- beside a BMS, the equipment’s automation owner is the node (AIO-19);
- the equipment is not marked in commissioning, or the person promoting confirms they mean to promote during commissioning;
- every unit value the program reads is there, and confirmed or accepted by name by the person promoting ([engineering-workflows.md](engineering-workflows.md), “Values for each unit”);
- from v0.10.1, for a site program, every check on the drawing that needs an answer has one, and every test kept from a replay passes or is retired ([engineering-workflows.md](engineering-workflows.md), “Checks on a drawing” and “Keeping a replay as a test”).

The last two lines guard the way to a new revision. They refuse no warm rollback inside the soak period.

From v0.10.1 the screen also shows a saved comparison with the revision that runs now, where there is one. It is information, not a condition.

The Promote action stays disabled, with each unmet line named, until all hold. The node enforces the same checks when the action arrives through the API, so a client that skips the screen is refused with the same reasons. Promotion remains a named person’s act with the Promote right.

## The evidence package and the handover report

Handover ends the job. The node builds one package from its records, the owner reads the report made from it, and a person with Accept handover accepts it in the node. The package fixes the as-commissioned baseline that later drift and conformance are read against.

### What the package holds

| Part | Contents | Source |
| --- | --- | --- |
| Manifest | Digest of every part; the site revision number and digest; engine, library and ontology pins; node version; audit chain head | AIO-17 |
| Equipment | Each piece in scope with its readiness per stage, sign-off, waivers | This note |
| Points | Allow list with limits, behaviour on loss and flags; every checkout record, sensor checks, observations and photos included; the sensors with no passing check, by name | AIO-15, this note |
| Command setup | The level table as confirmed, the slot survey result, automation owners beside a BMS | AIO-15, AIO-19 |
| Deployments | Program revisions (content id, evidence level), binding revisions (hand bindings named), promotions, divergence reports, conformance receipts | AIO-31 |
| Fault rules | Coverage report, trial reports, live dates, gates and waivers | AIO-16 |
| Functional tests | Every attempt with its steps, verdicts and receipts; tests put off, with their dates; the units a sample left out, by name; the trend reviews | This note |
| Open items | Findings, with how each closed and those put off; waivers with review dates, failed checks, open cases, deferred work items | This note, AIO-16 |
| Access | The configuration handover checklist: the site is owner-held, an owner administrator with a local account that has no link to a provider, accounts, providers and group rows an outside party made in the owner's name confirmed, each company set before the site was owner-held confirmed, recovery sheet confirmed, outside-party grants with their end dates | AIO-17, AIO-984 |

The package always carries the photos of its records and the balancing contractor's report. It lists the documents on the equipment in scope by digest, and carries them too when the person building it asks for that ([file-store.md](file-store.md)). It never holds secrets, the recovery key, controller files or history beyond the test windows; full history leaves through the history export (AIO-55). It is signed with the node signing pair, Ed25519 and ML-DSA-65, made at first boot, and passes only when both signatures verify ([certificates-and-keys.md](certificates-and-keys.md), “What the node signing pair signs”). Its public keys are on the recovery sheet and in the node’s self-description, so the kelva tool and the owner can check the package away from the node. Its digest is also recorded in the audit trail.

### The report

The report is the package rendered for a person: a summary (what was commissioned, what is open), one table per equipment class, and the exceptions. It uses the operator workspace’s one report view (AIO-175), so it shows in the node and exports as JSON and CSV like every other report.

Decided (owner, 2026-12-19, question 5): the package also carries the report as one self-contained HTML file that prints cleanly from any browser. An owner expects a document to file, and this gives one without PDF generation on the node, which stays with reports in FS-16 (Next). It is an addition to the operator workspace’s report view (which exports JSON whole, CSV per table and prints through a print style sheet), not a second report system. The findings report has the same file from v0.8.1, and one renderer makes both ([operator-workspace.md](operator-workspace.md), “One report view”; owner, 2026-12-21, AIO-924).

### Acceptance

A person who holds Accept handover (the site's Administrator or Owner, never an outside party) reads the report in the node and records one of: accepted, or accepted with exceptions (listed). The act names the person, the time and the package digest, and goes in the audit trail. After it:

- every piece of equipment in scope leaves “in commissioning”;
- the site revision in the package becomes the as-commissioned baseline;
- outside-party administrator grants are listed for the owner to review (they keep their end dates; nothing is revoked by itself).

Acceptance blocks nothing and unlocks nothing in control. Beside an existing BMS a handover can cover a group of units at a time (AIO-19, stage 5), each with its own package.

### Balancing

Decided (owner, 2026-12-19, question 6): no balancing workflow in the first release. Test and balance contractors use their own instruments and tools. The node accepts their report as a document attached to the job ([file-store.md](file-store.md)), which the package always carries, with its digest, and the design airflows they set land in the site model as per-unit values through a draft ([engineering-workflows.md](engineering-workflows.md), “Values for each unit”).

## The kelva command line tool

The accepted notes name about a dozen commands across two binaries. This note makes them one tool with three rules:

1. **`kelva` is a client of the public API**, plus offline commands that work on files. It has no private route and never opens the node store. Anything it does online, the workspace can do, and the reverse. The two commands at the box, `kelva setup` and `kelva console`, use the console socket, because they must work before the HTTPS listener does.
2. **Its online commands are generated from the API’s operation catalog** (AIO-18), as the routes, agent tools and TypeScript client are, so they cannot drift from the API.
3. **`kelva-node` stays the tool for the box**: start, check, recover and restore, run with operating-system rights on the node itself (AIO-17).

| Group | Commands | Online or offline | From |
| --- | --- | --- | --- |
| Identity | `kelva id new <prefix>` | Offline | AIO-17 |
| Site configuration | `kelva site export`, `plan`, `apply`, `diff`, `fmt`; `--csv` for the points and equipment tables | Both | AIO-17, this note |
| Import | `kelva scan`, `kelva devices`, `kelva points enable` | Online | AIO-8 |
| Model content | `kelva template check`, `kelva naming check`, `kelva profile check`, `export` and `import`, `kelva pack export` and `import` | Check offline; import online | This note |
| Sequences | `kelva seq fmt`, `check`, `emit` (oce-author at the node’s engine pin); `kelva program admit`; `kelva bind`; `kelva deploy`; `kelva promote` | fmt, check and emit offline; the rest online | AIO-31 |
| Checkout | `kelva checkout list`, `kelva checkout run`, `kelva checkout sensor` | Online, local session for run and sensor | This note |
| Functional tests | `kelva test check` (offline), `kelva test run`, `kelva test results` | Both | This note |
| Handover | `kelva handover build`, `kelva handover verify` (digest check, offline) | Both | This note |
| Backup and update | `kelva bundle verify`; `kelva preflight <bundle> --to <version>`, the requalification check run from a bundle on any machine | Offline | AIO-17, AIO-64 |
| At the box | `kelva setup`, the network part of first setup; `kelva console`, a live status screen that only reads | Console socket | AIO-390, AIO-391 |
| Diagnostics | `kelva diag trace`, `health`, `exchanges`, `run` and `capture`; `kelva diag watch`, a live screen, at v0.7 Diagnose | Online; `decode` and `open-pcap` offline | AIO-301, AIO-392 |
| Any operation | `kelva api <operation>` | Online | AIO-18 catalog |

**Output.** Human text goes to stderr and a JSON document to stdout, with exit codes 0 (yes), 1 (no: findings or a refusal) and 2 (error), the convention the engine’s `oce` tool already uses. A script or an agent branches on stable codes. `--help` and `--version` print text on stdout.

**Arguments.** `clap` reads them, from v0.4 Serve, when the tool gets its first commands with options (owner, 2026-12-23; AIO-814). The tool, and not the library, writes the answer to a wrong argument: the JSON document on stdout with the code `wrong_argument` and the outcome refused, since nothing was tried, the text on stderr and exit code 2. The library’s own text repeats the argument as it was typed, control characters included, so the typed values are cleaned, with the character classes in `kelva-base`, before the text is shown.

**Terminal screens.** Three commands open a full screen: `kelva setup`, `kelva console` and `kelva diag watch` (decided 2026-12-19, owner; AIO-388). They live in `kelva-cli` behind a `tui` feature that is on by default, so `kelva-node` gains no terminal crate. A screen never writes to equipment. Each has a twin in plain text or JSON, which a pipe or a script gets in place of the screen. Text that came from a device goes through one sanitiser, so that no control sequence reaches the terminal (AIO-389). A screen works at 80 by 24 characters over a serial line, obeys `NO_COLOR`, and gives the terminal back as it was, after a panic too.

**Sign-in.** A person signs in through the browser, so the session is theirs and carries their origin: over a loopback address on the same computer, and with a device code only where that computer has no browser ([configuration-identity.md](configuration-identity.md), “Signing the `kelva` tool in”). The flow is built with the settings commands at v0.4 Serve (AIO-814); a remote road's fresh second factor is carried in the session it makes, so a looser change or a stop switch reset from the tool meets the same floor as in the browser. A script uses a service token (AIO-138). `kelva promote`, a test write and package acceptance need a person’s session; a service token is refused, as the rights already say.

**Versions.** One static binary per platform (Linux, macOS, Windows), released with the node. It refuses with a typed error when the node’s API version or engine pin does not match what it was built for, so `kelva seq check` on a laptop judges a sequence as the node will.

## With AI off and with AI on

Every step of the job is complete with AI off. The commissioning assistant persona is an agent that makes the integrator faster; it gains no path a person lacks and holds no act that needs eyes on the equipment.

| Stage | AI off | AI on adds | Never an agent |
| --- | --- | --- | --- |
| Connect | Scan, filter, profiles, review | Proposes which devices and points to import, or accepts and enables them itself at level 4 with the Publish right (owner, 2026-12-21, AIO-894; [agent-tools.md](agent-tools.md)) | Starting a scan |
| Model | Templates, naming rules, tags, files, bulk edit | Proposes classes, owners and relations with reasons, into a draft marked as its own | Accepting a fact |
| Prepare commands | Allow list and table by a person | Explains which limits the site model and the library cards suggest; it writes no entry ([agent-tools.md](agent-tools.md)) | Changing or drafting the allow list or the table (Authority class) |
| Check out | Checkout list on a phone | Orders the list, notes points that look wrong from their history | A test write, an observation, a sensor check |
| Programs | Binding by hand, shadow, promotion | Proposes a point for each refused input; summarises divergence | Promotion (decided) |
| Test | Scripts by a person | Drafts a script from the sequence’s description and its I/O; explains a failed run | Starting a run |
| Hand over | The report | Drafts the summary text, labelled as drafted by an agent and edited by a person before acceptance | Accepting the package, setting “in commissioning” |

An agent’s proposed facts about the site model land in the classification review with everyone else’s (site model note, AIO-249). Its other proposals, `pr_` records that wrap a plan for a person to approve, land in the proposals inbox of the operator workspace (AIO-175). The agent stop switch blocks its drafts at once (AIO-17). An agent can run the offline `kelva` checks and the dry runs the API offers, which is how it tests a script or a template before proposing it.

## Screens by milestone, and what is shared

The release plan needs fault rules live in v0.5.1, so the model and binding screens come first, before this note’s own v0.6 deadline.

| Milestone | Screens and tools | Node work behind them |
| --- | --- | --- |
| v0.5.1 Faults | Classification review by equipment and naming rules as checked text ([device-onboarding.md](device-onboarding.md)); drafts, plan and publish | Proposers for device profiles and naming rules; the publish plan in the API |
| v0.7.1 Commission | Template apply with its exception list and bulk accept; site types and declared tags ([site-model.md](site-model.md)); coverage worklist, bulk binding and binding by hand for fault rule inputs; readiness board (Connect and Model columns); the “in commissioning” marker | Job, waiver and sign-off records; readiness computation; the in-commissioning mark on alarms and fault rules; `kelva site plan` and `apply` |
| v0.6 Command | Allow list editor; slot survey and level table confirmation (AIO-253) | The slot survey (AIO-144) and the level table |
| v0.7.1 Commission | Findings on the job, raised from where a person stands (AIO-1070, AIO-1084); point checkout on a phone; bulk edit and CSV round trip; board columns Prepare and Check out | Checkout record and feedback judgement (extends AIO-185); sensor checks with a tolerance per class (AIO-929); batch checkout pacing |
| v0.7 Diagnose | Read-only graph canvas, live mode for fault rules and programs, the fault case “Why” tab ([graph-views.md](graph-views.md)) | Live connector values on demand and the case snapshot (AIO-878) |
| v0.10 Sequences | Output binding by hand; shadow, divergence and the promotion checklist; functional test editor, runner and results | Functional test runner; promotion preconditions in the API |
| v0.10.1 Engineer | Sequence editor: the canvas and text views of one draft, vectors and diff, replay with sandbox forcing, forms as blocks; an integrator’s own equipment templates, copied or made from a finished unit, then checked (AIO-1187); the screens of [engineering-workflows.md](engineering-workflows.md): values sheet, written sequence, where a program runs with its roll out, palette and patterns, logic sheet, trend review | Canvas edit operations on the engine model and the layout record; the checks, comparison, roll out and test attempts |
| v0.11 Agents | Assistant proposals inside each screen above, labelled | Nothing new: agents use the same operations |
| v0.12 First release | Handover report and acceptance; the `kelva` tool complete | Package builder, with the handover report in the one HTML form; `kelva preflight` |
| v0.17 Integrate | File packs that carry an integrator’s own templates, site types, naming rules and device profiles to another site, with fault rule choices (AIO-260, AIO-951) | Pack export and import, each kind with its own check |

### Shared with the operator workspace (AIO-175)

This note draws no shell of its own. It uses, from the operator workspace note:

- the shell, navigation and search;
- the one point display (value, unit, quality, age, who is in control), to which this note adds two marks: “checked out” with its date, and “in commissioning”;
- the phone layout, first used by checkout;
- the one report view with JSON and CSV export, for checkout, test runs, coverage, divergence and the handover report;
- the proposals inbox, where the assistant’s `pr_` proposals land; its proposed facts go to the classification review.

The Drivers pages (discover, review, enable) are that note’s, in v0.5.1 Faults.

### Where the code lives

The job, readiness, checkout judgement, the test runner and the package builder are one services-layer crate, proposed as `kelva-commissioning`. It reads the core crates and writes only through command authority (for test writes and test steps) and the change pipeline (for its own records). It depends on nothing above it, as the repository’s layering rule requires.

## Options rejected

| Option | Why not |
| --- | --- |
| A commissioning tracker with checkboxes people tick, as standalone commissioning software works | It copies facts the node already holds and drifts from them. A computed board cannot claim a point is checked out when the record says otherwise |
| Checkout judged by read-back alone | Proves the controller took the value, not that anything moved. The owner decided against it (AIO-185) |
| A test level in the level table | The table is decided. A test write is a person’s act, which is what the Operator level already is |
| Functional tests in a scripting language with logic (Python, a rules DSL) | A second rule engine to verify, explain and audit. A linear script plus the engine’s verifier covers the tests; anything richer is a sequence |
| Functional test results as a promotion gate | AIO-31 keeps conformance evidence out of the gate. A sign-off can require a run; the promotion gate stays as decided |
| Checkout records that expire after a time | Nothing physical ages on a calendar. Device replacement and point changes invalidate a record; time would only make work |
| A remote test write with nobody on site watching | The physical effect needs a person at the equipment (owner decision 1: remote writes need a local witness) |
| A text-only sequence editor, with a read-only graph, in the first release | Owner decision 4: integrators expect to draw logic; the drawn block editor ships in v0.10.1 |
| PDF generation on the node | Reports in PDF are FS-16, Next. A printable HTML file covers the handover (owner decision 5) |
| A balancing workflow | Contractors’ own tools do it better; the node keeps their report (owner decision 6) |
| A `kelva` tool that reads the node store directly | Breaks the one-API rule, and a CLI that bypasses rights is a back door |

## What this asks of the engine, library, drivers and other notes

Nothing new is asked of the engine or the library, and nothing blocks.

| Who | What | Blocking? |
| --- | --- | --- |
| Engine | Nothing new. The sequence editor uses oce-author’s validator and its findings with spans; the conform step uses oce-verify’s tolerance mode, whose trend sources are read from bytes, so the node passes the history window in memory. The stability of these crates for a host is already asked in OCE-1221 | No |
| Library | A question for later, not filed: whether functional test scripts for library routines belong beside the routine. Raised once the script format is built | No |
| rusty-bacnet | The priority array before and after a test write uses the per-slot read already asked in RB-3123 | No; the record keeps what can be read |
| Operator workspace (AIO-175) | Shell, navigation, point display with the two added marks, phone layout, report view, proposals inbox | Yes, for the screens |
| Node lifecycle and security (AIO-177) | A listener certificate a phone accepts on the site network; a node key to sign the package | Yes for phone checkout in v0.6; no for the package |
| Test write record (AIO-185) | The record gains the fields in “The record” above: physical effect, method, evidence, device identity, session origin | Yes, before AIO-185 is built |
| Fault service (AIO-16) | Its frame condition form, with an operator, a value, a unit and a tolerance, is reused for functional test steps; the in-commissioning mark keeps rules in trial | No |
| Alarms (AIO-10) | Out of service with a review date is reused for equipment in commissioning | No |
| Histories (AIO-55) | A history window as CSV bytes for the verifier, and a denser refresh during a test run | No |
| Configuration (AIO-17) | A commissioning section in the site revision stream for jobs, waivers, sign-offs and test scripts | No |

## Owner decisions needed

Seven questions, each brought to the owner as its own decision card, in this order; the seventh came from the review of the technician's day on 2026-12-21. This table is updated as each is answered.

| # | Question | Recommendation | Why it matters | Status |
| --- | --- | --- | --- | --- |
| 1 | Must the person making a test write be on site, or may a remote engineer make it while someone on site watches? | On site: a local session (site network or console), as the Emergency level defines local. Remote people prepare, watch and review | The physical effect needs eyes at the equipment and a hand near its switch. A remote write with a watcher on the phone splits the act from the witness | Decided 2026-12-19: remote, with someone on site watching (not as recommended) |
| 2 | Should equipment carry an “in commissioning” mark that quiets its alarms and cases until handover? | Yes. Set by an Engineer with an end date (30 days default, 90 at most); alarms out of service and routed to the job team; fault rules stay in trial; ends at sign-off or the date | Without it, operators get floods they cannot act on during commissioning, and learn to ignore alarms | Decided 2026-12-19: yes, with an end date (as recommended) |
| 3 | May a functional test run with nobody watching? | Yes, when it writes only setpoints, modes, enables and requests and fits within the 7 day override ceiling; any failure or stop switch ends it. Direct output steps need a person on site throughout | Warm-up and setback tests only make sense unattended; direct outputs are where an unwatched test can do harm | Decided 2026-12-19: yes, setpoint and mode steps only (as recommended) |
| 4 | Is the first release’s sequence editor the text form with a read-only graph, or a drawn block editor? | Text form with the read-only graph; a drawn editor after the first release | A canvas editor is large work. The text form diffs, reviews and suits agents; the graph gives the picture that engineers of building management systems expect to read | Decided 2026-12-19: drawn block editor in v1 (not as recommended) |
| 5 | Does the handover package carry a printable report, or JSON and CSV only until PDF reports arrive? | A self-contained printable HTML report beside the JSON and CSV | Owners file a document. HTML needs no PDF engine on the node and keeps FS-16 in Next | Decided 2026-12-19: printable HTML beside JSON and CSV (as recommended) |
| 6 | Does a balancing workflow belong in the first release? | No. The node attaches the contractor’s report to the package and takes design airflows through a draft | Balancing contractors bring their own tools; the gaps review proposed the same | Decided 2026-12-19: no, attach the balancing report (as recommended) |
| 7 | Does point checkout also check sensors, and does readiness count it? | Yes, at v0.7.1, with a tolerance per class; a person can waive with a reason | Rules and sequences act on sensor readings, and equipment could be signed off with none proven | Decided 2026-12-21: yes, as recommended; at v0.7.1 since 2026-12-22 |

After each answer: a “Decision (owner, date)” comment on AIO-176 (AIO-929 for question 7), and the Status cell here.

## Follow-up build issues

Cut in Linear on 2026-12-19 after acceptance, as AIO-247 to AIO-262 in this order (the checkout record is blocked by AIO-185). Proposed titles, projects and milestones:

| Issue | Project | Milestone |
| --- | --- | --- |
| Commissioning job, waivers, sign-offs and the computed readiness board | Node platform | v0.7.1 Commission |
| Equipment in commissioning: alarms out of service, fault rules held in trial, the marker | Site services | v0.7.1 Commission |
| Workspace: classification review by equipment and naming rules as checked text (split from AIO-249, [device-onboarding.md](device-onboarding.md)) | Web workspace | v0.5.1 Faults |
| Workspace: template apply with its exception list and bulk accept (AIO-249) | Web workspace | v0.7.1 Commission |
| Workspace: drafts, the publish plan and publish (AIO-487) | Web workspace | v0.5.1 Faults |
| Workspace: coverage worklist, bulk binding and binding by hand | Web workspace | v0.7.1 Commission |
| Workspace: readiness board and worklist | Web workspace | v0.7.1 Commission |
| Checkout record with the physical effect, feedback judgement and batch pacing (extends AIO-185) | Points and commands | v0.7.1 Commission |
| Sensor check against an instrument, judged by a tolerance per class (AIO-929, added 2026-12-21) | Points and commands | v0.7.1 Commission |
| Workspace: allow list editor, slot survey and level table confirmation | Web workspace | v0.6 Command |
| Workspace: point checkout on a phone | Web workspace | v0.7.1 Commission |
| Bulk edit by filter, and the CSV round trip through drafts | Site model | v0.7.1 Commission |
| Functional test script format, check and runner | Runtime and sequences | v0.10 Sequences |
| Promotion preconditions computed and enforced in the API | Runtime and sequences | v0.10 Sequences |
| Workspace: drawn sequence editor (React Flow canvas, text view, edit operations, layout record), vectors and diff | Web workspace | v0.10.1 Engineer |
| Workspace: shadow, divergence and promotion checklist; functional test screens | Web workspace | v0.10 Sequences |
| A site’s own equipment templates (AIO-1187) | Site model | v0.10.1 Engineer |
| Site types, declared site tags and own words (AIO-1185, AIO-1186), and their screens (AIO-1188) | Site model, Web workspace | v0.7.1 Commission |
| Integrator templates, naming rules and profiles as file packs | Site model | v0.17 Integrate |
| Handover package, printable report and owner acceptance | Node platform | v0.12 First release |
| The `kelva` tool: catalog-generated online commands, offline checks, preflight | Node platform | v0.7 Diagnose for site commands (AIO-262), `plan` and `apply` at v0.7.1 (AIO-468); complete by v0.12 |

The issues of [engineering-workflows.md](engineering-workflows.md) are listed there.

The agent side needs no issue of its own: the proposals ride on AIO-158 and the agent operations already cut in API and agents.

## Sources, and what was not checked

Read for this note on 2026-12-19:

- **Accepted notes, in full or by section:** [sequence deployment](sequence-deployment.md) (in full), [command authority](command-authority.md) (two gates, fail-safe, decisions), [configuration and identity](configuration-identity.md) (change pipeline, rights, roles, handover), [site model](site-model.md) (classification, templates, revisions, binding), [driver binding](driver-binding.md) (import, binding by hand, test write, replaced devices), [AI-optional control](ai-optional-control.md) (in full).
- **Reviews:** the gaps review and the loose ends, in full.
- **Linear:** AIO-176, AIO-185, AIO-175, AIO-40 and their comments; the project notes of the alarms, fault service, BMS coexistence, API and release plan notes for their decisions.
- **Engine at 707105d9 (development):** the design notes for the [commissioning verifier](https://github.com/jscott3201/open-control-engine/blob/development/docs/design/commissioning.md) (opening sections), the [authoring layer](https://github.com/jscott3201/open-control-engine/blob/development/docs/design/authoring-layer.md) (scope, text form, validator, CLI) and [replay](https://github.com/jscott3201/open-control-engine/blob/development/docs/design/replay.md) (frame sources), and the oce-verify README on trend sources.

Not checked:

- Nothing was built, run or measured. The feedback bands and settle times, the sensor tolerances, the batch size of 10 and the test value defaults are guesses to be set on the bench (Simulation bench) and corrected at real sites.
- The list of Brick classes that count as direct outputs, and the lists of classes that need a sensor check with their tolerances and floors, are not written.
- Whether a phone browser on a site network accepts the node’s certificate depends on AIO-177’s node authority, which waits on that note’s owner question 2.
- The operator workspace note (AIO-175) confirmed on 2026-12-19 that the shared pieces named here fit its draft (one mark slot on the point display, the phone sheet, the report view, the proposals inbox at v0.11); that note is not yet accepted.
- Commissioning practice (ASHRAE Guideline 0 and Standard 202, functional test conventions) is drawn from working knowledge, not from the documents.
