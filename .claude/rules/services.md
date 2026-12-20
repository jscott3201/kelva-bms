---
paths:
  - "crates/kelva-alarms/**"
  - "crates/kelva-history/**"
  - "crates/kelva-schedules/**"
---

# kelva-alarms, kelva-history, kelva-schedules: site services

Source: [`docs/design/alarms-events.md`](../../docs/design/alarms-events.md) (AIO-10),
[`histories.md`](../../docs/design/histories.md) (AIO-55),
[`schedules-calendars.md`](../../docs/design/schedules-calendars.md) (AIO-56),
[`demand-response.md`](../../docs/design/demand-response.md) (AIO-58),
[`metering-energy-emissions.md`](../../docs/design/metering-energy-emissions.md) and the owner
decisions recorded on them. If a rule here disagrees with a note or a later
decision, the note wins: tell the lead so this file is corrected.

Every service is a supervised child ([`supervision-recovery.md`](../../docs/design/supervision-recovery.md),
AIO-537): it declares its child specification, marks its heartbeat, restarts as a fresh start
(stored state, live conditions unknown, nothing raised), holds no claim without an end, writes the store only through prepared changes (never a closure
inside the transaction), and ships
tests that make it panic, stall and hold the store lock while the core keeps renewing leases.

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
