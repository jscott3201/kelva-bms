---
paths:
  - "crates/kelva-points/**"
---

# kelva-points: points and command authority

Source: [`command-authority.md`](../../docs/design/command-authority.md) (AIO-15),
[`driver-binding.md`](../../docs/design/driver-binding.md) (AIO-8),
[`units-locale-time.md`](../../docs/design/units-locale-time.md) (AIO-408) and the owner decisions
recorded on them. If a rule here disagrees with a note or a later decision, the note wins: tell the
lead so this file is corrected. `security.md` loads beside this file: it says which binding change
voids a write qualification and which writes are refused until v0.6 Command closes.

A rule here binds code that exists or that the next releases add. For a later release, read the note
that the table at the end names before you build a part of it. The design lead moves the rules in when the release opens.

## Points and samples

- A point has a stable id (`pt_` + ULID); its protocol address lives in the driver's tables.
- A sample carries value, quality (ok, stale, bad, down, disabled, never read), device flags,
  source time, monotonic age, via and reason. A point is "never read" until its first sample, or
  "down" once its device does not answer.
  Source time is the node's receive time with the start counter and a sequence number: the time the
  answer arrived, from the clock port. The device's own time is for logs only. "Fault" is a device
  flag and a fault rule's answer, never a quality.
- A driver hands over a plain sample that its contract defines. This crate converts and checks it,
  and decides quality and staleness. A sample read before the one that is there is refused.
- Only a point whose quality is ok holds a value to act on. Beside bad, stale and down, the last value
  that was ok stays visible, with its own age.
- After lost time every value is stale until a read that was made after the loss was reported.
- A person may state that a device gives a value in the point's unit (`stated_unit`). It cures only a
  unit the device does not say, sets a mark, and ends with what it is about.
- Every change that a reader of the table would see goes on the stream, after the table, under its lock.
- A published point is written by its service's handle alone; look at the pass inside the table's lock.
- The latest-value table lives in memory, not in SQLite. Units and conversions live in this crate
  and are applied at the binding, never in a driver.
- One closed unit register: each entry has its QUDT identity at the vocabulary pin, a difference
  flag (QUDT has no temperature difference unit), the engine's spelling, the BACnet codes, the
  Haystack name, the quantity kind and a display symbol and precision. No other layer keeps a unit
  list; conversions shared with the engine have bit-identical golden tests.
- A value keeps its point's own unit. Deadbands, deviation limits and rates are differences and
  store the difference unit. A percent to fraction step is named in the binding; a missing step is
  refused.
- The driver reports the device's unit code unjudged; this crate maps it at the intake. A delta code
  is evidence checked against the point's meaning; a point whose meaning is only proposed is refused
  for conversion and writes.
- An unlisted pair, or absolute to difference, is refused with a typed error. NaN converts to NaN
  and is refused by the caller; a finite value whose conversion is not finite is refused.
- Conversions use the engine table's operations exactly (bit-identical goldens); the reverse uses
  the same constant, held by a round-trip property test.
- A write's range applies to the value as the device will hold it: narrow the value and the bounds
  the same way, compare the narrowed forms, record the held value, and compare the read-back exactly
  with it (AIO-535).
- A unit change on a point suspends every stored number tied to it (limits, ranges, schedule values,
  bounds) and refuses writes until a named person reconfirms or converts each.
- The API returns the point's own unit with its identity; a converted display value only when the
  caller asks (owner, 2026-12-19).

## The claim ledger

- Every write is a claim recorded in the ledger (writer, point, named level, value, reason,
  expiry) and committed **before any device I/O**. An end is handed to the store first and never waits for a
  slow disk beyond its limit ("Ending a write"). Outcomes: applied, shadowed, refused, failed.
- Named levels map to slots (the BACnet priorities) by a per-site table. Shipped default: Emergency 7,
  Operator 8, Demand 10, Agent 12, Request 13, Sequence 14, Schedule 15. Writes stay off until the
  table is confirmed on site. Slots 1, 2, 5, 6 and 16 are not assignable in the site table; Emergency
  alone may map to 5, per device, on each device whose slot survey shows it unused. The order rule is
  checked on every edit.
- Each level is mirrored to its own BACnet slot.
- Every commandable point has one priority array: sixteen slots with a holder each (a claim, a field
  schedule observed or managed, another writer, or unknown), a relinquish default, the slot in control and the present value (AIO-780, owner,
  2026-12-20). A device array (BACnet, Haystack) is read and mirrored. A virtual array (Modbus, OPC UA,
  readable KNX, echoed Sparkplug, a BACnet property with no array, a node-held point) lives in the
  ledger, resolves as Clause 19.2 does, and the driver writes only the resolved value, only if the device
  holds one of the node's values; otherwise mark an outside value and write nothing.
- Closed by default: a per-point allow list and grants, with Read, Write and Invoke as separate
  rights. The permission check (Cedar) answers who, where, at which level and under which switch;
  a bound that depends on a live value is checked here after it allows, and the refusal states the
  allowed range.

## Ending a write

- A lease or timed override runs on the boot clock alone. A confirmed loss of time takes its length off
  what is left; a possible one takes nothing. The claim also stores the boot id and, if the clock was
  trusted when it was made, a wall-clock end, which only decides after a reboot.
- At start-up in the same boot, the boot deadline decides. After a new boot, wait for the first trusted
  clock, for at most 2 min by default, and write nothing to a slot with a claim from before the boot meanwhile. A
  person's new write or release, an end decided before the boot, the releases of an orderly stop and every
  claim of the same boot go ahead. Then the wall-clock end decides if the claim has one and the clock is
  trusted; otherwise release, but a Schedule claim holds 60 minutes first. Command authority
  stops waiting by itself after 10 min on the boot clock, so a hung clock watch keeps no claim. An operator's end date
  becomes a boot deadline, or a duration when the clock is untrusted.
- On a virtual machine without the clock profile, refuse claims and renewals at every level except a
  person's. Releases and expiries always go ahead.
- From v0.6 a release waits for no reader (AIO-1279): the path publishes a finished copy, readers take its
  pointer, and nobody asks the disk or logs while holding a lock on the way of a release, the driver's board
  and line included, and nobody outside the core copies, allocates or frees there. A claim leaves the list only once its end is on
  the disk. Ends that are due together wait for the disk for one second in all, quick calls included. After it
  their changes still go to the store, one call at a time, and no release waits for the answer (AIO-1280).
- Release writes NULL to a BACnet slot only if the slot is still ours, then reads back. A virtual
  array writes its next resolved value only over one of the node's values.
- A timed-out write is never replayed. A write with no answer whose slot still looks as before is
  unconfirmed and fails only after a second look a little later; no other value is written to that
  slot until then. A release or expiry meanwhile is recorded at once and the claim counts as ending;
  at the second look the node empties the slot if the write landed after all, and only then is the
  claim over.
- On boot, from v0.6, a store in another box, or beside another node of its site that answers, ends and releases no
  claim until an administrator confirms (AIO-1275).
- On boot every claim is checked against its device. Orphan slots are listed, never released
  automatically. A claim that comes along from a store the updater replaced is no orphan: it is taken in
  as ending before the first look, and released only where the slot holds one of its listed values. A slot a field schedule holds, or one the slot survey recorded for another writer, is
  not an orphan and raises no orphan alarm on the slow read.
- A standing claim's slot (Demand, Sequence, Schedule) found empty after a device restart is written
  again, paced, up to five losses in a row. A slot found holding another value is never re-asserted:
  the point is marked contested. The node never fights another writer.
- After a start, from v0.6 (AIO-1284), nothing is decided or sent for a point with an open claim before a look asked
  for after the driver's time for a late request. A claim whose value the device shows stands. One it shows nothing of
  is lost if a person, an agent or a request made it. A standing one is in doubt: sent only when its source asks,
  also for the same value, or as the safe value at the end of the grace. A claim that was accepted and not sent yet stands
  and is sent after the look: the disk says "not sent yet" until just before the send. See "What a start does with each claim".

## Who may write what

- Operator overrides have an end date (default 4 hours, ceiling 7 days); "until released" is a
  separate right.
- Two stop switches: one for agents, one for all automation. A reset names the trip the person saw and is refused
  after a newer one; a late trip always counts. From v0.6 (AIO-1094) a trip is in `health.json` before the
  person gets the answer, and a start counts a switch as tripped when the store or that file says so.
- Automation and agent output commands need a device-side fallback or a safe-to-hold flag, and an
  on-site test write before automation may command a point. People are exempt from both.
- Every point is closed to agents until an Administrator opens it (v0.11, owner, AIO-157): one operation writes the field
  on its allow list entry, and no draft, file, import, pack, rollback or restore does. A revision that changes the
  point's or its owner's class or type, the owner, the device or object, or what programs move from it takes the field
  out. The check goes with the cause: a schedule one-off or a named action by an agent is held to it too.
- The Emergency level is used only from the site (site network or console), never by an agent.
- Sequences: the runtime never calls a driver. The claim belongs to the deployment, the revision
  is an attribute, a short lease is renewed per frame, and the device is written on change only.
- From v0.4 a claim ends when its own point is no longer enabled at the claim's place (device, object), also when another
  point has the place now; a start does the same (AIO-1317).
- From v0.6, of all changes to authority, only one that takes the point itself off the allow list releases its claims,
  at once and at a start too. A changed row of the allow list, the grants or the level table refuses what is new until
  command authority has taken the revision, and never stops a renewal: it goes on with the old value (AIO-1091, AIO-1049).

## Later releases, in their notes

| Release | What | Note |
| --- | --- | --- |
| v0.6 Command | Virtual arrays: the node's values, outside values, the relinquish default, the write model and start-up | [`command-authority.md`](../../docs/design/command-authority.md) |
| v0.7.1 Commission | Sensor checks, observations on a test write and checkout runs with a remote writer | [`engineering-commissioning.md`](../../docs/design/engineering-commissioning.md) |
| v0.15 Peak | Claims at the Demand level, and the binding that reads the value beneath a level | [`command-authority.md`](../../docs/design/command-authority.md), [`demand-response.md`](../../docs/design/demand-response.md) |
| v0.16 Tenants | Request claims and after-hours requests | [`after-hours-requests.md`](../../docs/design/after-hours-requests.md), [`command-authority.md`](../../docs/design/command-authority.md) |
