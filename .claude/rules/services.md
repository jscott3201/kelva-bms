---
paths:
  - "crates/kelva-alarms/**"
  - "crates/kelva-history/**"
  - "crates/kelva-schedules/**"
---

# kelva-alarms, kelva-history, kelva-schedules: site services

Source: [`docs/design/alarms-events.md`](../../docs/design/alarms-events.md) (AIO-10),
[`notifications-escalation.md`](../../docs/design/notifications-escalation.md) (AIO-426),
[`histories.md`](../../docs/design/histories.md) (AIO-55),
[`schedules-calendars.md`](../../docs/design/schedules-calendars.md) (AIO-56),
[`demand-response.md`](../../docs/design/demand-response.md) (AIO-58),
[`metering-energy-emissions.md`](../../docs/design/metering-energy-emissions.md) and the owner
decisions recorded on them. If a rule here disagrees with a note or a later
decision, the note wins: tell the lead so this file is corrected.

## Alarms and the journal

- One alarm record per subject and condition, with occurrences. Condition, acknowledgement and
  presentation (shown, shelved, suppressed, out of service) are separate facts.
- Point alarms use the closed set of five algorithms in the node: out of range, deviation, state,
  command mismatch, no data.
- Controller alarms are polled; notifications are only a hint. Acknowledging on a controller is off
  by default. Recipient lists on controllers are never edited in v1.
- Alarms never command equipment. Agents may not acknowledge or shelve alarms.
- Shelving needs a reason and an end time (default 8 hours, ceiling 7 days).
- The node journal is append-only and hash-chained, and lives in the bottom crate, `kelva-base`
  (AIO-79). Each crate appends its own entries in the same transaction as its change; the alarm
  service writes alarm entries and reads the rest by sequence number, with no copies.
- Delivery (email, webhooks, work items) goes through a durable per-destination outbox.

## Notifications

- The workspace is the truth; every other channel is a copy. A message never carries a credential
  and never changes an alarm on its own. Acknowledging needs a signed-in session.
- Only alarms escalate. Everything else is a subscription told once or folded into a digest.
- A route step names a person, a role, a rota or "responsible for this place", resolved when the
  step runs. Rotas are built in (v0.8 Sequences).
- Channels: workspace, web push, email, signed webhook, work item. SMS, voice, chat and paging go
  only through a service the site runs, by webhook (owner, 2026-12-19). All outbound traffic goes
  through the one egress guard.
- Quiet hours, preferences and empty rotas move a message to a digest or the next step, never drop
  it silently: a High or Critical alarm that reached nobody, not even by a digest, goes to the
  role of last resort, then raises a Node alarm. A Low alarm in quiet hours wakes nobody.
- Notification is a module of `kelva-alarms`; schedules and the egress guard reach it through
  interfaces `kelva-node` wires. A delivery id is unique per recipient, step, repeat and channel,
  and random; each outbox row also has a planning key for read-back.
- Each recipient reads their own language, units and time format.
- Every notice is journaled: who was told, by which channel, the result, who opened it and who
  acknowledged. Agents read and propose; they never send, mute or acknowledge.

## Histories

- Every enabled point is recorded by default; inputs of deployed programs with zero dead-band.
- Nothing is interpolated in storage. Gaps are written down (status marks, heartbeat, node start
  and overflow marks).
- A SQLite hot store, then daily sealed Parquet files with a digest manifest.
- No edits or deletes: corrections are mark-invalid annotations. At the disk reserve, recording
  stops and an alarm is raised; nothing is deleted to make room.
- Backfill and file import fill gaps only.

## Schedules

- A schedule is a state, evaluated by a pure function of revision, calendars, site zone and instant,
  giving value, layer and next change. No one-shot actions, no replay of missed transitions.
- The model follows the BACnet Schedule object; calendars are dates only.
- A node schedule writes through command authority at the Schedule level, on change only. Field
  schedule drift is reported, never fought.
- When a schedule cannot be evaluated (evaluator failed, clock untrusted), hold up to 60 minutes,
  then release.
