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
  `BEGIN IMMEDIATE`; a write transaction holds the lock for at most 50 ms at the design load, and
  bulk work commits in chunks.
- Columns: `id` as the canonical text id; civil instants `_utc_us`; monotonic or engine time `_ns`
  beside its session; enumerations as one snake_case word with a `CHECK`; digests as a 32-byte
  `BLOB`; JSON only for a whole document with its own schema.
- At open the crate's exact `CREATE` text is compared with the store's, and any difference is a
  typed refusal before anything is written.
- A change, its journal entry and any outbox row it causes are one transaction.

## A new crate's first pull request

- The `//!` header names the design note and lists the crate's record kinds.
- Ports are traits taken at construction; no global state; time only from the clock port.
- Every change someone else must see writes a journal kind with a schema.
- Every queue has a cap and a dropped count; every input is bounded before it is parsed.
- Tests on a simulated clock cover restart, a clock step, a full queue, a store of another shape and,
  where records are exported, the export round trip.
- A table that reaches a graph, an export or an agent names its term in its issue, and the term is
  in the term ledger. Kelva mints no term for a building concept; its own terms use
  `https://w3id.org/kelva/vocab#`.
