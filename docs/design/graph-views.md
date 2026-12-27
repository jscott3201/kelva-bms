# Design note: graph views across the workspace

Status: accepted by the owner on 2026-12-21, with all five questions answered as recommended. Design
only; nothing here is built. Build issues AIO-877 to AIO-885; AIO-258 is now their parent.

Facts were checked at the pins this repository builds against: engine 2fc24871 (`ENGINE_PIN`) and
library 37b6f1f4, with `@xyflow/react` 13.1.0. They still hold at engine 6fbb6616, the 0.13.0 release.

**Amended by [`engineering-workflows.md`](engineering-workflows.md) (AIO-1067, owner, 2026-12-22).** The
editor, the text view and diff, replay, and forms as blocks move from v0.10 to a release of their own,
v0.10.1 Engineer. The work around the canvas is settled there: the written sequence beside the blocks,
checks on a drawing, two revisions compared, a stretch of replay kept as a test, patterns, and the
printed sheet.

## Summary

The workspace has one graph component, `GraphCanvas`, built on React Flow (`@xyflow/react`, MIT)
with dagre layout, and every graph in the workspace is drawn with it. It has four modes: edit, live,
diff and replay. One rule holds across them: **only a program is ever edited on a canvas**. Every
other graph is generated from records the node already keeps and is read-only. No canvas writes to
equipment.

The component borrows what makes graphical logic editors in building controls engineering tools and
the editors of flow-based programming tools fast to work in. Those are live values on the
sheet, linking by dragging points from a search, a status line under each block, adding a block at
the cursor, and a diff before deploy. It leaves out what makes those tools hard to trust: wires that
carry any type, code hidden inside a block, results that depend on execution order, and drawn state
nobody can review.

This note extends the sequence editor in
[engineering-commissioning.md](engineering-commissioning.md), "Sequences: the editor, shadow and
promotion", and the networks map in [troubleshooting-toolbox.md](troubleshooting-toolbox.md), "Where
it surfaces". Everything those sections settle still holds.

## What this builds on

| Settled | Where |
| --- | --- |
| A drawn block editor for sequences in the first release, with the engine's text form beside it as a second view of one draft | engineering-commissioning.md (owner, 2026-12-19) |
| Each canvas edit is an operation the node applies to the engine's typed model, checked by one validator in Rust | engineering-commissioning.md, "How the canvas edits a program" |
| Block positions live in a layout record outside the content id | Same |
| No composite blocks, since the engine's sequence is flat; no notes, colours or drawing stored in the program | Same, "What stays out" |
| The networks map is drawn only from evidence, with unknown links shown as unknown | troubleshooting-toolbox.md |
| Operator graphics are generated pages; a drawn graphics editor waits until after the first release | operator-workspace.md |
| Nothing writes to equipment except through the command path | `AGENTS.md`, standing rule 5 |

## The four modes

| Mode | What it shows | Writes |
| --- | --- | --- |
| Edit | A program draft: palette, wiring, parameters in the property sheet, findings on blocks | Edit operations on the draft only; nothing that runs changes until admission |
| Live | A deployed program or fault rule: the value on every output, with its unit where one is known, the quality of each bound input, and a status line per block from the frame's status | None |
| Diff | Two revisions of a program: added, removed and retuned blocks and changed wires marked. Positions are not in a revision, so a move is never a change | None |
| Replay | A program or draft run over a window of history and scrubbed by time; an input may be forced inside that run | None to equipment: a forced value lives only in the replay run |

## Rules every canvas keeps

These match the workspace's page templates, so a canvas reads like the rest of the workspace.

- **Quiet when normal.** Blocks and wires use the theme's `--flow-*` tokens. Only an abnormal
  state takes `--warn`, `--danger` or a priority token. A Boolean wire that is true is drawn
  thicker and a false one dashed, as in `workspace-theme/reference/flow.jsx`.
- **Never colour alone.** Status is a word plus an icon. Connector types differ by shape as well as
  colour: Real round, Integer square, Boolean diamond.
- **One property sheet.** Selecting a block, a wire or a point opens a property sheet on the right
  of the canvas. Each parameter is marked default, inherited, set here or locked.
- **A list twin for every graph.** A program's twin is its text form; every generated graph's twin
  is a table. The twin holds every fact the drawing holds. It is the keyboard and screen reader
  path, and it is what a phone shows first.
- **Detail by zoom.** Zoomed out, a block shows its name and status. Zoomed in, it also shows its
  connectors, values and parameters. The size to design for is the largest library graph, 83 blocks
  at the library pin (`RTU-0001`).
- **Origin on every block.** A badge says where the class comes from: CDL, or the engine's own
  set of blocks beyond CDL ("Engine set"). That is not the engine's extension block, which is backed
  by an FMU and refused at load. Until the engine serves an origin field (0.15.0) every block shows
  CDL. The palette is built only
  from the engine catalog at the node's pin, never from a list kept in `web/`.
- **Writes go elsewhere.** No canvas forces, overrides or commands a live point. A person who wants
  to write follows a link to the command dialog, which goes through command authority.

## The views

| View | Mode | Built from | Where it lives | Issue, milestone |
| --- | --- | --- | --- | --- |
| Read-only canvas (the base of every view) | All | A graph and an optional layout | Shared component | AIO-877, v0.7 Diagnose |
| Live logic, and the fault case "Why" tab | Live | The deployment's topology and the engine's `watch`; for a case, the snapshot recorded on it | The "why" panel's Logic tab (fault rules from v0.7 Diagnose, sequences from v0.10), the case page | AIO-878, AIO-879, v0.7 Diagnose |
| Networks map | Read-only | Driver evidence | Engineering › Drivers, network page | AIO-311, v0.7 Diagnose |
| Point lineage: who reads, who writes | Read-only | Bindings, consumers, claim ledger, priority array | The "why" panel's Lineage tab | AIO-880, v0.8.1 Operate |
| Sequence editor | Edit | Program draft and layout record | Engineering › Sequences | AIO-881, v0.10.1 Engineer |
| Text view, findings, vectors and diff | Edit, Diff | Program revisions | Engineering › Sequences | AIO-882, v0.10.1 Engineer |
| Replay, sandbox forcing, shadow values on wires | Replay | History through `oce-replay` | Engineering › Sequences, the case page | AIO-883, v0.10.1 Engineer |
| Forms as blocks | Live | Programs the share-a-value and event action forms generate | The form's result page | AIO-884, v0.10.1 Engineer |
| Equipment relations, alarm routes, site automation map | Read-only | Site model, alarm routes, writers by equipment | Model, Administration | AIO-885, after the first release |

The read-only half ships first, at v0.7 Diagnose, and the editor follows (owner, 2026-12-21, question 1),
at v0.10.1 Engineer (owner, 2026-12-22; first planned for v0.10). Fault rules are live from v0.5.1
Faults and the networks map needs the component at v0.7 Diagnose anyway, so the canvas is proven on real
graphs before anyone edits on it.

### Live mode

Live mode shows the value on every output handle, and the quality of each bound input on its wire,
with a stale or substituted input marked. A unit is shown where the class vocabulary or the I/O
inventory gives one: at the pin `Topology` carries no units and `IoInventory` covers only the
boundary, so many internal outputs show the value alone until engine 0.15.0 (below). The engine has no quality of its own, so an internal
output carries the frame's status instead: each block's status line says held input, refused frame,
warm-up or an engine warning. A person can pin a wire to a watch panel under the canvas. History
holds points, not internal connectors, so a pinned wire's trend runs from the moment it was pinned
and is kept by the page only; a bound input or a published output links to its point's history.

The engine's `Engine::watch` reads any block's output connector by path and registers nothing on the
tick path, so live values need no engine change. How the node reads them:

- **On the scan thread, after accept.** Only an instance's own scan thread touches its engine
  (`runtime-host.md`). The read runs there after the frame is accepted and any snapshot is taken,
  never between verdict, execute and accept, at the frame rate or once a second, whichever is
  slower. The values go on a bounded queue that keeps only the newest set, so a slow reader never
  delays a frame.
- **Only while someone looks.** It reads only while a canvas is subscribed. A subscription ends
  when its stream closes, when the stream misses its heartbeats, and after a lifetime limit of an
  hour, which the page renews while it is open.
- **Capped and shed first.** A node-wide cap limits how many instances are read live at once ("Limits"
  below).
  Live reads sit with graph builds in the overload group of API reads in `supervision-recovery.md`, and a
  scan thread over its budget stops them before it sheds any instance.

### The fault case "Why" tab

A fault rule is a block graph with typed inputs bound to site points. The "Why" tab draws the rule
as it stood in the frame that opened the case. The values come from a record, never from a live read:

1. **The runtime takes the snapshot while one is wanted.** Each fault rule instance carries a "snapshot
   wanted" mark, set at its start. While it is set, in every accepted frame whose fault output is true,
   the instance's scan thread reads every output connector with `watch` after accept and attaches the
   values to the outputs it hands to the fault service. It keeps none itself. The mark lives in memory,
   so every start of the instance sets it again, a node restart included.
2. **The fault service picks the frame.** The frame that counts is the first one the service answers
   Fault for in an episode, not the one where the output rose: the output can be true while a gate is
   unmet or the rule has just restarted, and the answer is then "not evaluated" (`fault-detection.md`,
   "Three answers per frame"). The service drops the values of every other frame, stores that frame's
   snapshot in the case evidence beside the inputs and declared outputs, and clears the mark. It sets
   the mark again when the episode ends. A dropout in an episode therefore never makes a second
   snapshot, and one episode never has two (AIO-909). Whether an episode has its snapshot is read from
   the case record, never from the mark: when an instance starts while its episode is still open and
   that episode has one, the service drops what the first frames carry and clears the mark again. An
   episode whose first Fault answer came without values, because the node restarted or the mark had not
   reached the scan thread again yet, takes the next Fault answer that has them, and the snapshot says
   how long after the first answer it was taken.
3. **It is bounded.** One snapshot per episode, at most 64 KiB each; the largest library rule
   (83 blocks) needs a few kilobytes. A case keeps at most 16: the opening episode's and the 15 most
   recent. A later episode that joins the case adds its own, and the oldest but the first is removed.
   That limit is a stated retention rule, and the removal is an entry of the case's log that names the
   episode (`data-and-service-patterns.md`, rule 2; AIO-910).
4. **It draws its own program.** The tab draws the graph of the program key recorded on the case,
   not the rule's current revision.
5. **Older cases show none.** A case opened before the snapshot existed (AIO-878) shows the rule's
   graph without values and the words "no snapshot recorded", never values read now.

The tab marks in `--danger` the path that drove the fault output true, found by walking back from
it. At a true logic block:

- And puts every input on the path; Or puts each true input on it;
- Nand puts each false input on it; Nor puts every input on it (all are false);
- Xor puts both inputs on it; Not puts its input on it.

At a stateful block (TrueDelay, FalseDelay, Latch, TrueFalseHold, Timer) the walk marks the block
with what it did, such as "held true for its delay" or "latched", and continues to its input, which
is marked. Most library rules end in one: at the library pin 115 of 137 rules drive the fault output
straight from such a block. The walk stops at a comparison, which is marked with its inputs, and at
any other block. Every other wire stays quiet.

One frame shows which conditions held when the case opened, not how the rule got there. Most
library rules hold a condition for a delay or count it before they answer, and the frame shows only
that the delay ran out. For that, the case keeps its input samples from before the onset, and replay
(v0.10.1) adds a scrub bar over the case window.

### Point lineage

The lineage tab draws one graph per point (owner, 2026-12-21, question 2):

- **Left:** where the value comes from (device, object and property, driver, network).
- **Right:** everything that reads it (programs and fault rules through their bindings, histories,
  alarm rules, derived points).
- **Above:** every writer in slot order (command levels, outside writers by slot), with the one in
  control marked.

When the point trace has a verdict, it marks the broken link. The tab reads only records the node
already keeps, never a device when it opens. It shows only what the person's rights let them read,
and any entry opens its own page.

### Edit mode additions

The editor gets the gestures that make those editors fast. Each one is a single edit operation sent to
the node:

- adding a block at the cursor, searchable by CDL name and by what it does;
- dropping a block on a wire to splice it in, and detaching a block;
- pasting blocks together with their internal wires;
- connecting one output to many inputs at once;
- dragging points from search onto the canvas edge: onto the left edge a point declares a boundary
  input, onto the right edge an output, named for the point. The gesture also proposes a draft
  binding of that connector to the point. The draft goes through the same checks as any binding
  draft (for an output: the allow list, a current checkout record and the fallback) and has no
  effect before admission and promotion; binding revisions stay immutable.

Every drag has a single-pointer alternative: pick the block, wire or point, then click its target.

The layout record also holds named frames, notes and a fold that draws a frame as one box (owner,
2026-12-21, question 3). All of these sit outside the program key and the content id. Saving them
makes no new revision and starts no new shadow period, and a fold is only a view, never a composite.

The layout record is a node-store record beside the program (`sequence-deployment.md`, "What
the node stores"): positions by block name, the viewport, frames, notes and folds, kept per program
revision. It is presentation, outside site revisions. Its kind is therefore operated record with two
stated exceptions: the bundle carries it and the site directory does not, and only the last save is
kept (AIO-910). The layout number covers it with the rest of the store. A new
revision copies the layout of the one it came from by block name; a block with no position is laid
out automatically. It is bounded: at most 1,000 positions, 64 frames and 64 notes; each frame name
and note is `FieldText`, at most 256 bytes. Each save is a journal entry, and it needs the Edit
layout right below.

### Replay and sandbox forcing

An engineer picks a window of history, and the node runs the draft or deployed program over it
through `oce-replay`. The canvas then scrubs through time with values on every wire, and
substitutions are marked. Inside that run an input may be forced to try a case history never had
(owner, 2026-12-21, question 4). In shadow, each output wire shows the program's value beside the
field value it would replace, with the divergence share over the window.

A replay run is sealed off from the running site:

- **Its own engine.** The run builds a standalone engine from the program revision. Its outputs feed
  only the run's trace: it reaches no point, claim or device, opens no case, raises no alarm, writes
  no history and feeds no divergence recorder.
- **Off the hot paths.** It runs on a worker thread outside the async runtime and the scan threads,
  within `ReplayLimits` (`max_frames`, `max_trace_bytes`), and is refused with a typed error before
  it starts when the window would pass them.
- **Frames from history.** A deployed program takes its binding revision. A draft with no binding
  takes the draft binding the engineer picks or proposes; an input with no history in the window is
  refused before the run starts.
- **The same input gate.** Every frame, a forced one too, passes the shared input gate byte for
  byte, so a forced input is a sample of quality ok marked forced in the run's trace.
- **Never evidence.** A canvas run's trace lives in memory for the caller that asked for it and is then
  dropped: no record, no journal entry but the start and the end of the job. A person may keep two things
  made from a run, never the trace itself: a test, and from an unforced run the figures of a comparison
  (`engineering-workflows.md`, “Keeping a replay as a test” and “Comparing behaviour”). Neither is evidence.
  Site evidence
  comes only from the unforced replay of `sequence-deployment.md` (“Evidence levels”), so a forced run can
  never reach the promotion policy or a rule's trial (AIO-906).
- **One at a time, and never in a queue.** A canvas run is a job (`agent-tools.md`, “Long work is a
  job”) and holds the node's one canvas slot from its start until its trace is dropped, so at most one
  such trace is in memory. A second caller, or one that comes while a run for site evidence is being
  computed, is refused with `replay_busy`, which says since when, and whose run it is if the caller may
  read its subject. Its owner frees it by closing the run; a person with Run replay may cancel it, which
  on a finished run drops the trace and frees the slot at once. A run for site evidence has no canvas
  slot: it waits as a queued job while another run is being computed, and its trace goes to its record.
- **Kept while somebody reads it.** The run is computed as a whole and the scrub reads the finished
  trace. Setting, changing or lifting a forced input computes the window again in the same slot and
  replaces the trace. The trace is dropped when the caller closes the run, when their sign-in or grant
  ends, or 15 minutes after the last read of it, an open page that nobody scrubs included. That replaces
  the 24 hours other job results are kept. A caller that lost its connection finds the run again by its
  job id within that time, and a caller with no page, such as the `kelva` tool or an agent, reads and
  closes it by the same id and the same rule.
- **Paused only by the node.** Under overload a run being computed is paused and new ones are refused
  (`supervision-recovery.md`). A paused run keeps its slot and its job says so; its deadline goes on,
  and a run that reaches it ends as failed with `deadline`. There is no pause for a person.
- **A comparison is one run.** Two revisions over the same frames take the one slot, share the trace limit
  and count each frame once for each revision (`engineering-workflows.md`, “Comparing behaviour”).
- **A restart ends it.** The run and its trace are gone, nothing resumes it, and the next start closes
  its job as failed with `node_restarted`.

The fallback once considered, the node stepping frames itself and calling `watch`, is dropped:
replay must use the input gate exactly, so AIO-883 waits for the engine (below).

### Forms first, blocks when needed

The share-a-value form (AIO-296) and the event action form (AIO-63) generate programs. Each form's
result page has "Open as blocks", which shows the generated graph in live mode. It also has "Copy to
site program", which makes an editable site program that records what it was derived from (owner,
2026-12-21, question 5). The copy goes through admission, shadow and promotion like any site
program, and the form's own program runs until the copy replaces it. Promoting the copy replaces the
form's program as a new revision replaces an old one (`sequence-deployment.md`, "Promote to active"):
the claim moves in one step, the form's program drops to shadow for the soak period as the warm
rollback, and it retires after that. A shadow holds no claim, so two programs never write one output
(AIO-913). From the promotion on the form's page shows "replaced by" with a link and offers no edits;
a rollback gives them back. "Open as blocks" and the copy both use the
authoring text the form emitted, the same text admission checked. The share-a-value form itself has no design
note yet; AIO-296 owes one, and this note settles only these two actions on its result page.

## Limits

Each is a row of the settings register (`settings-and-rights.md`): a box setting of the Supervision
and resources group, or a fixed floor that the register shows and no one changes (AIO-912). The
figures are starting values for the bench to confirm.

| Limit | Kind | Default | Bounds | Safer direction |
| --- | --- | --- | --- | --- |
| Instances read live at once | Box setting | 32 | 0 to 128 | Lower |
| Frames in one replay run | Box setting | 100,000 | 1,000 to 600,000, a little over a year at one a minute | Lower |
| Trace of one replay run | Box setting | 64 MiB | 1 to 256 MiB | Lower |
| Replay runs computed at once; canvas runs whose trace is held | Fixed floor | 1; 1 | | |
| Life of a canvas run's trace after its last read | Fixed floor | 15 minutes | | |
| Life of a live subscription before it is renewed | Fixed floor | 1 hour | | |
| Snapshot of one episode; snapshots in one case | Fixed floor | 64 KiB; 16 | | |
| Layout record: positions, frames, notes, each name or note | Fixed floor | 1,000; 64; 64; 256 bytes | | |

## Rights

New rights in the register of `settings-and-rights.md`:

| Right | Allows | Held by role | Agent may hold |
| --- | --- | --- | --- |
| Read logic | Live internal values, case snapshots and lineage, beside Read | Viewer and up | Under a grant |
| Run replay | Replay a program or draft over a window of history | Engineer and up | Under a grant, inside its budgets |
| Force in replay | Force inputs inside a replay run | Engineer and up | Under a grant, inside its budgets; nothing it forces leaves the run |
| Edit layout | Save positions, frames, notes and folds | Engineer and up | Under a grant, as a label change |

## What stays out

| Left out | Why |
| --- | --- |
| Forcing or overriding a live point from a canvas | Every write goes through command authority |
| A code or script block | Kelva adds no control content and no blocks; logic stays reviewable and inside the content id |
| A conversion or scaling set on a wire | A conversion is a block, so the validator and the content id see it |
| Composite blocks and sub-sequences | The engine's sequence is flat. A composite will open in place, by drilling down, once the engine offers composites |
| Showing an execution order | The engine runs synchronous dataflow, so the order never changes a result |
| Editing networks, equipment relations or alarm routes on a graph | Those keep their forms and drafts; their graphs are generated |
| Live co-editing and presence | Drafts are split by work package |
| A canvas editor on a phone | Read-only on a phone; a tablet gets the full editor |

## What this asks of the engine

- **Internal values in replay (needed by AIO-883).** `oce-replay`'s trace records boundary outputs
  and, on request, inputs, and the engine cannot be reached between `advance` calls. The engine
  agreed (2026-12-21) to add internal output connector columns to the trace on request in 0.15.0,
  with boundary outputs bit-identical with or without them. AIO-883 waits for a library pin at
  that engine version. A smaller option, a borrow of the engine between `advance` calls, could come
  in 0.14.0 if it is asked for.
- **Catalog facts for the palette.** Some exist at the pin: the category from the class path, a
  one-line purpose from `oce_api::class_metadata()`, and each connector's name, rank and kind from
  `oce_api::class_ports()`. A connector's unit, quantity and description are in the leverage crate
  `oce-vocab` (`class_vocab`, `ConnectorVocab`), not yet a Kelva dependency, and many are empty.
  Most classes carry no unit of their own, because the effective unit is set per instance after
  load. Fixed class units, an origin field, and these facts served beside oce-author's class list
  come in engine 0.15.0. Until then the palette shows the origin only as CDL, and units where the
  vocabulary has them.
- **The pin advance.** Taking engine 0.15.0 is its own issue, as AIO-283 is for 0.13.0; AIO-883
  is blocked by it.

Nothing is asked of the library, the ontology or the protocol stacks.

## For the build

- React Flow and dagre are MIT today, and the gate's web part checks no npm licences. AIO-877 adds
  that check before it adds the packages.
- React Flow loads only on a page that draws a graph, so the phone and the v0.5 page budget do not
  carry it.
