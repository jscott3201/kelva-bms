---
paths:
  - "crates/kelva-runtime/**"
  - "crates/kelva-faults/**"
  - "ENGINE_PIN"
---

# kelva-runtime and kelva-faults: hosting the engine

Source: [`runtime-host.md`](../../docs/design/runtime-host.md) (AIO-7),
[`fault-detection.md`](../../docs/design/fault-detection.md) (AIO-16),
[`sequence-deployment.md`](../../docs/design/sequence-deployment.md) (AIO-31), the memory and
snapshot budgets in [`performance-budget.md`](../../docs/design/performance-budget.md) (AIO-393) and
the engine facts recorded on them. Where a rule here disagrees with a note, the note wins: tell the lead.

A rule here binds code that exists or that the next releases add. For a later release, read the note
that the table at the end names before you build a part of it.

## The engine and its pin

- The engine is a library. Its crates are git dependencies at exactly `ENGINE_PIN`, and
  `ENGINE_PIN` equals the library's engine pin, not the engine tip (AIO-75).
- Each pin advance is its own issue and re-runs the requalification pass. Engine content ids
  change with the engine version: a stored one is never permanent.
- Call the public facade (`oce-api`). Pin the leverage crates with the engine.

## Running programs

- One engine instance per deployment (active or shadow sequence, fault rule), pinned to one of a few
  scan threads, which never block.
- States: Loading, Warming, Running, Holding, Parked, Retired. An instance is Warming until every
  required input has been good once since the instance started; a substitute does not count, and a rebuild after a panic
  keeps it.
- Periods from the closed set 1, 2, 5, 10, 15, 30 and 60 s; fault rules may also run at 150, 180
  and 300 s, and a rule runs only at the period its vectors were verified at.
- Each instance has its own engine time: zero at a cold load or fresh start, the snapshot's last
  frame time plus one period after a restore, counted in whole periods on the boot clock and never
  moved while it runs. A frame within a quarter period of its instant carries the planned time; a
  later one runs at its measured time and is not continuous, and the next one on time is continuous
  again (owner, 2026-12-20). The run of a fault rule that counts begins at that next frame on a
  fresh engine, never in the late one. Wall time stands beside engine time, never
  turned into it. A missed frame is skipped, never replayed; frame continuity is a host-supplied input.
- Journal each reported break once, with cause and time, each fresh start and restore.
  A fault rule's first event after a start says which.
- An input whose limit (stale-after or a shorter `max_age`) is above the period, at this frame or the last
  accepted one, has a gap check; from AIO-1145 on the point table's silences decide it. After lost
  time or a lapse each input concerned holds the frame until a new one. Order: `panicked`, `clock_step`, `input_gap`.
- A sighting of an input carries its reading's arrival, or the time of the first frame that reads it
  when that is earlier. A new run takes nothing from the old trackers: its first frame's reading is the
  first sighting. Only one that arrived after the last report of lost time, or a lapse of its point,
  counts. Report a step that only a tracker found to the node, once a start;
  park a rule at its 2nd in 1 h.
- Report every accepted frame as accepted, a late one included, and make the next frame not continuous
  with `report(Break::Other)`, never by leaving out an `accept`. A refused frame gets no `accept`.
  Never copy a tracker.
- The input gate checks quality, age, the device's fault flag, unit and range. The fault flag holds
  the input by default; only a binding that names a reason and an approver passes it, for a sequence
  too. An unknown flag passes and is journaled at first sight. Out of service passes with a mark
  unless the binding holds it; overridden and in alarm pass and are recorded. No flag changes a
  point's quality. Bad input holds by default; last good or a fallback only on a sequence, where the
  binding names it and a person approved it. A fault rule input takes hold only. The host never
  invents a value or a safe output; the one exception is the placeholder that the card of the two
  daily rules defines for a masked slot.
- A polled input that feeds a fault rule's delay needs a poll period of at most a third of the
  shortest delay behind it and a stale-after shorter than that delay, or the binding is refused.
- Outputs go per accepted frame to command authority, the divergence recorder or the fault service.
  A frame is never re-run to retry delivery. The runtime never calls a driver.
- A sequence that misses frames for less time than its command lease, confirmed lost time included,
  skips them in place and takes one longer step. From the end of the lease, or at once after a restart
  or a panic, it is an outage: inside its limit (5 min by default) the sequence continues with its
  timers stood still, else it starts fresh with an event. Over 10 min of paused time in an hour parks it
  (paused time runs from the end of the lease to a release that restores; a hold past the limit, a
  restart, a suspend or a panic does not count), and so does the third fresh start after a hold within
  an hour. Both counts survive a node restart and apply to shadows too. After a reboot the loader waits for a trusted clock.
  A clock that now reads earlier than at the last accepted frame gives an unknown gap: start fresh.
  A confirmed loss adds to a boot clock gap, never to a UTC gap.
- A restored state leaves out an instant less than 3/4 period after its last accepted frame; the gap
  runs to the next. A fault rule continues only from an orderly stop, within 1.25 periods and the silence its inputs had left.
  While it runs, a frame that is not continuous starts it fresh, at the first frame in which every
  input is current; so does the next frame on time after a late one, although it is continuous.
  The two daily rules run every slot instead, and the close of a day that did not run
  from local midnight, or lost over an hour of readings, is hidden. A restore with no slot missed
  keeps the day under the four conditions in the note. The eight counter rules never continue.
  Admission refuses a rule without a restart class. A second panic within an hour parks
  (boot clock, from the first, in memory). Everything that works for one instance is inside its panic
  boundary, its gate included. A fresh engine is made on the scan thread, from the seed, in a frame that
  is not continuous, a late one too, and again in the next on time; the loader does the first and the one
  after a panic, and never takes an order again that hung it: that program's waiting and later orders park
  (AIO-663), and so does a running instance of it in the frame that needs a fresh engine, after a panic too
  (AIO-756).
- A fresh fault rule answers "not evaluated: restarted" for its warm-up span: the latest time at
  which a condition present from the start can reach the fault output, from the bound parameters.
  Carry it along each path as an arrival time, by the list of blocks in the note, and never as a
  plain sum: a sampler or a unit delay behind a delay waits for its own next instant. Round it up to
  a whole frame after each block. Clear also needs every ready output true. The
  rule's vectors check the span in tests; admission refuses nothing for a difference. It refuses a
  rule with a block on that path that has no such time (a hysteresis, a counter, a latch, a loop),
  unless the rule is on the note's named list. An edge (`Edge`, `FallingEdge`, both
  `Change` classes) passes the arrival on when only stateless blocks stand between it and a
  `MovingAverage`, plus one frame when its arrival is 0; anything with state between them leaves
  no figure. HW-0011 (3900 s), VAV-0005 (4500 s) and VFD-0004 (2100 s) have one.
- Admission refuses `CalendarTime` and `CivilTime`, except in the eight counter rules. A time table,
  pulse, sample trigger, ramp or sine needs a named person's confirmation. A sequence that starts compressors
  or burners writes only after a person confirms the device's own minimum on and off times (AIO-257);
  the node works out from the site model which sequences these are.
- Snapshots: every instance whose run would go on, at an orderly stop, to flash; sequences also to memory when a hold
  has lasted as long as the lease and, for one that becomes active, at promotion and rollback;
  active ones also to memory on a timer and to flash inside their share of the daily write budget.
  They restore to the engine's exact bytes. A fault rule's serves only the next start.
- Memory budget: measure an instance's footprint per program revision and engine version; a pin
  advance re-measures before admission. A load refused for memory refuses the deployment, not a frame.
- Run-time warnings count per instance and code; a repeated one raises one condition while it lasts.
- When wall time jumps forward and the boot clock did not see it, time may have been lost, as
  after a hypervisor pause: each tracker is told, the next frame is not continuous, and a last
  good value from before the loss ends. Engine time does not jump.
- Shedding (v0.5.1): a rule that overloads by itself, shadows, fault rules, never an active
  sequence; by processor time over five minutes.

## Supervision

- The scan threads are core children of the node's supervisor; the loader and the state writer
  are services, restarted in place, so slow flash never restarts the node
  ([`supervision-recovery.md`](../../docs/design/supervision-recovery.md), AIO-537). The runtime's
  watchdog reports each scan thread's progress to it; the supervisor alone talks to systemd.

## Fault rules

- A fault rule never writes. Each frame answers fault, clear or not evaluated, with one reason from
  a closed ordered list, stored as intervals.
- A library advance adds revisions. It never removes or stops an admitted revision or a running
  deployment.
- A library rule's card and vectors are stored beside its revision, each file by its digest; the node gets
  no mutants and no authoring source. A case names its card by digest: read starting severity, timers and
  playbook from that card.
- Rule logic, thresholds and vectors are library content: Kelva never edits them.

## Later releases, in their notes

| Release | What | Note |
| --- | --- | --- |
| v0.5.1 Faults | Trials, gates, suppressors and making a rule live; a set started in trial | [`fault-detection.md`](../../docs/design/fault-detection.md) |
| v0.5.1 Faults | Cases: one per rule and subject, their evidence, re-test and close; replaced rules | [`fault-detection.md`](../../docs/design/fault-detection.md) |
| v0.7 Diagnose | Live logic values and the case snapshot | [`graph-views.md`](../../docs/design/graph-views.md), [`runtime-host.md`](../../docs/design/runtime-host.md) |
| v0.8.1 Operate | The findings report | [`fault-detection.md`](../../docs/design/fault-detection.md) |
| v0.10 Sequences | Replay: `kelva-runtime` owns the run and defines the frame source as a port; first thing shed | [`graph-views.md`](../../docs/design/graph-views.md), [`runtime-host.md`](../../docs/design/runtime-host.md) |
| v0.10 Sequences | A unit value as an input: bound by name, constant within a site revision, never missing; a missing one stops that deployment's start only | [`engineering-workflows.md`](../../docs/design/engineering-workflows.md) |
| v0.10 Sequences | Promotion: the closed-loop receipt, the waiver and who sees them; tuned values | [`sequence-deployment.md`](../../docs/design/sequence-deployment.md), [`fault-detection.md`](../../docs/design/fault-detection.md) |
| v0.10.1 Engineer | Replay on the canvas, comparing two revisions, checks on a drawing, test attempts, kept tests; the roll out: its states, the proving time, what trouble is, a start of the node stops it, going back goes on past a failure, a unit that a person stopped by hand is left alone | [`engineering-workflows.md`](../../docs/design/engineering-workflows.md) |
| v0.17 Integrate | Fault rule choices in a file pack | [`fault-detection.md`](../../docs/design/fault-detection.md), [`engineering-commissioning.md`](../../docs/design/engineering-commissioning.md) |
