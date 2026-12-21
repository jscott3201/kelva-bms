# Design note: graph views across the workspace

Status: accepted by the owner on 2026-12-21, with all five questions answered as recommended. Design
only; nothing here is built. Build issues AIO-877 to AIO-885; AIO-258 is now their parent.

Facts were checked at the pins this repository builds against: engine 2fc24871 (`ENGINE_PIN`) and
library 37b6f1f4, with `@xyflow/react` 13.1.0. They still hold at engine 6fbb6616, the 0.13.0 release.

## Summary

The workspace has one graph component, `GraphCanvas`, built on React Flow (`@xyflow/react`, MIT)
with dagre layout, and every graph in the workspace is drawn with it. It has four modes: edit, live,
diff and replay. One rule holds across them: **only a program is ever edited on a canvas**. Every
other graph is generated from records the node already keeps and is read-only. No canvas writes to
equipment.

The component borrows what makes the logic sheets of a building management system (BMS)
engineering tool and the editors of flow-based programming tools fast to work in. Those are live values on the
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
| Live | A deployed program or fault rule, with value, unit and quality on every output and a status line per block | None |
| Diff | Two revisions of a program: added, removed and retuned blocks marked, moved-only blocks unmarked | None |
| Replay | A program or draft run over a window of history and scrubbed by time; an input may be forced inside that run | None to equipment: a forced value lives only in the replay run |

## Rules every canvas keeps

These match the workspace's page templates, so a canvas reads like the rest of the workspace.

- **Quiet when normal.** Blocks and wires use the theme's `--flow-*` tokens. Only an abnormal
  state takes `--warn`, `--danger` or a priority token. A Boolean wire that is true is drawn
  thicker and a false one dashed, as in `workspace-theme/reference/flow.jsx`.
- **Never colour alone.** Status is a word plus an icon. Connector types differ by shape as well as
  colour: Real round, Integer square, Boolean diamond.
- **One property sheet.** Selecting a block, a wire or a point opens the right-hand property sheet
  that the Drivers workbench also uses. Each parameter is marked default, inherited, set here or
  locked.
- **A list twin for every graph.** A program's twin is its text form; every generated graph's twin
  is a table. The twin holds every fact the drawing holds. It is the keyboard and screen reader
  path, and it is what a phone shows first.
- **Detail by zoom.** Zoomed out, a block shows its name and status. Zoomed in, it also shows its
  connectors, values and parameters. The size to design for is the largest library graph, 83 blocks
  at the library pin (`RTU-0001`).
- **Origin on every block.** A badge says where the class comes from: CDL, an engine extension, a
  library composite, a site composite or a module. The palette is built only from the engine
  catalog at the node's pin, never from a list kept in `web/`.
- **Writes go elsewhere.** No canvas forces, overrides or commands a live point. A person who wants
  to write follows a link to the command dialog, which goes through command authority.

## The views

| View | Mode | Built from | Where it lives | Issue, milestone |
| --- | --- | --- | --- | --- |
| Read-only canvas (the base of every view) | All | A graph and an optional layout | Shared component | AIO-877, v0.7 Commission |
| Live logic, and the fault case "Why" tab | Live | The deployment's topology and the engine's `watch` | Equipment page Logic tab, the "why" panel's logic tab, the case page | AIO-878, AIO-879, v0.7 Commission |
| Networks map | Read-only | Driver evidence | Engineering › Drivers, network page | AIO-311, v0.7 Commission |
| Point lineage: who reads, who writes | Read-only | Bindings, consumers, claim ledger, priority array | The "why" panel's Lineage tab | AIO-880, v0.8 Operate |
| Sequence editor | Edit | Program draft and layout record | Engineering › Sequences | AIO-881, v0.10 Sequences |
| Text view, findings, vectors and diff | Edit, Diff | Program revisions | Engineering › Sequences | AIO-882, v0.10 Sequences |
| Replay, sandbox forcing, shadow values on wires | Replay | History through `oce-replay` | Engineering › Sequences, the case page | AIO-883, v0.10 Sequences |
| Forms as blocks | Live | Programs the share-a-value and event action forms generate | The form's result page | AIO-884, v0.10 Sequences |
| Equipment relations, alarm routes, site automation map | Read-only | Site model, alarm routes, writers by equipment | Model, Administration | AIO-885, after the first release |

The read-only half ships first, at v0.7, and the editor follows at v0.10 (owner, 2026-12-21,
question 1). Fault rules are live from v0.5 Watch and the networks map needs the component at v0.7
anyway, so the canvas is proven on real graphs before anyone edits on it.

### Live mode

Live mode puts value, unit and quality on every output handle and marks a stale or substituted input
on its wire. Each block carries a status line (held input, refused frame, warm-up or an engine
warning). A person can pin a wire to a watch panel under the canvas to see its trend from history.
The engine's `Engine::watch` reads any block's output connector by path and registers nothing on the
tick path, so live values need no engine change. The node samples them between frames, at the frame
rate or once a second, whichever is slower. It reads only while a canvas is subscribed and stops
when the stream closes.

### The fault case "Why" tab

A fault rule is a block graph with typed inputs bound to site points. When a case opens, the fault
service records the value of every output connector of the rule instance, taken from the frame that
opened the case. The case page's "Why" tab draws the rule from that snapshot. The path that drove
the fault output true is drawn in `--danger` and every other wire stays quiet, so a technician sees
which input crossed which threshold in the rule's own logic. At v0.7 the tab shows the opening frame
only. Replay (v0.10) adds a scrub bar over the case window.

### Point lineage

The lineage tab draws one graph per point (owner, 2026-12-21, question 2):

- **Left:** where the value comes from (device, object and property, driver, network).
- **Right:** everything that reads it (programs and fault rules through their bindings, histories,
  alarm rules, derived points).
- **Above:** every writer in slot order (command levels, outside writers by slot), with the one in
  control marked.

When the point trace has a verdict, it marks the broken link. The tab shows only what the person's
rights let them read, and any entry opens its own page.

### Edit mode additions

The editor gets the gestures that make those logic sheets fast. Each one is a single edit operation sent to
the node:

- adding a block at the cursor, searchable by CDL name and by what it does;
- dropping a block on a wire to splice it in, and detaching a block;
- pasting blocks together with their internal wires;
- connecting one output to many inputs at once;
- dragging points from search onto the canvas edge to bind them: onto the left edge they become
  boundary inputs, onto the right edge outputs.

The layout record also holds named frames, notes and a fold that draws a frame as one box (owner,
2026-12-21, question 3). All of these sit outside the content id. Saving them makes no new revision
and starts no new shadow period, and a fold is only a view, never a composite.

### Replay and sandbox forcing

An engineer picks a window of history, and the node runs the draft or deployed program over it
through `oce-replay`. The canvas then scrubs through time with values on every wire, and
substitutions are marked. Inside that run an input may be forced to try a case history never had
(owner, 2026-12-21, question 4). The forced value is recorded in the run and never reaches a point,
a claim or a device. In shadow, each output wire shows the program's value beside the field value
it would replace, with the divergence share over the window.

### Forms first, blocks when needed

The share-a-value form (AIO-296) and the event action form (AIO-63) generate programs. Each form's
result page has "Open as blocks", which shows the generated graph in live mode. It also has "Copy to
site program", which makes an editable site program that records what it was derived from (owner,
2026-12-21, question 5). The copy goes through admission, shadow and promotion like any site
program, and the form's own program runs until the copy replaces it.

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
  in 0.14.0 if it is asked for. Without either, the node would step frames itself through `oce-api`
  and call `watch`, which means repeating replay's missing-sample policy.
- **Catalog facts for the palette.** Most already exist: the category from the class path, a
  one-line purpose from `oce_api::class_metadata()`, and connectors and parameters with their types
  from `oce_api::class_ports()`. Most classes carry no unit of their own, because the effective
  unit is set per instance after load. Fixed class units, an origin field, and these facts served
  beside oce-author's class list come in engine 0.15.0. Until then the palette shows the origin
  only as CDL.

Nothing is asked of the library, the ontology or the protocol stacks.
