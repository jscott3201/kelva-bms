---
paths:
  - "crates/kelva-runtime/**"
  - "crates/kelva-faults/**"
  - "ENGINE_PIN"
---

# kelva-runtime and kelva-faults: hosting the engine

Source: [`docs/design/runtime-host.md`](../../docs/design/runtime-host.md) (AIO-7),
[`fault-detection.md`](../../docs/design/fault-detection.md) (AIO-16),
[`sequence-deployment.md`](../../docs/design/sequence-deployment.md) (AIO-31), the memory and
snapshot budgets in [`performance-budget.md`](../../docs/design/performance-budget.md) (AIO-393),
the live reads, case snapshot and replay in [`graph-views.md`](../../docs/design/graph-views.md)
(AIO-258) and the engine facts recorded on them. If a rule here disagrees with a note or a
later decision, the note wins: tell the lead so this file is corrected.

## The engine and its pin

- The engine is a library. Its crates are git dependencies at exactly `ENGINE_PIN`, and
  `ENGINE_PIN` equals the library's engine pin, not the engine tip (AIO-75).
- Each pin advance is its own issue and re-runs the requalification pass. Engine content ids
  change across engine versions: never treat a stored id as permanent.
- Call the public facade (`oce-api`). Leverage crates sit outside the engine's 1.0 freeze; pin them
  as one set with the engine.

## Running programs

- One engine instance per deployment (active sequence, shadow sequence, fault rule); a few shared
  scan threads, each instance pinned to one; scan threads never block.
- States: Loading, Warming, Running, Holding, Parked, Retired. An instance is Warming until every
  required input has been good once.
- Periods from the closed set 1, 2, 5, 10, 15, 30 and 60 s; fault rules may also run at 150, 180
  and 300 s, and a rule runs only at the period its vectors were verified at.
- Each instance has its own engine time: zero at a cold load or fresh start, the snapshot's last
  frame time plus one period after a restore, counted in whole periods on the boot clock and never
  moved while it runs. A frame within a quarter period of its instant carries the planned time; a
  later one runs at its measured time and is not continuous, and the next one on time is continuous
  again (owner, 2026-12-20). The run of a fault rule that counts begins at that next frame on a
  fresh engine, never in the late one. Wall time is recorded beside engine time, never turned into
  it. A missed frame is skipped, never replayed; frame continuity is a host-supplied input.
- Journal every break reported to a tracker, with cause and time, and every fresh start and restore.
  Replay needs them, and they cannot be added later.
- Within one process, first report every known loss of time to the old engine's trackers, then seed
  a new input tracker only from the old engine's tracker for that input (`last_sighting()`, moved
  to the new engine's time, given with `sighted`); with `None`, no seed. Never seed from the
  point table. Report every accepted frame as accepted, a late one included, and make the next frame
  not continuous with `report(Break::Other)`, never by leaving out an `accept`. A refused frame gets
  no `accept`. Never copy a tracker. Names as in `oce-cadence` at engine `837b7a63`.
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
  an hour. Both counts survive a node restart and apply to shadows too. After a reboot the loader waits for a trusted clock as long as command authority does.
- A fault rule continues after a restart only from an orderly stop and within a period and a
  quarter. While it runs, a frame that is not continuous starts it fresh, at the first frame in
  which every input is current; so does the next frame on time after a late one, although it reads
  continuous. The two daily rules run every slot instead, and the close of a day that did not run
  from local midnight, or lost over an hour of readings, is hidden. A restore with no slot missed
  keeps the day under the four conditions in the note. The eight counter rules never continue.
  Admission refuses a rule without a restart class. A second panic within an hour parks.
- A fresh fault rule answers "not evaluated: restarted" for its warm-up span: the latest time at
  which a condition present from the start can reach the fault output, from the bound parameters.
  Carry it along each path as an arrival time, by the list of blocks in the note, and never as a
  plain sum: a sampler or a unit delay behind a delay waits for its own next instant. Round it up to
  a whole frame after each block. Clear also needs every ready output of the rule to be true. The
  rule's vectors check the span in tests; admission refuses nothing for a difference. It refuses a
  rule with a block on that path that has no such time (a hysteresis, a counter, a latch, a loop),
  unless the rule is on the note's named list of 13. An edge (`Edge`, `FallingEdge`, both
  `Change` classes) passes the arrival on when only stateless blocks stand between it and a
  `MovingAverage`, plus one frame when its arrival is 0; anything with state between them leaves
  no figure. So 124 rules have a figure (HW-0011 3900 s, VAV-0005 4500 s, VFD-0004 2100 s).
- Admission refuses `CalendarTime` and `CivilTime`, except in the eight counter rules. A time table,
  pulse, sample trigger, ramp or sine needs a named person's confirmation. A sequence that starts compressors
  or burners writes only after a person confirms the device's own minimum on and off times (AIO-257);
  the node works out from the site model which sequences these are.
- A sequence that moves a setpoint other equipment follows (the node works the list out from the
  site model) is promoted only with a closed-loop bench receipt for its exact revision and this
  engine version, unless the site or the deployment carries a recorded waiver (owner, 2026-12-20).
  An unclassed setpoint or equipment gets a named yes or no at promotion. A receipt from an earlier
  engine never parks or stops an active deployment; only the next promotion needs a new one. Whoever
  imports a receipt is recorded (a person, or an agent with its sponsor); it is read with a bounded
  size and refused with a typed error. The promoter sees who imported it; an agent never waives or
  acknowledges. A waiver records its kind of reason
  (the bench has no such equipment, or another reason).
- Snapshots: every instance at an orderly stop, to flash; sequences also to memory when a hold
  has lasted as long as the lease and, for the one that becomes active, at promotion and rollback;
  active sequences also to memory on a timer and to flash inside their share of the daily write budget.
  They are compressed and restore to exactly the engine's bytes.
- Memory budget: measure an instance's footprint per program revision and engine version; an engine
  pin advance re-measures before admission (engine #1286 grew the checked reservation for a `Line`
  without moving content ids). A load refused for memory is a refused deployment, never a frame failure.
- Run-time warnings are counted per instance and code; one that repeats every frame raises one
  condition while it lasts, never an event per frame.
- When wall time jumps forward and the boot clock did not see it, time may have been lost, as
  after a hypervisor pause: every frame tracker is told, the next frame is not continuous, and a last
  good value from before the loss ends. Engine time does not jump.
- Shedding order under load: shadows, then fault rules, never an active sequence; report what was
  shed.

## Supervision

- The scan threads are core children of the node's supervisor; the loader and the state writer
  are services, restarted in place, so slow flash never restarts the node
  ([`supervision-recovery.md`](../../docs/design/supervision-recovery.md), AIO-537). The runtime's
  watchdog reports each scan thread's progress to it; the supervisor alone talks to systemd.

## Fault rules and cases

- A fault rule never writes. Each frame answers fault, clear or not evaluated, with one reason from
  a closed ordered list, stored as intervals.
- A rule opens cases only after a trial (default 7 days silent, 1,000 evaluated frames), with a
  gate or a named waiver, made live by a named person.
- A gate is data (`fault-gates.json`, one entry per rule, keys defined in the file): tests on one
  bound point each (true, false, operating state in a set, above or below a value in a unit,
  known), with at most one of steady_for_s (restarts at a change of value) or held_for_s (restarts
  when the test turns false), counted in frame times, on the unit or the air handler serving it,
  optional with a fallback fact. No arithmetic between points. Answers count only once the gate has
  stayed open for the rule's warm-up span (the two add up); until then, or with a gate point not
  good, the answer is "not evaluated: gate unmet", never clear. A fan status counts as not good
  while AHU-0039 is in fault on that air handler. A suppressor in fault gives "suppressed" (the open case is
  marked, no escalation); one that cannot answer (two of its periods without an answer) gives
  "suppressor unavailable"; the span runs again after either, under the same reason. Admitted:
  tier first, or operating-state with a state point bound, gate_complete true, every output with a
  role; offered only where every required gate point and every suppressor is bound and live. The node computes no operating state
  itself.
- One case per rule and subject: the equipment, or the point for a rule that runs per point. Its
  evidence is frozen and replayable. Never key a case on a rule's diagnostic outputs. It closes on a
  passing re-test, or unverified with a person's reason, and nothing else closes it. A re-test cannot
  verify a fault the running revision does not cover.
- A library advance adds revisions. It never removes or stops an admitted revision or a running
  deployment.
- A replaced rule keeps running on a piece of equipment until its live successors there cover
  everything it watched, by the library's map, or a person records, with a reason, that a part is
  left unwatched. If the map does not say what a successor covers, assume that no single successor
  covers everything.
- If an engine advance marks a replaced rule changed, it goes to trial; if it cannot load, it stops.
  Either way it opens and extends no case until a person makes it live again, its open cases stay
  open and say why, and the coverage report shows what it watched as not watched.
- Cases of a replaced rule stay open by default. A person picks the ones to close, and enabling rules
  in bulk closes none.
- A library rule's card, vectors and mutants are stored with its revision. Read starting severity,
  timers and playbook from the card of the revision that ran.
- Grouping only by relations the library declares. Impact figures only from measurements, else
  the card's range, labelled.
- Rule logic, thresholds and vectors are library content: Kelva never edits them.
- A set started in trial in one step names its ready pairs and the model digest they were previewed
  on. It makes no rule live, records no gate or waiver and queues no replay. At most 500 pairs, in
  batches of 25 paced by their first reads; each pair is checked again in the transaction that
  creates its deployment, with its tuned values (from v0.10, AIO-950). A restart ends the set,
  nothing resumes, and every pair has a result in the set's one record. No agent starts one (AIO-949).
- A findings report is issued by a person from a preview whose digest still matches and whose cases
  have not changed state, is stored by digest and never changes (AIO-924). It prints no card range: a
  figure the node did not compute reads "no estimate" or "not known", never 0. A repair claimed but
  not proven is open, and an unverified close is never shown as fixed. It counts the cases not chosen;
  the issuer's words are labelled and apart. The logo is named by digest, never held in the report. A
  reader whose grant does not cover its whole place is refused, never shown a part.
- A file pack's fault rule choices start nothing and record no gate. A value tuned on another content
  id is marked so, and one whose unit changed is refused. Names, bindings, facts, waivers, labels,
  cases, trial results and gates or rules written on site never travel (AIO-951).

## Graph views (graph-views.md)

- Live logic values and the fault case snapshot are read with `Engine::watch` on the instance's own
  scan thread, after accept and any snapshot, never between verdict, execute and accept. Live reads
  are capped node-wide, keep only the newest set, end with their stream, and stop before any
  instance is shed.
- Replay builds a standalone engine on a worker thread, within `ReplayLimits`, through the shared
  input gate byte for byte; its outputs reach only the run's trace (no case, alarm, history,
  divergence recorder, point or claim).
