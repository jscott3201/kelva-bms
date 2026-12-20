---
paths:
  - "crates/**"
---

# Every node crate: records, ids and the node store

Source: [`docs/design/data-and-service-patterns.md`](../../docs/design/data-and-service-patterns.md)
and [`configuration-identity.md`](../../docs/design/configuration-identity.md) (AIO-17). If a rule
here disagrees with a note or a later decision, the note wins: tell the lead so this file is
corrected.

## Record kinds

- Every table is one kind: entity, content revision, operated record, ledger record, append-only
  log, queue, derived or runtime. The issue that adds a table names its kind; the note's table says
  what that kind means for identity, change, deletion, journal and export.
- Configured, operated and runtime facts never share a row.
- The node deletes nothing of the first five kinds: a row ends, retires or is superseded with a
  cause.
- A derived table can be dropped and rebuilt at start. If it cannot, it is not derived.

## Ids

- Immutable content: its SHA-256. Named by another crate, the API, a URL, an export or the journal:
  a prefix id, registered in `kelva-base` by the issue that builds the record. Reached only through
  its parent: parent id and ordinal (`fc_…/3`). A surrogate integer never leaves its crate.

## The node store

- One SQLite file, opened with the shared settings; a crate writes only its own tables, named
  `<crate>_<thing>`, `STRICT`, with no foreign key to another crate's table. Writes use
  `BEGIN IMMEDIATE`; a write transaction should hold the lock for at most 50 ms at the design load
  (the design lead's budget, measured in AIO-110), and bulk work commits in chunks.
- Columns: `id TEXT NOT NULL` with a named unique index, never `PRIMARY KEY` or `UNIQUE` inline (the
  shape check cannot see an automatic index); a ledger may key on `sequence` and keep its id in a
  column named for the kind. Civil instants `_utc_us`; monotonic time `_ns` beside the boot id,
  engine time `_ns` beside the instance's restart count; the start counter (AIO-457) orders
  records and is never the boot id; a point's value as tagged text with `unit` and `scale`; enumerations as one snake_case word with a `CHECK`; digests as a 32-byte
  `BLOB`; JSON only for a whole document with its own schema.
- At open the crate's exact `CREATE` text is compared with the store's, and any difference is a
  typed refusal before anything is written.
- A change, its journal entry and any outbox row it causes are one transaction. A change is
  stored, not stored or not known; nothing goes to equipment unless it is stored.
- What raises authority is committed first. What lowers it goes ahead from memory if storage
  fails, and is recorded when storage returns.
- Error and reason codes are snake_case words of one shared enumeration.

## A new crate's first pull request

- The `//!` header names the design note and lists the crate's record kinds.
- Ports (the clock, the store, a sibling's trait) are taken at construction; no global state. The
  clock port decides ages, deadlines and leases; runtime timers only wait.
- Once the journal exists (AIO-79), every change someone else must see writes a journal kind with
  a schema.
- Every queue has a cap and a dropped count; every input is bounded before it is parsed.
- Tests on a simulated clock cover restart, a clock step, a full queue, a store of another shape and,
  where records are exported, the export round trip.
- A table that reaches a graph, an export or an agent names its term in its issue, and once the
  term ledger exists the term is in it. Kelva mints no term for a building concept; its own terms use
  `https://w3id.org/kelva/vocab#`.
