---
paths:
  - "crates/kelva-alarms/**"
  - "crates/kelva-energy/**"
  - "crates/kelva-history/**"
  - "crates/kelva-schedules/**"
---

# kelva-alarms, kelva-energy, kelva-history, kelva-schedules: site services

Source: [`alarms-events.md`](../../docs/design/alarms-events.md) (AIO-10),
[`alarm-handling.md`](../../docs/design/alarm-handling.md) (AIO-438),
[`histories.md`](../../docs/design/histories.md) (AIO-55),
[`schedules-calendars.md`](../../docs/design/schedules-calendars.md) (AIO-56),
[`performance-budget.md`](../../docs/design/performance-budget.md) (AIO-393) and the owner decisions
recorded on them. If a rule here disagrees with a note or a later decision, the note wins: tell the
lead so this file is corrected.

A rule here binds code that exists, or code that the next releases add. The detail of a later release
waits in its note, in the table at the end: read that note before you build a part of it. The design
lead moves the rules in when the release opens.

Every service is a supervised child ([`supervision-recovery.md`](../../docs/design/supervision-recovery.md),
AIO-537): it declares its child specification, marks its heartbeat, restarts as a fresh start
(stored state, live conditions unknown, nothing raised), holds no claim without an end, writes the store only through prepared changes (never a closure
inside the transaction), and ships
tests that make it panic, stall and hold the store lock while the core keeps renewing leases.

## Alarms

- One alarm record per subject and condition, with occurrences. Condition, acknowledgement and
  presentation (shown, shelved, suppressed, out of service) are separate facts.
- Point alarms use the closed set of five algorithms in the node: out of range, deviation, state,
  command mismatch, no data.
- Controller alarms are polled; notifications are only a hint. Acknowledging on a controller is off
  by default. A controller's recipient lists change only by the alarm recipient entry device action
  (v0.7 Diagnose): the node's own entry, one list element at a time, never the whole list.
- Alarms never command equipment. Agents may not acknowledge or shelve alarms.
- Shelving needs a reason and an end time (default 8 hours, ceiling 7 days).
- Delivery (email, webhooks, work items) goes through a durable per-destination outbox.
- Every way an occurrence ends has its own named cause; a rule edit or a suppression never counts
  as a return to normal. An occurrence closes when it is normal and acknowledged, needs no
  acknowledgement, or is superseded by a new occurrence.
- Acknowledging makes a person the owner of the occurrence; ownership moves only by an act (pass
  to, take over, the shift handover).
- Acknowledging an alarm means seen; it never moves its fault case. "Acknowledge and take" is two
  separate acts (owner, 2026-12-20). Every act that would end an active Critical occurrence needs the
  Shelve Critical right (owner, 2026-12-20): an edit, a delete or a revert of the rule, a publish that
  would orphan it, and a dismissal, snooze or hand close of the case that posted it.
- Only a complete event-information sweep ends a mirrored occurrence; a partial or fallback sweep
  marks the device's mirrored alarms unknown.
- `alarm.cleared` carries the end cause; only returned to normal and mirrored normal are a recovery.
- The node journal is in `kelva-base`: the alarm service writes alarm entries and reads the rest by
  sequence number, with no copies.

## Histories

- Every enabled point is recorded by default; inputs of deployed programs with zero dead-band.
  A newly accepted or changed class switches a point's default policy and starts a new epoch; a
  policy set by hand is kept. Device log backfill reads the Trend Log named on the point's BACnet
  row (`device-onboarding.md`).
- Nothing is interpolated in storage. Gaps are written down (status marks, heartbeat, node start
  and overflow marks).
- A SQLite hot store, then daily sealed Parquet files with a digest manifest. The hot store
  is one compressed record per batch in the history SQLite file, never one row a sample; every
  commit is synced, every 10 s on the edge and industrial PC classes, 2 s on a server (AIO-1041).
  Reads of the days not yet sealed come from a compressed copy in memory, which a sample joins only
  after its batch is stored; while the copy is rebuilt, or for a span past its limit, they decode the
  batches. Batches are deleted only after the sealed file and its directory are synced and its row is in
  `segment`. A sealed file with no row is kept and reported, never deleted, and no file takes a name
  that exists. The history share of the
  edge write budget is 400 MB a day, seal and rollups included.
- No edits or deletes: corrections are mark-invalid annotations. At the disk reserve, recording
  stops and an alarm is raised; nothing is deleted to make room.
- Backfill and file import fill gaps only.

## Schedules

- A schedule is a state, evaluated by a pure function of revision, calendars, site zone and instant,
  giving value, layer and next change. No one-shot actions, no replay of missed transitions.
- The model follows the BACnet Schedule object; calendars are dates only.
- A node schedule writes through command authority at the Schedule level, on change only. Field
  schedule drift is reported, never fought.
- When a schedule cannot be evaluated (evaluator failed, clock untrusted), command authority holds its claims up
  to 60 minutes, then releases. The evaluator has a thread of its own.
- Delivery follows command authority's priority arrays, device or virtual: release, outside values,
  pacing and no-relinquish-default rules come from there. A slot a field schedule writes is never
  written by the node, and a node schedule on its points is a second schedule.
- Time has three shapes: state schedule (never replayed), window (start and end, idle, running,
  expired; a window that ends a claim keeps command authority's boot clock), job (catches up once, marked late, writes only through command authority).
- An exception's 1 to 16 is its exception priority; the Schedule level's slot in the priority array is
  a different thing. Never call either one a bare "priority".

## Later releases, in their notes

| Release | What | Note |
| --- | --- | --- |
| v0.7.1 and v0.9 | Suppression and its eight causes; mirrored alarms that the BMS notifies; floods and chatter | [`alarm-handling.md`](../../docs/design/alarm-handling.md) |
| v0.8 Schedules | BACnet date patterns at full fidelity, followers, state maps and field copies | [`schedules-calendars.md`](../../docs/design/schedules-calendars.md) |
| v0.5.2 Install, then v0.8.1 and v0.16 | Comfort calls | [`occupant-services.md`](../../docs/design/occupant-services.md) |
| v0.9 Notify | Routes, channels, quiet hours, rotas and receipts; security notices; the monthly summary | [`notifications-escalation.md`](../../docs/design/notifications-escalation.md) |
| v0.9 Notify | Work items and their company | [`alarm-handling.md`](../../docs/design/alarm-handling.md) |
| v0.10 Sequences | History as replay frames: `kelva-history` implements the port that `kelva-runtime` defines | [`histories.md`](../../docs/design/histories.md) |
| v0.2, v0.6 and v0.10 | The hooks for demand response; its state points read normal and level 0 until v0.15 | [`demand-response.md`](../../docs/design/demand-response.md) |
| v0.11 Agents | Two set times, the end of day brief, and when the assistant may interrupt; never in an alarm's way | [`assistant-and-operator.md`](../../docs/design/assistant-and-operator.md) |
| v0.11.1 | The energy ledger, peak demand and the high-use check | [`metering-energy-emissions.md`](../../docs/design/metering-energy-emissions.md) |
| v0.14 Savings | Baselines and savings studies | [`energy-baselines.md`](../../docs/design/energy-baselines.md) |
| v0.15 Peak | Demand monitoring, the demand state, a load cut that staff start, the limiter, the baseline and the event report | [`demand-response.md`](../../docs/design/demand-response.md) |
| v0.16 Tenants | The request service, after-hours use records and the tenant log | [`after-hours-requests.md`](../../docs/design/after-hours-requests.md), [`schedules-calendars.md`](../../docs/design/schedules-calendars.md) |
