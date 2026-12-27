# Sequence deployment design note (FS-09, AIO-31)

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Status: accepted by the owner on 2026-12-19, with all seven owner decisions answered that day. Design only; nothing here was built or run. Amended on 2026-12-19 with the corrections of the cross-feature reviews; where this note and a later accepted note differed, the section “Amendments after the cross-feature reviews” lists the change and its source. On 2026-12-20 the owner added decision 8, closed-loop bench evidence for sequences that move a setpoint other equipment follows; see "Closed-loop bench evidence".

**Amended by [engineering-workflows.md](engineering-workflows.md) (AIO-1067, 2026-12-22).** Decided by the owner: from v0.10.1 one confirmation may promote a revision on many units, one unit at a time, stopping at the first trouble. Design-lead calls: the site model holds the values that differ per unit and a binding names them, and a site program carries its written sequence, answers to the checks on its drawing and kept comparisons beside its revision, all outside the program key.

## Summary

A Kelva site node treats every control sequence and every fault rule as a **program**: a CDL graph admitted as an immutable revision, bound to site points by a separate immutable binding, and run as a **deployment** that is either in shadow or active. Seven rules carry the design:

1. **Admitting is not activating.** A revision is verified and stored before anything runs. A deployment starts in shadow and reaches equipment only through a recorded promotion.
2. **The artefact is the CXF document, keyed by the SHA-256 of its source.** The engine’s content id is recorded beside it as an attribute. The compiled blob (OCEB) is not used on the node in version one. It is kept for later controller hardware.
3. **One revision serves many pieces of equipment.** Values that differ per unit are inputs fed from the site model. Tuning that changes a parameter makes a new revision.
4. **Binding is evidence, not a name match.** The engine’s binder decides each required input from the site model, and a refusal blocks the deployment until a person resolves it.
5. **Shadow is the warm-up, the test and the rollback store.** The instance that ran in shadow is the one promoted, with its timers and integrators already settled. The revision it replaced keeps running in shadow for a soak period.
6. **A deployed sequence never touches a driver.** It hands each frame’s outputs to command authority as leased claims. If the runtime stops renewing, command authority applies the point’s fail-safe.
7. **Continuous commissioning is shadow mode pointed at equipment someone else controls.** The specified sequence runs beside the field controller, and the node compares what it computes with what the equipment did.

The design needs no change to the engine’s facade. It needs content from the library that does not exist yet (deployable routines, confirmed point mappings), and it rests on seven owner decisions, listed at the end.

## What exists today

The engine and library already hold most of the machinery. What is missing is the host that connects it to a live site, and deployable content. Read at engine `a6f44d6f` (development, 0.13.0) and library `15707e3`, whose `ENGINE_PIN` is `2fc24871`.

| Need | What exists | Gap for Kelva |
| --- | --- | --- |
| Author a sequence | `oce-author`: typed model, text form, JSON wire form, validator, deterministic emitter to CXF | A place on the node to keep authored sources, and a UI |
| Identify it | Content id `oce:canon1:` over blocks, parameters, connections and boundary I/O | None. The id does not cover the engine version, so a revision records both |
| Get library content | `oce-registry`: lookup by `<id>@<content-id>`, digest checks, re-verification on the running engine. The library registry lists 137 verified fault rules and 2 reference routines | The node needs an offline import path. HTTPS fetch lives in the `oce` tool only |
| Verify | `oce-verify`: exact vectors, mutant score, receipts, tolerance mode, and the commissioning verifier for trended data | Running it on site history, and on a schedule |
| Simulate | `oce-replay`: bounded replay of recorded frames with a missing-sample policy and a bit-exact trace | A bridge from node history to frames |
| Bind to points | `oce-bind`: decides one site point per required input from a request, the CXF and an equipment index; returns a live plan tied to the engine’s frame slots | Generating the request from the site model. A path for inputs the binder refuses |
| Compare versions | `oce-diff`: structural diff that separates “same graph, different tuning” from a logic change | None |
| Run | `oce-api`: complete frames, slot execution, typed refusals, state snapshots, run seeds that share one validated graph across instances | Everything the engine calls host duty: cadence, input quality, fail-safe, persistence, actuation |
| Ship to a small target | OCEB blob for `no_std` targets, accepted only by the exact engine version that wrote it | Not needed on a Linux node |
| Deployable routines | None. Both Guideline 36 routines are `reference`, and the library’s deployment registry is empty by rule | Library work, and a decision on what Kelva accepts |

Three facts from the engine shape the design more than any other:

- **A parameter edit is a restart.** The engine rebuilds every block and clears all state when parameters change. There is no live tuning inside one run.
- **A stamp holds for one engine version.** A new engine build can change a content id with no edit to the graph, and it refuses blobs and state snapshots written by any other version.
- **The binder refuses on weak evidence.** Of 367 fault input uses in the library, 182 are confirmed and 185 are tentative. The 9 routine inputs have no confirmed mapping. A refused required input blocks a plan.

Owner decisions this note works inside: the host is built in the platform project on `oce-api`; the host owns fail-safe and field controllers keep their local loops; the host starts fresh and borrows three ideas from an earlier private prototype (input qualification, immutable program revisions, shadow mode); the site model is typed SQLite tables with a generated Brick graph; the platform works fully with AI off.

## The lifecycle

A program moves through seven steps. Each step leaves a stored record, and no step is skipped for a deployment that writes to equipment.

*Diagram: A program reaches equipment only through shadow and a recorded promotion (deployment lifecycle · 4 preparation steps, 4 running states)*

The top row produces stored records and runs nothing. The only way into Active is from Shadow, and the same instance moves back to Shadow on a rollback or after it is replaced.

### 1. Author or import

A program comes from one of two places. A **library bundle** is imported by exact id and content id, as a folder or archive, so an air-gapped site works the same as a connected one. A **site sequence** is written on the node in the engine’s authoring text form, through the workspace or the API. Both end as the same thing: the CXF that the engine’s emitter produces. For a site sequence the node has the authoring source as well. For a library program it has what the library hands out, which for a fault rule is the graph, the vectors and the card.

Event-triggered actions are a third front door to the same place. An engineer fills in a form (“when this condition holds for this long, write this value until that condition”), and the node generates a small authored sequence from it. It is then a program like any other, with a revision, a shadow period and a diff.

### 2. Admit

Admission turns bytes into an immutable **program revision**. The node:

1. Checks the bytes against the registry row: file set, lengths, digests.
2. Loads the CXF in a throwaway engine instance and recomputes the content id. It must equal the id requested.
3. For a library bundle, replays the bundle’s vectors and mutants on the node’s own engine. Every scenario passes, every mutant is caught, and there are no load warnings. For a fault rule the library hands out no mutants, so the node replays the vectors, and that the mutants are caught is proven by the library’s own gate at the same engine commit (AIO-282). Whether a sequence needs its mutants on the node is settled with admission (AIO-198).
4. Stores the revision under its program key, the SHA-256 of its CXF source, with the CXF, provenance, and the engine’s I/O inventory and semantic records. The content id is a row beside the revision, one for each engine version. A site sequence also has its authoring source and the receipt of its checks. A library program has its card and its vectors, so that it can be requalified, and its severity and timers read, after the library has moved on. The same CXF bytes under a second program are refused, and the error names the program that has them. Each new program revision has one journal entry. A library release that corrects a card and leaves the graph alone gives the same program key: the new card is one more row beside the revision, and a deployment or a case names the digest of the card it read.

A revision is never edited. A library advance adds revisions and never removes or stops an admitted revision or a running deployment; moving a deployment to a new revision is its own publish. A site sequence with no vectors is admitted with the evidence it has, and its evidence level says so (see “Evidence levels”).

### 3. Bind

Binding chooses, for one piece of equipment, a site point for every required input and a commandable point for every output. The node builds the binder’s request from the site model: the equipment, its parts, its points with their Brick classes, kinds, units and ranges. The binder returns one decision per input: determinate, ambiguous, incompatible, or insufficient evidence.

A person resolves what the binder could not. The result is stored as an immutable **binding revision** with a minted bn\_ id, holding the whole input map, each hand choice and who made it, the binder’s report and the per-input limits; the binder request digest is an attribute (AIO-17). An input may name a unit value as its source: the binding holds the name, never the number ([engineering-workflows.md](engineering-workflows.md), “Values for each unit”). Suspension and “needs rebinding” are runtime state on the deployment, never edits to the binding. While the node file holds the binding, each start compares what the file says, which from AIO-1029 on is what the rows of the head revision say, with the newest binding revision and saves a new one, with one journal entry, only when the content differs: the program revision, the equipment, a point or a setting of an input, a reason, or who approved or chose something. One type says who approved a pass or chose an input: a person, the node file by its digest, or, for a shadow run of its own draft, an agent, which approves no pass. For the comparison two node files are the same author, whatever their digests, and the node file and a person, or two persons, are different ones. So an edit of another part of the file makes no new binding, and the binding keeps the digest of the file that first said it. Going back to an earlier content makes a new revision, so the journal shows the return. The save comes after command authority has taken up the claims from before and right before the scan threads start. When the store does not take the program or the binding, the start is refused, so no frame runs without a name, and the parts that already run stop in order, which releases the claims (AIO-282; [supervision-recovery.md](supervision-recovery.md), “Loops that never reach the sweep”). A stored record that is damaged keeps no node down (design lead, 2026-12-24, AIO-282). When the newest binding cannot be read, nobody can say that the content is the same, so the start saves a new one, and its journal entry says why. When the program, its revision, or what this start reads beside it (the content id for its engine version, the card, the vectors) cannot be read, the node starts and the rule is parked with `program_unreadable`: nothing can be stored in its place, because the key is the same bytes. Rows of another engine version, or of a card that this start does not bring, are not read. A revision row that is gone altogether is no damage: the same bytes go in again under the same key. A new program is minted only when every program row can be read and none has its bundle, so that one bundle never becomes two programs; until then its rule is parked too. The damaged record stays as it is, is never given out, and an error in the log names it. Binding one program to forty similar units is one bulk action that produces forty binding revisions and one list of exceptions.

### 4. Verify against the site

Library vectors prove the logic does what its author said. They say nothing about this building. Two site checks are available before anything runs live:

- **Replay.** Run the bound program over recorded history for that equipment and read the trace: what it would have commanded, hour by hour. Only this run, over recorded inputs with nothing forced, is kept as site evidence. The trace of a run started on a canvas is not kept ([graph-views.md](graph-views.md), “Replay and sandbox forcing”), and a test or a comparison made from one is not site evidence.
- **Commissioning comparison.** Where the equipment already runs a sequence, compare the program’s computed outputs with the trended outputs, within a tolerance, and get a receipt.

Both are optional for a fault rule and expected for a sequence that will write.

### 5. Deploy in shadow

A **deployment** joins one program revision, one binding revision and a cadence. It starts in shadow. The runtime reads live inputs, runs the engine each tick, and sends each frame’s outputs to command authority as a dry run. Nothing reaches a driver. The node records what the program asked for and what command authority would have done with it.

For a fault rule, shadow means its verdicts are recorded and raise no alarm.

An agent may start a shadow run of a routine that it wrote, under a grant and with an end date (owner, 2026-12-24, AIO-157; [agent-tools.md](agent-tools.md), “Shadow runs of its own drafts”). A point that it named itself is marked, and the run counts toward a promotion only once a person has confirmed it. The confirmation is a record beside the binding revision and makes no new one. Promoting the run removes its end date in the same publish, so nothing retires a routine that has become active.

### 6. Promote to active

Promotion is a recorded act by a named person with the right to activate. It needs the evidence the site’s policy asks for, and every point the deployment writes needs its recorded on-site test write; a direct valve or damper output also needs the recorded physical effect of that test (decided 2026-12-19; AIO-185). A sequence that starts compressors or burners also needs a named person’s confirmation that the field device enforces its own minimum on and off times (decided by the owner, 2026-12-19; AIO-257): after a short outage the sequence’s own timers have stood still, so they cannot be relied on for that. The node works out from the site model which sequences these are (decided by the owner, 2026-12-19): one with an output bound to a point on equipment whose class is in a list that the vocabulary pack keeps as data, which covers chillers, heat pumps, direct expansion units, compressors, boilers, furnaces and burners. A person may add the marker and can never remove one that the node worked out. Where an output’s equipment has no class yet, the person who promotes must answer yes or no, recorded with their name. The confirmation is stored for the piece of equipment in the site model, with name and date, so it outlives program revisions, and the promotion check refuses a marked deployment without it. A sequence that moves a setpoint other equipment follows also needs a closed-loop bench receipt, unless the site has waived it (decided by the owner, 2026-12-20; see "Closed-loop bench evidence" below). The running shadow instance is the one promoted, so its timers, integrators and latches carry over. Command authority swaps the claim from the old revision to the new one in a single step.

Every unit value the program reads must be there, and confirmed or accepted by name by the person who promotes; the record keeps that, and the digest of the written sequence in force. Many units may be promoted from one confirmation, each with all of these checks and its own record ([engineering-workflows.md](engineering-workflows.md), “Where a program runs, and rolling it out”; owner, 2026-12-22).

The revision that was active drops to shadow and keeps running for a soak period. The same holds when the active program is another one, such as the program of a form that a site copy replaces ([graph-views.md](graph-views.md), “Forms first, blocks when needed”; AIO-913).

**The soak period** is a setting of the Runtime and sequences group, per deployment: 7 days by default, so that a working week and a weekend are seen, 1 to 90 days, longer being the safer direction (design lead, 2026-12-22, AIO-913).

- Its end is an instant, set at the promotion and stored with it. A restart neither ends nor extends it. When it passes while the node is off, the old revision retires at the next start. While the clock is not trusted the end does not come: the old revision keeps soaking and retires once the clock is trusted and past it.
- The retirement is part of what the promotion published, so it needs no publish of its own; it is journaled when it happens.
- After a restart the old revision comes back as any shadow does: from its snapshot where the gap allows, otherwise fresh. Until it has warmed up the rollback says “not warm yet”, and taking it waits for the warm-up like any promotion.
- One revision soaks at a time per deployment. Another promotion within the period retires the one soaking and starts a new period for the one just replaced. A rollback does the same with the two exchanged.
- A person may end it early, which gives up the warm rollback and says so.

### 7. Roll back or retire

During the soak period, rollback is the same swap in reverse, warm on both sides. After it, the old instance stops, and a return to the old revision is a fresh deployment that must warm up in shadow first and is promoted like any other. An assumed unit value, an unanswered check on the drawing and a failing kept test refuse a promotion, that later one included, and never the warm rollback inside the soak period ([engineering-workflows.md](engineering-workflows.md), “Where a program runs, and rolling it out”). A retired deployment releases its claims and keeps its records.

### Deployment states

| State | Engine runs | Outputs go to | Entered by |
| --- | --- | --- | --- |
| Draft | No | Nowhere | Creating a deployment from a revision and a binding |
| Shadow | Yes, on live inputs | Command authority as a dry run, and the record | Starting the deployment, or demotion after a promotion |
| Active | Yes, on live inputs | Command authority as leased claims | A recorded promotion |
| Held | No frame accepted | Nothing new. Leases lapse and command authority applies each point’s fail-safe | Input qualification fails or the engine refuses a frame. A refused write does not hold (see below) |
| Suspended | No | Nothing | Not a mode; see below |
| Retired | No | Nothing. Claims released | A person, or replacement after the soak period; for an agent run ([agent-tools.md](agent-tools.md)), its end date, that agent or whoever ends it on the Stop agents sheet |

The table mixes two fields, which the runtime host note keeps apart. The deployment mode (shadow, active, retired; a draft before its first start) is configured and changes only by publish; the retirement at the end of a soak period was published with the promotion that set it, and the end date of an agent run with its start. Taking such a run over, making it live or promoting it removes that date in the same publish. The instance state (loading, warming, running, holding, parked) is runtime, owned by the runtime host (AIO-7), and never published. Held above is the instance’s holding state: entered when input qualification fails or the engine refuses a frame, and cleared by itself when inputs recover. One refused or failed write is a recorded outcome, not a state change; repeated refusals park the instance (AIO-7); any other hold is a person’s or the host’s act. Suspended is not a mode: when a site model publish undercuts a binding, fault rules and shadows keep running flagged “needs rebinding”, and the publisher chooses hold or run for each active sequence (decided on AIO-9).

## What the node stores

These records are all in the node store, the one SQLite file the node’s crates share. A program revision and a binding revision are immutable once written.

| Record | Holds | Identity | Changes when |
| --- | --- | --- | --- |
| Program | A name, a kind (sequence or fault rule), the library bundle id if it has one | A minted `pg_` id. The bundle id is a second, unique name that only a library program has | Renamed or retired |
| Program revision | CXF bytes, I/O inventory, semantic records, provenance; for a site sequence its authoring source and receipts; for a library program its card and vectors | Program key: the SHA-256 of the CXF source | Never. A change is a new revision. Beside the row are two tables that only grow: one row for each engine version with its content id, and one row for each card and vector file that came with these bytes, by its digest (AIO-282) |
| Binding revision | Target equipment, the binder request and report, each input’s point, conversion and qualification limits, each output’s commandable point | A minted bn\_ id. The request digest is an attribute | Never. A change is a new binding revision. Beside the row is a table that only grows: each point that an agent named and a person confirmed, with name and date |
| Deployment | One program revision, one binding revision, cadence, mode, restart rule, the source class for its writes | Node-local id | Mode changes by publish; instance state is runtime; the pair it joins never changes |
| Layout record | Block positions, the viewport, named frames, notes and folds for one program revision; presentation only, bounded, each save journaled ([graph-views.md](graph-views.md), amended 2026-12-21) | Program and program key | Saved; never part of the program key, the content id or a site revision |
| Written sequence, answers to checks, kept comparisons | The words of a site program by clause, a person’s answer to each check on the drawing, and the figures of a comparison with another revision ([engineering-workflows.md](engineering-workflows.md), v0.10.1) | Program revision and a number | Appended; never part of the program key, the content id or a site revision |
| Roll out | One program revision, the units in order, who confirmed, and what came of each unit ([engineering-workflows.md](engineering-workflows.md), v0.10.1) | A minted `ru_` id | By the steps of its states only: running, waiting, stopped, finished, going back, closed. A start of the node stops one that is under way |
| Deployment record | Promotions, rollbacks and holds. State snapshots are kept by the runtime (AIO-196). No per-frame receipt: inputs are in history, outputs are published points, full frames are kept only on capture | Append-only | Appended |

### Tuning and per-unit values

The content id covers every bound parameter value. So a retune is a new revision, and the diff tool reports it as “graph equal, parameters differ”. That is the right behaviour for a class of equipment: a changed deadband is a changed program and should pass through shadow.

It is the wrong behaviour for values that differ on every unit, such as a box’s design airflow. Forty boxes would need forty revisions. The library already shows the way out: its Guideline 36 routines take engineering values as inputs, not parameters. Kelva adopts that as a rule:

- **A value that differs per unit is an input**, bound to a configuration value held on the equipment in the site model ([engineering-workflows.md](engineering-workflows.md), “Values for each unit”; AIO-1069, AIO-1077).
- **A value that is the same for every unit of the class is a parameter**, and changing it makes a new revision.

An operator adjusting a setpoint is neither. A setpoint is a point, written through command authority, and the sequence reads it as an input.

### Evidence levels

Every revision carries one level, shown wherever the revision is shown. The level is computed from stored records, never typed in.

| Level | Meaning | How it is earned |
| --- | --- | --- |
| Library verified | The exact content id has a library stamp, reproduced on this node’s engine. For a fault rule the node reproduces the vectors; that the mutants are caught rests on the library’s stamp at the same engine commit | Admission of a `verified` or `reference` bundle |
| Library derived | Same graph as a library-verified revision, different parameters | The diff says graph equal; the library’s vectors are re-run and their result is recorded, pass or fail |
| Site authored | No library ancestry | Admission alone. Vectors written on site raise confidence but not the level |

Site evidence is recorded separately per deployment: replay runs, commissioning receipts, shadow hours, shadow agreement and, for a sequence that moves a setpoint other equipment follows, its closed-loop bench receipt. The promotion policy reads both. A replay run with any forced input is never stored as evidence, and no policy, trial or report reads one; the promotion check has a test that offers it one and is refused (design lead, 2026-12-22, AIO-906). A site-written or agent-drafted fault rule is site authored and also needs its own vectors, at least one that must raise the fault and one that must stay clear, as well as the trial, before a person makes it live (decided 2026-12-19; AIO-178 and the fault detection note).

### Engine upgrades

A node update that changes the engine version invalidates every stamp, state snapshot and possibly every content id. The update therefore runs a requalification pass before the new binary takes over: each deployed revision is loaded, re-identified and re-verified on the new engine. A site sequence is re-emitted from its authoring source first; a library program is taken from its stored CXF, because the node has no source of it. The program key does not change; the new content id with its engine version is one more row beside the revision, the revision’s vectors are replayed, and deployments with recorded outputs replay the last 24 hours of history. Each deployment is marked same, changed or cannot load, and the new record links to the old one. Every instance then starts fresh, in the order active sequences, fault rules, shadows. A deployment marked same returns to its mode once warmed, with the named person’s update confirmation as the recorded act (decided 2026-12-19); changed goes to shadow; cannot load stays parked. The update waits at most one agent lease, 60 minutes, then trips the agent stop for the update and says so (AIO-64; built in AIO-223).

## How a deployment runs

Each deployment is one engine instance with its own state. Deployments of the same revision share one validated graph through the engine’s run seed, so forty boxes cost one load and forty sets of state. The runtime host note (AIO-7) owns threads, the frame clock and the fail-safe policy. This note fixes what one tick does and what it records.

### One tick

1. **Collect.** Take a consistent snapshot of the bound input points from the point database.
2. **Qualify.** Check every input against its plan. The result is a complete frame or a typed hold. There is no partial frame and no silent substitution.
3. **Execute.** Submit the frame through the binding’s live plan. The engine returns one completed frame or a typed refusal, and a refusal changes no state.
4. **Hand over.** Active: send each output to command authority as a leased claim. Shadow: send the same requests as a dry run.
5. **Record.** There is no per-frame receipt. Inputs are already in history; each output is a published point (AIO-194) whose id survives revisions of the same deployment, so its history is one series; command authority’s answers are in the ledger and the journal; a full frame, with its engine time and its UTC reading, is kept only on capture.

The engine is never run twice at one instant to retry a delivery. A failed write is a command authority outcome on a frame that already happened.

### Input qualification

This is the runtime host’s one input gate (AIO-7), and replay runs the same gate. Each input in a binding has a plan, and the runtime checks the sample against it before every frame:

| Check | Fails when | Set by |
| --- | --- | --- |
| Status | The point’s quality is not ok: bad, stale, down, disabled or never read | Driver |
| Device fault | The device reports a fault for the point | Device. A binding may pass it for one input, with a reason and an approver |
| Out of service | The device reports the point out of service, and the binding says that this holds. By default it passes with a mark | Binding |
| Age | The sample is older than the input’s limit | Binding, with a default per point kind |
| Range | The value is outside the point’s range, which the binding may narrow and never widen | Site model |
| Rate | The value moved faster than its limit since the last frame | Binding, optional |
| Skew | The oldest and newest samples in the frame are too far apart. Like rate, an optional binding policy for a routine that needs it | Deployment |
| Kind and unit | The point’s native type or unit no longer matches the binding | Binding, checked on every site model change |
| Finite | A Real is NaN or infinite | Always. The engine refuses it as well |

Each input also names what to do when it fails: hold the frame (the default), or use a stated fallback value recorded as a substitution with the frame. A point that is overridden or in alarm is not a failure. The sequence reads what is in control, and every flag is recorded with the frame.

Unit conversion happens here, outside the engine, from the point’s native unit to the unit the program declares. Absolute temperatures and temperature differences are separate conversions and never interchangeable.

### State, restarts and gaps

The runtime takes a state snapshot of an active sequence on a period, and of every deployment at an orderly stop. It keeps them in two tiers, in memory and in the node store, as the runtime host note sets out. After a node restart:

- If a snapshot exists, matches the revision and the gap is inside the deployment’s limit, restore it and continue one period after the snapshot’s last frame. The outage does not count as elapsed time: timers and averages stand still over it (decided by the owner, 2026-12-19).
- Otherwise it starts fresh and keeps its mode, as decided on AIO-7. Its instance is Warming, and an active deployment’s outputs are withheld only for its settling time, the one warm-up field, default none. Command authority’s start-up grace lasts until Warming ends.

The gap limit and settling time are per deployment, with defaults by program kind: 5 minutes for a sequence, and for a fault rule no missed reading. Each instance has its own engine time in seconds, which starts at zero and is counted in whole periods, because the engine’s dwell and pulse rules need a clock that does not drift. The runtime host note has the rules.

### Explaining an output

“Why is this output at this value” has two halves. Command authority answers which claim controls the point. The runtime answers why the sequence asked for its value: history and the output points give the inputs and outputs, a capture gives a full frame, and the stored revision gives the graph. The live logic view is that graph drawn read-only with current connector values from the engine’s inspection calls. It cannot edit, because a revision cannot be edited.

## Where a sequence writes: the boundary with command authority

Settled. The command authority note (AIO-15) accepted all nine points on 2026-12-19 and carries them under “Standing claims from sequences”; both notes are accepted, and where they differ the command authority note wins.

| # | This note owns | Command authority owns |
| --- | --- | --- |
| 1 | The runtime never calls a driver. It turns each accepted frame’s outputs into write requests carrying deployment, program revision, binding revision, frame time and sequence number | Accepting the request and returning one outcome per output: applied, shadowed, refused or failed |
| 2 | A sequence is a standing claimant. The runtime renews a short lease on every accepted frame and stops renewing when it holds | What the output does when a lease lapses: hold, default, or release to the field controller, per point |
| 3 | Each deployment names a source class: supervisory sequence, or demand | The per-site table that maps a source class to a slot of the priority array, editable live |
| 4 | Shadow sends the same requests flagged as a dry run and stores the answer | The dry run itself, with no effect on equipment |
| 5 | A binding may pair an output with a Boolean enable output. False means the sequence asks to release the point | Relinquishing the claim |
| 6 | Promotion and rollback name the old and new deployment | One atomic handover of the claim, with no relinquish gap |
| 7 | A refused or failed write is a recorded outcome and raises an event; repeated refusals park the instance (AIO-7). A contested point is reported as an outcome and does not hold the deployment | Value limits, rate limits and scope on sequence writes, enforced as for agents |
| 8 | Why the sequence asked for a value | Which claim is in control of the point |
| 9 | Fault rule outputs go to the fault and event services | Nothing. Fault rules never write |

Two consequences follow. **Safe state lives in one place.** A sequence does not carry its own fallback outputs; when it cannot run, its claims lapse and the point’s own policy applies. On a site node above field controllers, release is the usual policy, and the controller’s local loop takes over. **A sequence cannot outrank an operator** unless the site’s table says so, and the demand response note asks that the host refuse such a table.

### What the command authority draft adds

From the [command authority note](command-authority.md), as it stood on 2026-12-19:

- **The write request** names the writer (the deployment, with program and binding revision as attributes), the point, the level, a value with its unit or a release, a reason, a lease, and the frame time and sequence number.
- **Four outcomes:** applied, shadowed (with the level in control), refused (with a rule code and the allowed range), failed (with a device code, and rolled back).
- **S**even named levels: Emergency, Operator, Demand, Agent, Request, Sequence, Schedule (Request added on 2026-12-19). A deployment’s source class is Sequence or Demand.
- **Renewal is cheap.** A lease renewal is an in-memory update. A device write happens only when the value moves past the point’s deadband and minimum interval, so one frame a second across a few hundred deployments is acceptable.
- **One active deployment per point per level.** The check runs at promotion: the promotion names the deployment it replaces, and is refused with the holder's name when any other active deployment writes one of its points at the same level. A shadow may be started on points another deployment writes, since it holds no claim and does not count, so the old and the new program stand side by side through shadow and soak, and the claim moves between them in one step.
- **A start-up grace period** covers sequence leases after a node restart, until the instance’s Warming ends, bounded by the warming limit. With its first accepted frame the sequence speaks for each of its claims. One that the start found no trace of on the device is written only then, also with the same value (command authority, “What a start does with each claim”, AIO-1284).

Three of that note’s owner questions bear on this one. All three were decided on 2026-12-19:

| Their question | State | Effect here |
| --- | --- | --- |
| A point must be on an allow list and pass an on-site test write before a sequence may command it | Decided 2026-12-19: required, with the physical effect for direct outputs | Output binding gains a precondition, checked before promotion: the recorded test write, and for a direct output its recorded physical effect (AIO-185) |
| What a sequence does when its slot is empty or holds another writer’s value | Decided. It rewrites an empty slot, at most five times in a row, and after a start of the node only once the sequence has spoken. It never fights another writer’s value: the point is marked contested, an alarm is raised, and the sequence’s output stays in shadow for that point | The deployment sees an outcome for that point and stays active for its other points. It is not a hold |
| Direct commands to valves and dampers | Decided. A sequence may command one directly only where the controller has its own fallback or the point is flagged safe to hold. Setpoints, modes and requests are not limited | Output binding checks the flag. No effect on the reference site, where sequences write setpoints |

Also decided there: each level is mirrored to its own slot of the priority array; the shipped default table is Emergency 7, Operator 8, Demand 10, Agent 12, Request 13, Sequence 14, Schedule 15, confirmed per site before writes turn on; and the “stop automation” switch releases Demand, Request, Sequence and Schedule claims, which puts every active deployment’s outputs back to their own policy at once.

## The flow on the reference site

The reference site is the kind of building the owner described on 2026-12-19: a school or office on BACnet, with air handlers, VAV boxes and possibly a chilled water system, ideally with a building management system (BMS) already on site. No real building is part of the release plan. The deployment flow is sized for that site, in this order:

| Stage | What is deployed | Writes to equipment? | What it proves |
| --- | --- | --- | --- |
| 1 | Fault rules on the air handlers and VAV boxes. The library holds 40 air handler rules, 11 VAV rules and 10 chilled water rules | No | Import, admission, binding at scale (one rule, many boxes), input qualification, the frame clock |
| 2 | The two Guideline 36 reference routines in permanent shadow beside the VAV controllers | No | Sequence conformance: does each box follow its specified sequence |
| 3 | One supervisory sequence on one air handler, in shadow, then active: a supply air temperature or static pressure reset is the natural first | Yes, one or two setpoints | Promotion, leased claims, rollback, and living beside the BMS |
| 4 | The same sequence across the remaining air handlers, then a chilled water reset if the plant is there | Yes | Bulk deployment and per-unit inputs |

Three things about this site shape the design:

- **The field controllers keep control.** Every sequence in stage 3 and 4 writes a setpoint the controller already accepts, not an actuator. When a deployment is held, its claim lapses and the controller’s own value returns.
- **An existing BMS is a second supervisor.** It may already write the same setpoints at its own priority. Before a sequence is promoted, its shadow record shows every frame where the BMS, not the sequence, would have been in control. How the node’s slots sit beside the BMS’s is settled in the coexistence note (AIO-19): one automation owner per unit, a slot survey before the level table is confirmed, and the BMS’s override honoured.
- **VAV boxes are the scale case.** A school has tens to hundreds of them. They are why one revision must serve many units and why binding has a bulk action with an exception list.

Stage 1 depends on decision 2 below, because many fault rules have at least one input the binder will refuse. Stage 2 depends on the library giving the routines confirmed point classes, or on manual binding. Stages 3 and 4 depend on a sequence that does not exist in the library yet.

## Continuous commissioning

Continuous commissioning is four checks that keep running after a deployment goes live. None needs new engine work.

| Check | Question it answers | Mechanism |
| --- | --- | --- |
| Fault rules | Is the equipment misbehaving? | Library fault rules deployed as programs. A fault rule deployment is active when its verdicts raise events |
| Sequence conformance | Does equipment that someone else controls follow its specified sequence? | The specified sequence runs in permanent shadow beside the field controller. On a schedule, the commissioning verifier compares its computed outputs with the trended outputs over a rolling window and issues a receipt |
| Binding drift | Is the program still wired to the right points? | Every site model change is checked against the bindings in force, and one that it undercuts is marked for rebinding. Fault rules and shadow sequences run on, flagged; for each active sequence the publisher chooses between holding it and letting it run (owner, 2026-12-19; [site-model.md](site-model.md), “How a change reaches running control”) |
| Standing evidence | Is the stamp still true on this node? | Re-verification of library vectors after any engine change, and on demand |

Sequence conformance is the feature the map calls “a live verdict that equipment follows its specified sequence”. The verdict per output is pass, or the share of the window where the trended value left the tolerance band, with the times. It is batch over a rolling window, daily by default, not a streaming comparison. That uses the engine’s commissioning verifier as it stands.

A conformance verdict is evidence about a site. It never promotes, demotes or blocks a deployment by itself.

## What demand response gets from this

The demand response note (AIO-58) is blocked on this one. It can assume the following:

- A demand strategy is a program deployed like any other, with the source class “demand”.
- The site demand state (mode and level) reaches a strategy as ordinary bound inputs. The service that computes it writes those points.
- A strategy’s level per equipment group is an output written through command authority with a lease, so an event that ends releases the shed without a separate expiry mechanism. A node that stops hard does not: BACnet slots do not expire, so the shift stays until the boot sweep of the next start, or until a device-side fallback where the controller has one ([demand-response.md](demand-response.md), “When things stop”).
- A strategy can be replayed over a past peak day before it runs, and run in shadow through a real event before it is promoted.
- Fault rules can take the demand state as an input, so a deliberate shed does not raise a comfort fault.

What it cannot assume: content. No demand routine exists in the library, and the two reference routines cannot be bound today.

## With AI off and with AI on

Every step above works from the workspace and the API with no model involved. AI adds help at five points. It has authority at one, starting a shadow run of its own draft, which commands nothing.

| Step | AI off | AI on |
| --- | --- | --- |
| Author | A person writes the text form, or fills in the event action form | An agent drafts the text form from a description. The same validator and admission apply |
| Bind | A person resolves the inputs the binder refused | An agent proposes a point for each refused input with its reasons. A person confirms. In a shadow run of its own draft the agent may use the point before that, marked as named by it. An agent’s proposal is never binder evidence |
| Start shadow | A person publishes the deployment in shadow | Under a grant, an agent starts a shadow run of its own draft |
| Review shadow | A person reads the divergence report | An agent summarises where shadow and actual differ and what likely explains it |
| Promote | A named person promotes | An agent may prepare the promotion and its evidence. It may not promote |

## What this asks of the engine, library and drivers

| Repository | Ask | Why | Blocking for version one? |
| --- | --- | --- | --- |
| Engine | Confirm `oce-author`, `oce-bind`, `oce-registry`, `oce-verify`, `oce-replay` and `oce-diff` as a supported surface for a host pinned by commit. All are `publish = false` today | The node links six leverage crates beside `oce-api` | Yes, as a statement. No code |
| Engine | Extend the binder (`oce-bind`) to decide outputs. Today it decides required inputs only | The node needs the same evidence for where a command lands | No. Version one binds outputs by a person’s explicit choice, checked for kind and unit |
| Engine | Nothing for offline import. The registry verifier already takes the index and bundle files as bytes | Offline import on an air-gapped site works with the crate as it stands | No |
| Library | Confirm the 185 tentative fault input mappings, family by family | The binder refuses tentative mappings, so those rules need manual binding until then | No. Manual binding covers it, if allowed |
| Library | Give the two routines confirmed point classes for their 9 inputs | Neither routine can be bound by the binder today | Yes, for any routine deployment |
| Library | Decide how a routine that Kelva deploys is labelled. `reference` is the only routine status, and the deployment registry stays empty by rule | Kelva should not deploy something whose own label says it is not deployable | No. Decided 2026-12-19: the label stays, and qualification is recorded on the node |
| Library | Routine families for the open strategies: Trim and Respond, demand limit, zone setpoint adjustment | Demand response has no content to deploy | For AIO-58, not for this note |
| Drivers | A timestamp and a status on every sample | Input qualification | Yes. Belongs to the driver binding note (AIO-8) |

## Options rejected

| Option | Why not |
| --- | --- |
| The OCEB blob as the node’s deployment artefact | It is accepted only by the exact engine version that wrote it and carries no names, units or semantic records. The node has the full facade and loses nothing by loading CXF. The blob stays for `no_std` controller hardware |
| Live parameter tuning inside a running deployment | The engine restarts the run on any parameter edit, so “live” tuning would silently reset timers and integrators. A new revision warmed in shadow does the same job openly |
| Admission in a disposable child process, as an earlier private prototype did | The engine bounds memory and CPU at load, refuses with typed errors and has no unsafe code. A throwaway engine instance in the node process is enough for version one. Revisit if untrusted third-party bundles become common |
| A separate rule engine for event-triggered actions | Two execution models to verify, explain and audit. Generating a small CDL sequence keeps one |
| A streaming comparator for sequence conformance | New engine-side work for a verdict nobody needs second by second. A daily rolling window uses what exists |
| Sequences that carry their own safe-state outputs | Two places would then decide what a point does in trouble. Lease lapse and the point’s policy decide it once |
| Name-based automatic binding | The engine’s binder forbids inferring from labels, and a wrong binding on a writing sequence is a physical hazard |

## Owner decisions needed

Eight decisions, each answered by the owner as recommended: the first seven on 2026-12-19, recorded on AIO-31, and the eighth on 2026-12-20.

| # | Decision | Recommendation | Why it matters |
| --- | --- | --- | --- |
| 1 | What must be true before a sequence may command equipment | Decided 2026-12-19, as recommended. Three things: an evidence level the site accepts, a minimum shadow period with a divergence report, and promotion by a named person | It is the gate the whole lifecycle exists to enforce |
| 2 | Whether a person may bind an input by hand when the binder refuses | Decided 2026-12-19, as recommended. Yes, recorded as a manual binding with the person’s name, still checked for kind, unit and range. Bulk binding stays binder-only | Without it, about half the fault library and both routines cannot be deployed today |
| 3 | Whether tuning is a new revision or a live edit | Decided 2026-12-19, as recommended. A new revision warmed in shadow. Per-unit values are inputs. Operator setpoints are points | It departs from the habit in some BMS products, where a technician edits a running block |
| 4 | What happens automatically when an active sequence fails | Decided 2026-12-19, as recommended. Automatic hold and lease lapse, so points fall to their own policy. Rollback to the earlier revision is a person’s act in version one | Automatic rollback is a second writer taking over without a person |
| 5 | Whether an agent may promote a deployment to active | Decided 2026-12-19, as recommended. No in version one. An agent prepares and proposes; a person promotes. Agents keep their bounded direct writes | Promotion creates a standing writer, which is a different class of act from one bounded write |
| 6 | How Kelva labels a library routine it deploys | Decided 2026-12-19, as recommended. Deployment qualification is a record on the node, per deployment. The library keeps `reference`, and Kelva shows “reference routine, qualified on this site” | The library’s own rules say a routine is not deployable, and they should not be bent from outside |
| 7 | Whether a node update may proceed when a deployed revision fails requalification on the new engine | Decided 2026-12-19, as recommended. The update stops and lists what failed. A person may continue, and the failed deployments stay parked | Silent loss of a running sequence after an update is the failure to avoid |
| 8 | Whether a sequence that moves a setpoint other equipment follows needs closed-loop bench evidence before promotion | Decided 2026-12-20, as recommended. Yes by default: a closed-loop bench receipt for the exact revision, which a site may waive, with the waiver recorded | Shadow writes nothing, so it shows what a sequence asks for but not how the building answers. A reset can save energy by starving zones of air, and only a closed loop shows it |

## Follow-up issues this note creates

All eight are filed as of 2026-12-19. The four platform issues are AIO-61 to AIO-64. The four engine and library issues, in the order listed above, are OCE-1221 (which leverage crates a host may link), OCE-1222 (binder decisions for outputs), OCL-268 (confirm the tentative fault input mappings) and OCL-269 (confirmed point classes for the two reference routines). Those four are in public trackers, so they carry technical text only.

1. **Engine (OCE):** state the leverage crates a host may link, and the stability to expect before 1.0.
2. **Engine (OCE):** output decisions in the binder.
3. **Library (OCL):** confirm tentative fault input mappings, by family, in the order the first sites need them.
4. **Library (OCL):** confirmed point classes for the two routines’ inputs.
5. **Platform (AIO):** the binder request generator from the site model, as part of the semantic model note (AIO-9). Filed as AIO-61.
6. **Platform (AIO):** history to replay frames, as part of the histories note (AIO-55). Filed as AIO-62.
7. **Platform (AIO):** the event action form and its generated sequences. Filed as AIO-63.
8. **Platform (AIO):** the requalification pass, as part of node updates. Filed as AIO-64.

## Amendments after the cross-feature reviews

Made on 2026-12-19, in place in the text above, by owner decision (fold the review corrections into the accepted notes). Sources: the command and safety review (C, G), the data flow review (DF) and the loose ends doc. No owner decision of this note was changed. Where this note, the first of the set, differed from a later accepted note, the later note’s decided behaviour now stands here too.

1. The header no longer reads “first draft”; the boundary with command authority is settled, and command authority wins where the two differ (DF12, C10).
2. Program revisions are keyed by the program key, the SHA-256 of the CXF source; content id and engine version are attributes (DF1).
3. A binding revision is a minted bn\_ id holding the whole input map and each hand choice; the request digest is an attribute; suspension and “needs rebinding” are runtime state (DF2; AIO-203).
4. Deployment mode (configured) and instance state (runtime) are two fields; Suspended is not a mode, and the AIO-9 decision on undercut bindings applies (DF12).
5. One refused or failed write is a recorded outcome, repeated refusals park, and a hold is not the result of one write (C1).
6. One input gate, the runtime host’s, in live and in replay; quality “bad” replaces “fault”; the binding range narrows only; rate and skew are optional binding policy (DF6, DF7, DF9).
7. No per-frame receipt; outputs are published points whose id survives revisions; full frames only on capture (DF13; AIO-194, AIO-130).
8. A fresh start keeps the deployment’s mode, as decided on AIO-7; settling time is the one warm-up field, default none, and the start-up grace lasts until Warming ends (C8).
9. Requalification on engine update follows AIO-64: same, changed or cannot load; restart order active, fault rules, shadows; a same deployment returns to its mode on the named update confirmation, decided 2026-12-19 (G11, loose ends question 4); the update waits at most one agent lease, 60 minutes (G10; AIO-223).
10. The on-site test write is decided, and a direct output also needs its recorded physical effect (G7, decided; AIO-185).
11. The level list gains Request (13), and the question of which priority slot the BMS uses is answered by the coexistence note (C10; AIO-181, AIO-19).
12. Site-written fault rules need their own vectors as well as the trial (loose ends question 3, decided; AIO-178).
13. The records live in the node store, the one SQLite file (loose ends; AIO-180).

**Device flags at the input gate (2026-12-19, design lead).** The input table gained the device fault and out of service rows. The runtime host note has the rule.

**Engine time and restarts (2026-12-19, design lead and owner).** Each instance counts its own time from zero, and an outage is not elapsed time. The time anchor that survived a fresh start is withdrawn. Promotion of a sequence that starts compressors or burners needs the confirmation in step 6; the node works out which ones these are from the site model (owner). Optimal start uses a variant of the published block whose daily sample is triggered by an input, a once-a-day pulse from the schedule service, because engine time cannot tell it the time of day (design lead; AIO-198). The demand response note says when the pulse comes: at a quiet hour, not at midnight.

### Amendments after the engine team’s review

Made on 2026-12-19 from the engine lead’s review and three owner decisions taken that day.

- **Users build their own routines** (owner, on AIO-176): “We plan to let users build their own routines alongside agents as well using the blocks. The included G36 and library is a starting point.” A site-authored program built from engine blocks goes through this lifecycle like a library routine: evidence level, shadow run with divergence report, promotion by a named person. Agents may draft one, run it in shadow under a grant (owner, 2026-12-24), and only propose its promotion. Kelva’s rule that it adds no control content covers what the repository ships, not what a site builds.
- **Routines beyond Guideline 36** (owner, on AIO-58): the library admits them, each marked by its source on the card (a named public source such as Buildings OptimalStart, or authored in the library). They arrive once the library widens its routine contract (units, hysteresis, groups, non-G36 ids).
- **Pinning.** The engine pin is the library’s `ENGINE_PIN`, at that exact commit for `oce-api` and every leverage crate, never a tag or branch (AIO-75). Confirming a mapping family changes bundle digests but not content ids. Neither is the key: program revisions key on the program key, the SHA-256 of the CXF source.
- **Time to next occupied** stays positive while occupied (owner, on AIO-56), which an optimal start routine needs.

### Amendments after the Open Control status of 19 December

- **Library routines on a live building** (owner, 2026-12-19, card). The node may run a library `reference` routine on a real building. It runs in shadow first and writes only after this note’s promotion gate: the site’s shadow period, the divergence report, the accepted evidence level and promotion by a named person, recorded per deployment. The library keeps `reference`. Shadow results, from the bench and then the first site, go back to the library to define what “deployable” requires. This confirms decisions 1 and 6; it changes neither. Since 2026-12-23 no site is part of the release plan (AIO-1137): until a first real site runs shadow, the bench is the only source, and its results alone make no routine “deployable”.
- **The first library routines** are the Guideline 36 section 5.16 supply air temperature and duct static pressure resets (library #311, not started; supply air temperature first). They output setpoints only. The air handler controller keeps its own supply air temperature and fan speed loops, so these are setpoint claims, which decision 6 of the command authority note does not limit. Where terminal units publish no reset requests, the node counts them from zone data with the library’s per-zone request routine (#214), one instance per zone (AIO-216).

* **No promotion on a partial request count.** Both resets move toward warmer supply air and lower duct pressure when they see few requests, so uncounted zones are the ones starved. A reset whose request count is partial (a zone not counted: a unit type the request routine does not cover yet, or a missing cooling loop output) may run in shadow, but its results are labelled partial and are not evidence for promotion. Promotion is refused while the count is partial. A zone that drops out at run time marks the count incomplete, and the routine’s own rule for an incomplete count applies (library #311). Agreed with the library side, 18:05 UTC.
* **Operating mode.** The air handler’s operating mode comes from library #315 (zone group modes and the air handler’s mode, waiting on #211). Until then the node supplies it from its schedule. Modes are stored by name, never by number: the Modelica source has seven codes and the library settled on six.

### Closed-loop bench evidence (owner, 2026-12-20)

Shadow writes nothing, so it cannot show how the building answers a moved setpoint. An earlier prototype by the owner showed the risk. A duct static pressure reset that counted requests only from damper position trimmed to its floor, and zone airflow fell to 55 % of setpoint while no zone asked for more. It saved a third of the energy by under-ventilating, and only a closed-loop run on a simulated building showed it. Another sequence passed every test and never acted on the building, because an override it was given stayed latched. Decision 8 closes that gap.

- **Which sequences.** A sequence with an output bound to a setpoint that other equipment's loops follow: a supply air temperature, duct static pressure, chilled or hot water supply temperature or loop differential pressure setpoint on an air handler or a central plant. Resets and trim and respond are the usual cases. The node works the list out from the site model, as for the compressor marker: the setpoint classes are data in the vocabulary pack. A person may add the marker and can never remove one the node worked out. Where an output's setpoint or its equipment has no class yet, the person who promotes must answer yes or no, recorded with their name, as for the compressor marker.
- **The receipt.** A run of the exact program revision (its content id, so one set of parameters) on the bench's fidelity plant, writing its outputs to the plant. Each run is compared with the plant's own baseline control over the same window. The default windows are three simulated days, one each in cool, mild and warm weather, because a reset's effect can change with the season. Per window the receipt holds energy, thermal discomfort, CO2 discomfort, the share of time each zone's airflow sat below 90 % of its setpoint, and, for each override and branch, how often it acted. It also records the engine version, the plant model's source hash and the bench binding. Like every stamp, it holds for one engine version. A receipt from an earlier engine never parks or stops a deployment that is already active: a deployment that requalifies as the same returns to its mode, as decided on 2026-12-19, and the promotion view shows its receipt as one from an earlier engine. The next promotion of that deployment, or of a new revision, needs a receipt for the engine it runs on.
- **Reading it.** The promotion check refuses a marked deployment without a receipt for its revision. The person who promotes sees the receipt, and must acknowledge by name any window where thermal or CO2 discomfort rose against baseline, or where some logic never acted. A comparison whose windows do not match the baseline's is refused, never shown.
- **The waiver.** A site setting, on by default. A named person with the right to change site policy may turn it off for the site or waive it for one deployment, with a reason. The reason is one of two kinds, so they can be told apart later: the bench has no such equipment (a plant the bench does not model, such as several chillers, or a point the bench model does not have, so no receipt can be made at all), or another reason given in words. Promotions made under a waiver say so, with the kind of reason, on the deployment record and in the promotion view.
- **Where it runs.** The fidelity plant is bench tooling (AIO-221). The receipt's format, its import and the waiver are AIO-500, which the promotion check (AIO-257) waits for; the command that runs a program on the plant and writes a receipt comes with the fidelity host (AIO-501), not part of the node. The receipt is a file the node imports. Whoever imports it is recorded with it: a person, or an agent together with its sponsor. The node reads it with a bounded size and refuses a malformed or oversized file with a typed error. It checks the content id against the revision and the engine version against its own; it cannot check that the run took place. What a named person stands behind is the promotion, where they see who imported the receipt, and any waiver or acknowledgement. An agent may neither waive the requirement nor acknowledge a flagged window. The bench is a generic five-zone building, so the receipt is evidence about the program, not about the site. Shadow, the divergence report and the site's other evidence still apply.

## Sources and what was not checked

Read for this note, on 2026-12-19:

- Engine at `a6f44d6f`: [host responsibilities](https://github.com/jscott3201/open-control-engine/blob/development/docs/host-responsibilities.md), [compiled-schedule blob](https://github.com/jscott3201/open-control-engine/blob/development/docs/compiled-schedule-blob.md), [state continuation](https://github.com/jscott3201/open-control-engine/blob/development/docs/state-compatibility.md), [status and roadmap](https://github.com/jscott3201/open-control-engine/blob/development/docs/status-and-roadmap.md), the design notes for [Brick binding](https://github.com/jscott3201/open-control-engine/blob/development/docs/design/brick-binding.md), [the registry index](https://github.com/jscott3201/open-control-engine/blob/development/docs/design/registry-index.md), [structural diff](https://github.com/jscott3201/open-control-engine/blob/development/docs/design/diff.md), [commissioning](https://github.com/jscott3201/open-control-engine/blob/development/docs/design/commissioning.md) and [replay](https://github.com/jscott3201/open-control-engine/blob/development/docs/design/replay.md) (the last two in part), and the READMEs of the leverage crates.
- Library at `15707e3`: [the bundle contract](https://github.com/jscott3201/open-control-library/blob/development/SCHEMA.md) (identity, the verified bar, binding evidence), [the handoff boundaries](https://github.com/jscott3201/open-control-library/blob/development/Handoff.md), and `registry.json`.
- Project documents: the platform outline, the findings on an earlier private prototype, and the demand response deep dive.

Not checked:

- No code was run. Run seeds across many instances, snapshot size and restore time, and replay speed over a year of history are read from documents, not measured.
- The code of the earlier private prototype was not read. Its three ideas come from a document about it.
- The engine’s inspection calls for the live logic view are named in its documents and were not exercised.
- The split of fault rules into “every input confirmed” and “at least one tentative” was not counted per rule. The 182 and 185 are counts of input uses.
- The boundary is agreed between two drafts, not with the owner. Three of the command authority note’s open owner questions can still change it.
- The count of deployments a node can run at a one second cadence is an assumption of a few hundred, not a measurement.
