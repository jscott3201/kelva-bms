---
paths:
  - "crates/kelva-base/**"
  - "crates/kelva-kernel-clock/**"
  - "crates/kelva-node/**"
  - "crates/kelva-cli/**"
---

# kelva-base, and what kelva-node and kelva-cli share with it

Source: [`configuration-identity.md`](../../docs/design/configuration-identity.md) (AIO-17),
[`settings-and-rights.md`](../../docs/design/settings-and-rights.md) (AIO-548),
[`data-and-service-patterns.md`](../../docs/design/data-and-service-patterns.md) (AIO-446),
[`supervision-recovery.md`](../../docs/design/supervision-recovery.md) (AIO-537),
[`logging.md`](../../docs/design/logging.md) (AIO-796) and the owner decisions recorded on them. If
a rule here disagrees with a note or a later decision, the note wins: tell the lead so this file is
corrected.

A rule here binds code that exists, or code that the next releases add. The detail of a later release
waits in its note, in the table at the end: read that note before you build a part of it. The design
lead moves the rules in when the release opens.

## The bottom crate

- `kelva-base` sits below every other node crate and depends on none of them. It holds the entity id
  type with the one prefix register (AIO-109), and is the home of the clock port (AIO-244), the
  node journal (AIO-79), the field-text character classes that `FieldText` and the screens share,
  how a crate opens the node store (feature `store`), and the log record, the log event register
  and the log segment reader, so `kelva logs` reads the store offline (`logging.md`). The port will also report lost time: wall time that went forward without the
  boot clock (AIO-405).
- An id is a type prefix and a ULID in lower-case base 32, never derived and never reused. A new
  entity kind adds a row to the register.
- `kelva-base` also has the node store. Whoever starts the node opens it once; a crate changes its own
  tables only through `Writer::change`, and a change of which it says "not known" sends nothing.
- The node journal is append-only and hash-chained, and lives in the bottom crate, `kelva-base`
  (AIO-79). Each crate appends its own entries in the same transaction as its change; the alarm
  service writes alarm entries and reads the rest by sequence number, with no copies. A cursor names the
  journal (`jn_`) and a number; a page ends before a damaged or missing entry (AIO-617).
  The chain check goes on after a break, from a place that also has a break still open (AIO-1060).
- A service never runs its own code inside a store transaction: it hands the writer a prepared
  change, and its writer thread runs only that. A service change that has the lock for more than 2 s before its commit
  begins is interrupted. That faults the service only when its thread was computing for half of the time; else it was the disk,
  and the change is tried again, 1 s doubling to 60 s (AIO-1115). A service deletes in pieces and with a condition, and drops or
  empties no table: the guard cannot end that. A slow commit is no trip of the guard; only the service's stall
  limit judges it. A slow core change is told, never interrupted: only a silent heartbeat is a core stall. Every
  change of a service checks its writer's generation, so an abandoned writer cannot commit; the writers of core
  parts have none. "Service" is the class of the part, not its crate: the runtime's state writer is one. A writer whose
  number the store does not take yet refuses its changes and reads and tries again, 1 s doubling to 60 s; that
  never counts toward parking (AIO-540).
- From v0.3 the checkpointer takes one turn when the log still has 10,000 pages after a checkpoint, and runs a
  `RESTART` one in it, which it asks for again and again for at most 200 ms while readers are there. A read
  transaction is open for at most 50 ms, and a job that reads more reads in such steps. The turn is
  interrupted after 500 ms, but not from 100,000 pages on; the sync at its end cannot be interrupted. The next turn
  comes no sooner than 10 s after an interrupted one, and 1 s after one that a reader held back. The
  length is the page count of the last commit, never the size of the file. One turn follows a checkpoint that a
  commit asked for, none follows the one in the turn, and none begins once a stop is asked for (AIO-1095).
- Release builds unwind, so a panic is contained: change shared state only in steps that cannot panic
  halfway, and never hold a lock across an await.
- A core write that would raise authority waits its turn in the store's queue, at most its own limit
  (800 ms for its turn and the lock together), and then fails with a typed busy error; a release goes
  ahead from memory.

## The registers

- Settings: every tunable is declared once in the settings register in `kelva-base` (default,
  bounds, safer direction, scopes, group, owning note). No duration, rate, count or size a site
  might tune is a literal in code; a protocol limit or hostile-input bound may stay a constant and
  is listed as a fixed floor. Until AIO-1272 (v0.4) a reader takes the default from the declaration,
  but for the site time zone and, from v0.3, the BACnet limits that the node file gives (AIO-550).
  A value outside bounds, a site range or a lock is refused with a reason code, never clamped. A
  looser change, every change in a safety group, and every change of a site range or a lock needs the
  group's right and Administer access, a fresh sign-in and a reason; agents never change a setting. Box settings live in the store: Administer node changes the Supervision and resources
  group, the Platform group's own right the Platform group. Units are typed as base kinds in
  `kelva-base` and physical units named by unit-register key.
- Rights: every right is declared once in the rights register, with whether an agent may ever
  hold it; roles, Cedar action groups and the authorization matrix are generated from it. A
  role never holds a by-name right, and editing a role you hold is refused. The built-in roles come with the
  build and are never rows: a grant names one by its code, and a site-defined role by its id (`rl_`).
  A code is never used again. A start whose role table is not the newest one stored keeps it in
  `base_role_table`, with a journal entry, and an update's check compares with that.

## Logs

- The node log goes to the node's own log store under `/var/lib/kelva/logs/`; warn and worse, and
  everything before the store opens, also go to the system journal. A fact that must last is a
  journal entry, never only a log line.
- From AIO-798 (v0.3.1) every log event is declared once in the log event register with its category, default severity
  and a class for each field (plain, personal, site detail, field text), and each class is a type. A secret has none.
  What tells two records of one event apart is a subject, not only a field.
- Nothing waits on the log: the queue is bounded and lossy and counts drops; over the daily write
  share the store drops debug, then info; warn and worse have a reserved lane and drop only past a
  hard ceiling, counted, with an alarm. Anything the store refused goes to the system journal.
- Field text never goes into a message: templates plus classed fields. Credentials, tokens and
  a person's name, telephone number and addresses are in the two wrapper types of `kelva-base`, which print a
  marker; the gate limits who may make the raw call. Values that
  may carry a secret (URLs, request lines, error chains, exchange records) use self-redacting types.
- Segment files are hostile input to every reader, `kelva logs` offline included.
- The limits of the log store are worked out from its segments alone, the daily share by running time (AIO-1334).
  Logs are deleted by age only with a trusted clock; a clock step can shorten a timed raise, never
  extend it. `auth` records and personal fields need Read audit as well as Read logs.

## Later releases, in their notes

| Release | What | Note |
| --- | --- | --- |
| v0.4 Serve | After damage to one row the node starts and stores: the end of the journal is read on a second connection, and is the highest number that counts of the table and its index by kind (AIO-1057). No reader goes past entries that the disk cannot read before the node has stored their range (AIO-1058) | [`data-and-service-patterns.md`](../../docs/design/data-and-service-patterns.md) |
| v0.4 Serve | The log level settings, timed raises and reading the log | [`logging.md`](../../docs/design/logging.md) |
| v0.9 Notify | Log destinations, which push from a cursor through the egress guard | [`logging.md`](../../docs/design/logging.md) |
| v0.12 First release | The one release verifier, a module of `kelva-base` behind the feature `release-verify` | [`releases-and-channels.md`](../../docs/design/releases-and-channels.md) |
