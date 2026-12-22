---
paths:
  - "crates/kelva-alarms/**"
  - "crates/kelva-energy/**"
  - "crates/kelva-history/**"
  - "crates/kelva-schedules/**"
---

# kelva-alarms, kelva-energy, kelva-history, kelva-schedules: site services

Source: [`docs/design/alarms-events.md`](../../docs/design/alarms-events.md) (AIO-10),
[`alarm-handling.md`](../../docs/design/alarm-handling.md) (AIO-438),
[`notifications-escalation.md`](../../docs/design/notifications-escalation.md) (AIO-426),
[`histories.md`](../../docs/design/histories.md) (AIO-55),
[`schedules-calendars.md`](../../docs/design/schedules-calendars.md) (AIO-56),
[`after-hours-requests.md`](../../docs/design/after-hours-requests.md) (AIO-159),
[`demand-response.md`](../../docs/design/demand-response.md) (AIO-58),
[`metering-energy-emissions.md`](../../docs/design/metering-energy-emissions.md),
[`energy-baselines.md`](../../docs/design/energy-baselines.md) (AIO-930),
[`performance-budget.md`](../../docs/design/performance-budget.md) (AIO-393) and the owner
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
  by default. A controller's recipient lists change only by the alarm recipient entry device action
  (v0.7): the node's own entry, one list element at a time, never the whole list.
- Alarms never command equipment. Agents may not acknowledge or shelve alarms.
- Shelving needs a reason and an end time (default 8 hours, ceiling 7 days).
- The node journal is append-only and hash-chained, and lives in the bottom crate, `kelva-base`
  (AIO-79). Each crate appends its own entries in the same transaction as its change; the alarm
  service writes alarm entries and reads the rest by sequence number, with no copies.
- Delivery (email, webhooks, work items) goes through a durable per-destination outbox.
- Every way an occurrence ends has its own named cause; a rule edit or a suppression never counts
  as a return to normal. An occurrence closes when it is normal and acknowledged, needs no
  acknowledgement, or is superseded by a new occurrence.
- Acknowledging makes a person the owner of the occurrence; ownership moves only by an act (pass
  to, take over, the shift handover).
- Suppression has eight causes in one table, "in commissioning" among them, with shelved and out of
  service as overlays of their own. A maintenance mark quiets Medium and Low; High stays live, as
  the accepted note implies, and Critical too unless a person with the Shelve Critical right
  names them (owner, 2026-12-19). Any act that ends an active Critical occurrence needs the
  Shelve Critical right (owner, 2026-12-20), a site model publish included: the publish names the
  alarm rules it would orphan and is refused without the right, from v0.5 (AIO-986).
  Floods and chatter change how alarms are grouped and sent, never whether they are recorded or
  shown.
- Acknowledging an alarm means seen; it never moves its fault case. "Acknowledge and take" is two
  separate acts (owner, 2026-12-20). An edit that would end an active Critical occurrence needs the
  Shelve Critical right (owner, 2026-12-20).
- Only a complete event-information sweep ends a mirrored occurrence; a partial or fallback sweep
  marks the device's mirrored alarms unknown.
- `alarm.cleared` carries the end cause; only returned to normal and mirrored normal are a recovery.
- The node notifies for mirrored controller alarms too, at every site; a site setting per kind of
  alarm can hand them to the BMS (owner, 2026-12-19).
- Agents group, rank and propose; a person accepts a bulk act in one step. Agents never acknowledge
  or shelve. Closing a work item never clears an alarm.

## Notifications

- The workspace is the truth; every other channel is a copy. A message never carries a credential
  and never changes an alarm on its own. Acknowledging needs a signed-in session.
- Only alarms escalate. Everything else is a subscription told once or folded into a digest.
- The monthly site summary is the one scheduled report (v0.10, AIO-948): email only, opt-in by the
  person alone (no role default, no Administrator), with a site switch. One due row per report, person
  and channel; access, verified address and switches are checked again at the send. Not an alarm:
  never escalated, never folded, no fallback channel, retried 7 days, once and marked late after an
  outage. An outside party, and a channel marked minimal, get a pointer and the link only. No
  account's name, free text, model text or link but the node's own; the full form does name companies.
- A closed month is one whole-site document of rows, built once by `kelva-alarms` on a trusted clock,
  named by digest and never edited (AIO-946). One function there filters it by the reader's places and
  company and adds up the totals; the API operation and the email both call it, and nothing else opens it.
- A work item's company comes from the site's list (`co_`, AIO-984). Never guess one; a person of
  another company, an outside system and an agent never change it. A reader not of Site staff sees
  only their own company's times. Nobody sets their own company, and only an Administrator marked as the
  site's own gives an outside party Site staff.
- Security notices (AIO-971, v0.9): changes in who can control the building, told at once, by email only,
  never an alarm, a push, a webhook or a page. Recipients are the Security administrators who can be reached,
  else the Administrators, held before or after the change; on an owner-held site also the owner
  administrators when nobody of the owner's side is among them; and one proved security contact. A
  recovery at the box goes to every Administrator. The contact's copy names nobody; on an owner-held site
  only an owner administrator chooses its full text, and one not confirmed by them stays nameless. Not a
  role default, and a person turns off only their own, while somebody else or the security contact (on an
  owner-held site, of the owner's side or confirmed) still gets them. Folded per kind, never across kinds.
  A change to the mail relay is told through the old relay too, and a restore or rollback compares both
  stores and carries unsent notices over. A new way into the node adds its row.
- A route step names a person, a role, a rota or "responsible for this place", resolved when the
  step runs. Rotas are built in (v0.10 Sequences).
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
  A newly accepted or changed class switches a point's default policy and starts a new epoch; a
  policy set by hand is kept. Device log backfill reads the Trend Log named on the point's BACnet
  row (`device-onboarding.md`).
- Nothing is interpolated in storage. Gaps are written down (status marks, heartbeat, node start
  and overflow marks).
- A SQLite hot store, then daily sealed Parquet files with a digest manifest. Hot rows are laid in
  arrival order with the per-series index in memory only; commits every 10 s on the edge and
  industrial PC classes, 2 s on a server (performance budget, AIO-393). The history share of the
  edge write budget is 400 MB a day, seal and rollups included.
- No edits or deletes: corrections are mark-invalid annotations. At the disk reserve, recording
  stops and an alarm is raised; nothing is deleted to make room.
- Backfill and file import fill gaps only.

## Schedules

- The request service lives in `kelva-schedules`: it resolves a request type's list through the model,
  checks the limits against the base schedule, starts bookings and reports status, for both kinds of
  type. The request rows and the rule that a claim ends at the latest end are in `kelva-points`, so the
  air ends on time with the service down.
- A schedule is a state, evaluated by a pure function of revision, calendars, site zone and instant,
  giving value, layer and next change. No one-shot actions, no replay of missed transitions.
- The model follows the BACnet Schedule object; calendars are dates only.
- A node schedule writes through command authority at the Schedule level, on change only. Field
  schedule drift is reported, never fought.
- When a schedule cannot be evaluated (evaluator failed, clock untrusted), hold up to 60 minutes,
  then release.
- BACnet's date and schedule types are the vocabulary at full fidelity: every Date pattern (odd and
  even months; last, odd and even days) and every WeekNDay form, BACnet field names in the API.
- A follower is flattened at save into a plain document citing its parent's revision; the evaluator
  and field copies never see parents. A parent and its followers save in one action or not at all.
- A Multi-state target is commanded only through its accepted state map, voided when State_Text or
  Number_Of_States changes; the shipped modes are occupied, standby, unoccupied. Binary targets take
  BACnetBinaryPV by Kelva's active value, never BACnet's Polarity. A field copy needs one encoding
  across all its references.
- Delivery follows command authority's priority arrays, device or virtual: release, outside values,
  pacing and no-relinquish-default rules come from there. A slot a field schedule writes is never
  written by the node, and a node schedule on its points is a second schedule.
- Time has three shapes: state schedule (never replayed), window (start and end, idle, running,
  expired; a window that ends a claim keeps command authority's boot clock), job (catches up once, marked late, writes only through command authority).
- After-hours use records (v0.8, AIO-926): one per ask and tenant, or unassigned. What was asked belongs
  to the ask and is never overwritten; what ran belongs to the place and is measured against the
  schedule without its one-off changes, at the zone’s own occupied point before the air handler’s. An
  hour nobody asked for still gets a record; an ask that never began gets none; units only.
  Stale, bad or lost occupancy, node off and untrusted clock are *not known*, never a held value.
- The overlap mark is a yes or no and never names the other tenant. The tenant is an append-only
  assignment log, not a column a person edits. No tenant app and no agent reads these records.
- After-hours records are kept for the node's life (export, then prune, from v0.12), never with the
  occupant's reference; the request's row stays and only its reference is blanked at 13 months.
- Comfort calls (`cc_`) live in `kelva-schedules`. One per accepted adjustment, keyed by the
  request, one per report, and one per adjustment refused with a code the note lists, keyed by app and
  key; none for after hours. Written after the request; the start-up pass adds missing ones and closes
  those whose adjustment ran to its end (`occupant-services.md`).
- An exception's 1 to 16 is its exception priority; the Schedule level's slot in the priority array is
  a different thing. Never call either one a bare "priority".

## Energy

- High-use check (v0.12): a limit a person sets per meter, outside occupied hours or at any time;
  judged intervals in a row over it for the hold (60 minutes by default) raise a Low alarm. It judges
  only complete or integrated intervals, says "not evaluated" with a reason otherwise, and never
  writes to equipment or starts a demand event. The result is a pure function of the ledger, the
  schedule and limit revisions and the after-hours requests with their actual times: a restart loses
  no count and raises no duplicate.
- A register rise above the meter's highest plausible rate is a broken interval, never energy. A
  register read over Modbus feeds the ledger only with that rate accepted and a standing sensor check
  or waiver.
- A month's peak demand is a figure to read, with its time and measured share; a gap is never zero.
- Every energy answer carries its coverage and basis; a total over meters the reader may not read
  gives no number. Setting a limit and revising a month are
  people's acts (`metering-energy-emissions.md`, "High-use check" and "The energy pages").
- Savings (after v0.12): never a saving without its range, from a baseline that failed a limit, or for
  a day outside the temperatures the baseline saw. From the day the first measure starts a study is
  locked or says "no baseline"; only a person refits it, as a new revision with a reason. The node
  asks about other changes and a person adjusts. A utility file is parsed only in the limited child
  process, and its rows never go into the history store (`energy-baselines.md`).
