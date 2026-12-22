---
paths:
  - "crates/kelva-points/**"
---

# kelva-points: points and command authority

Source: [`docs/design/command-authority.md`](../../docs/design/command-authority.md) (AIO-15),
[`docs/design/driver-binding.md`](../../docs/design/driver-binding.md) (AIO-8),
[`docs/design/units-locale-time.md`](../../docs/design/units-locale-time.md) (AIO-408),
[`docs/design/after-hours-requests.md`](../../docs/design/after-hours-requests.md) (AIO-159) and the owner decisions
recorded on them. If a rule here disagrees with the note or a later decision, the note
wins: tell the lead so this file is corrected.

## Points and samples

- A point has a stable id (`pt_` + ULID); its protocol address lives in the driver's tables.
- A sample carries value, quality (ok, stale, bad, down, disabled, never read), device flags,
  source time, monotonic age, via and reason. A point is "never read" until its first sample, or
  "down" once its device does not answer.
  Source time is the node's receive time with the boot counter and a sequence number: the time the
  answer arrived, from the clock port. The device's own time is for logs only. "Fault" is a device
  flag and a fault rule's answer, never a quality.
- A driver hands over a plain sample that its contract defines. This crate converts and checks it,
  and decides quality and staleness. A sample read before the one that is there is refused.
- Only a point whose quality is ok holds a value to act on. Beside bad, stale and down, the last value
  that was ok stays visible, with its own age.
- After lost time every value is stale until a read that was made after the loss was reported.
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
  expiry) and committed **before any device I/O**. Outcomes: applied, shadowed, refused, failed.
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
- The node's values on a virtual point are a set (reported after the last confirmed write, the value
  sent, values still possibly on their way), stored with the intent before I/O and kept across restarts;
  before the first write, the value a person last confirmed. An unconfirmed write holds the whole point.
- An outside value: raise "outside override seen", write nothing; claims are recorded as shadowed;
  standing claims go contested; it ends when the device holds a node value again, by a person's
  takeover (never of a slot a field schedule holds), or by adopting it as the relinquish default. Listed in the override register.
- Relinquish default: seeded at the allow list from a good, in-date read within limits; operated field,
  changed only by the configured value act (agents never); its write is its own ledger entry committed
  before I/O. On a shared point (marked only by a person's act) it follows the other writer while no
  node claim is in control, and a followed value replaces the node's values (owner, 2026-12-20). A
  value is followed only if it is good, in date, not questionable and inside the point's limits and
  unit, like a claim value; otherwise it is an outside value, the default keeps its last followed
  value, and "outside override seen" is raised (AIO-816). An
  outside value seen during a claim on a shared point means the release writes nothing. With none: nothing written, point "left at", no agent claims, automation only with Hold
  or Safe value, Requests refused.
- The write model is recorded at the allow list and checked at every inspect; a mismatch refuses every
  write until the point is allow-listed again. Binary and multistate virtual points pace every write,
  release-caused ones included, by a minimum interval above zero; the release itself is never refused.
- Start-up on a virtual array: rebuild array and set, read the device, decide claims, then write only
  over a node value. Only the claim whose write was unconfirmed ends for "write not confirmed". During
  the clock wait a person's new claim is recorded and its write waits too. On a shared point with an
  empty array a changed value is followed, unless it is the declared power-up value after a restart
  or it fails the checks of a followed value.
- The level table gives each level one slot on every array, device or virtual. Slots 1, 2, 5, 6 and 16
  stay empty on virtual arrays too.
- A published change of a point's driver binding (its device or object) voids the point's write
  qualification; a new address for the same device instance and object keeps it (owner,
  2026-12-20).
- Until v0.6 Command closes, every write to a device that is not on loopback is refused, with no
  switch (owner, 2026-12-20; AIO-536 builds it, AIO-526 lifts it).
- Closed by default: a per-point allow list and grants, with Read, Write and Invoke as separate
  rights. The permission check (Cedar) answers who, where, at which level and under which switch;
  a bound that depends on a live value is checked here after it allows, and the refusal states the
  allowed range.

## Ending a write

- A lease or timed override runs on the boot clock alone. A confirmed loss of time takes its length off
  what is left; a possible one takes nothing. The claim also stores the boot id and, if the clock was
  trusted when it was made, a wall-clock end, which only decides after a reboot.
- At start-up in the same boot, the boot deadline decides. After a new boot, wait for the first trusted
  time sync, for at most a site setting (default 2 min), and write nothing to a claimed slot meanwhile; a
  person's new write goes ahead. Then the wall-clock end decides if the claim has one and the clock is
  trusted; otherwise release, but a Schedule claim holds 60 minutes first. v0.1 does not wait. An
  operator's end date becomes a boot deadline, or a duration when the clock is untrusted.
- On a virtual machine without the clock profile, refuse claims and renewals at every level except a
  person's. Releases and expiries always go ahead.
- Release writes NULL to a BACnet slot only if the slot is still ours, then reads back. A virtual
  array writes its next resolved value only over one of the node's values.
- A timed-out write is never replayed. A write with no answer whose slot still looks as before is
  unconfirmed and fails only after a second look a little later; no other value is written to that
  slot until then. A release or expiry meanwhile is recorded at once and the claim counts as ending;
  at the second look the node empties the slot if the write landed after all, and only then is the
  claim over.
- On boot every claim is checked against its device. Orphan slots are listed, never released
  automatically. A slot a field schedule holds, or one the slot survey recorded for another writer, is
  not an orphan and raises no orphan alarm on the slow read.
- One Request claim per point. For adjustments the latest request wins; after-hours requests are all
  kept behind the claim, which ends at the latest of their ends. The two kinds never share a point.
  Requests end with their claim (Stop automation, loss, shutdown, restore, another writer), and no
  reset, start or restored ledger revives one or places a claim from it. An agent never submits,
  cancels or ends one, whatever its grant says (AIO-159).
- An after-hours request commands only occupied, on the units that feed the space and the air handlers
  upstream of them (not one marked "follows its zones"), and never on a point whose behaviour on loss is
  Hold or Safe value, that has no relinquish default, or whose write model is "none". Every point is
  checked before the first write. Zone units are written first; an air handler only once a unit on its
  path is confirmed. Points unconfirmed at the start limit (5 min) are dropped. A request with no whole
  air path left (a unit and its air handlers) ends everywhere.
- Defaults: 12 h a request, 24 h unbroken per space, 30 days ahead; past a limit refuse, never shorten.
  A submit needs an `Idempotency-Key`. The request, the claims' ends and the audit record commit in one
  transaction. The occupant reference stays on the request row (never audit, events or logs) and is
  blanked after 13 months.
- Request statuses: `waiting`, `starting`, `running`, `partly`, `held_back`, `ended` with one cause from
  the note's closed list. Every way a Request claim can end maps to one cause; add both together.
- Request claims survive a restart of the process, and a reboot with a trusted clock; a planned shutdown
  ends running requests. One lost at the device is not written again. The first start on a restored,
  rolled-back or returned store ends every open request, waiting ones included. An app that loses its
  access ends none of its requests.
- A standing claim's slot (Demand, Sequence, Schedule) found empty after a device restart is written
  again, paced, up to five losses in a row. A slot found holding another value is never re-asserted:
  the point is marked contested. The node never fights another writer.

## Who may write what

- Operator overrides have an end date (default 4 hours, ceiling 7 days); "until released" is a
  separate right.
- Two stop switches: one for agents, one for all automation.
- Automation and agent output commands need a device-side fallback or a safe-to-hold flag, and an
  on-site test write before automation may command a point. People are exempt from both.
- A sensor check compares a point with an instrument and writes nothing. Only a person in a local
  session records one; a stale, faulted, overridden or out of service value is never judged. It
  blocks no write, fault rule or promotion (from v0.11.1 the energy ledger asks for one on a Modbus
  meter register), and it qualifies nothing: it is its own record kind
  (`sk_`), and the qualification gate reads only test write records (`ck_`)
  (`engineering-commissioning.md`, "Sensor checks", AIO-929).
- An observation judges a test write only when the node receives it while the step it names is
  open, over a local session, from a person in the run. A step closes at its release; one whose
  feedback judgement failed stays open 2 minutes more, a constant. A later observation is a note
  and never qualifies a point; one from a person not in the run is refused (AIO-935).
- A checkout run with a remote writer pauses when its local witness leaves or has not answered for 35
  seconds, a constant: the run page answers each stream heartbeat while it is on the screen, so a locked
  phone is not answering. A pause ends the step's claim at once by the ordinary release and records the
  step as stopped; it resumes after 30 seconds of steady answers and applies nothing by itself. After a
  restart such a run is paused and its step released without waiting for the time sync; a run with
  nobody remote keeps its step to its own expiry (`engineering-commissioning.md`, "The states of a
  run", AIO-521).
- The Emergency level is used only from the site (site network or console), never by an agent.
- Sequences: the runtime never calls a driver. The claim belongs to the deployment, the revision
  is an attribute, a short lease is renewed per frame, and the device is written on change only.
