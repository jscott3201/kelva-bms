---
paths:
  - "crates/**"
---

# Every node crate: records, ids and the node store

Source: `data-and-service-patterns.md` and `configuration-identity.md` (AIO-17). If a rule here
disagrees with a note or a later decision, the note wins, within the limit that `AGENTS.md` sets:
tell the lead so this file is corrected.

## Record kinds

- Every table is one kind: entity, content revision, operated record, ledger record, append-only
  log, queue, derived or runtime. The issue that adds a table names its kind; the note's table says
  what that kind means for identity, change, deletion, journal and export.
- Configured, operated and runtime facts never share a row.
- The node deletes nothing of the first five kinds: a row ends, retires or is superseded with a
  cause. The exceptions, each an audit record or an entry of the log it shortens: an erased tenant's or company's name,
  an occupant reference after 13 months, a comfort call's caller text after its retention (both only
  by a clock that can be trusted, `occupant-services.md`), exported
  after-hours use records, an attached file's bytes, whose row stays (`file-store.md`), a passage
  blanked in a savings study's words (`energy-baselines.md`), a fault case's logic snapshots beyond its
  first and 15 newest, and all but the last save of a program's layout record (`graph-views.md`).
- A derived table can be dropped and rebuilt at start. If it cannot, it is not derived.

## Ids

- Immutable content: its SHA-256. Named by another crate, the API, a URL, an export or the journal:
  a prefix id, registered in `kelva-base` by the issue that builds the record. Reached only through
  its parent: parent id and ordinal (`fc_…/3`). A surrogate integer never leaves its crate.

## The node store

- One SQLite file, opened with the shared settings; a crate writes only its own tables, named
  `<crate>_<thing>`, `STRICT`, with no foreign key to another crate's table. Writes use
  `BEGIN IMMEDIATE`; a write transaction should hold the lock for at most 50 ms at the design load
  (the design lead's budget, measured in AIO-110 and AIO-1314), and bulk work commits in chunks.
- Writers take turns in the store's queue (AIO-1041). The lane of `kelva-points` goes first, but after
  eight of its changes in a row a waiting change of another crate has its turn. One limit covers the
  wait for the turn and the lock; past it the change is the typed busy error with nothing written.
- An I/O error of SQLite ends the connection, and the `Writer` opens the next one itself. The change is
  "not stored", or "not known" when its last step failed. After "not known" a second try looks for the
  change first, inside the new one. An entry of the node about itself is not tried again: it counts as refused, and the
  next one has its counts again, so a sum can be too high and never too low because of it (AIO-621). A full disk has the same outcomes and does not end the connection.
- The store runs a passive checkpoint itself, on a connection and a thread of its own. It takes no turn, no
  change waits for it, and nothing interrupts it, but for the one turn from v0.3 (AIO-1095); a failed or
  very long one is reported, and no change is undone.
- SQLite is never older than 3.51.3. Inside the process nothing but SQLite opens its database or its index; the store
  alone reads the header of the write-ahead log (AIO-394).
- From AIO-1265 (v0.5.3) a missing or empty database beside a log that is longer than its header is refused before anything
  is opened or made, for reading too, because SQLite deletes such a log. A database and its log only ever move together.
  The node store has a mark beside it, the real path of the database with `.begun` after it. With the mark there, a store that
  is missing, empty or a new database (no table and not the node's application id) is refused too, log or no log. Only a start
  of the node writes the mark, after the commit of the application id and before the tables. The node's own store without
  tables is a first start that was cut short, and goes on. A mark that cannot be written refuses the start only while the
  store has no table; else it is a WARN line.
- From AIO-1035 (v0.3) a section of a site revision is stored in parts by record. From AIO-1314 (v0.3) a publish writes new
  parts first, in chunks that are each a turn of their own, then one short transaction writes the revision and
  the new head. A section can be read whole, by part, and one record by id, always part by part
  (`configuration-identity.md`, "Site revisions"). A typed table that a publish fills is a copy of the head: every
  start compares all its field rows with the head and writes the difference, and no digest stands for that (AIO-706).
- The `id` column is `id TEXT NOT NULL` with a named unique index, never `PRIMARY KEY` or `UNIQUE`
  inline on it (the shape check cannot see an automatic index). A ledger may key on
  `sequence INTEGER PRIMARY KEY` and keep its id in a column named for the kind.
- Civil instants end in `_utc_us`. Monotonic time ends in `_ns` beside the boot id. Engine time
  ends in `_ns` beside the instance's run (`run_number`), in a snapshot beside the start that wrote it. A session offset is comparable only
  within its session.
- The start counter (AIO-457) orders records and restarts, and is never the boot id.
- A point's value is tagged text with `unit` and `scale`. An enumeration is one snake_case word
  with a `CHECK`. A digest is a 32-byte `BLOB`. JSON holds only a whole document with its own
  schema, or a part of a revision's section.
- A file whose format Kelva defines is JSON, but for these kinds: JSON Lines for records written or read one at a
  time (audit export, start log, log records in a segment); CSV beside the JSON for a table that a spreadsheet or
  another system takes or gives; one self-contained HTML file for a report or a program that a person files or
  prints; Parquet for sealed history; SQLite for the stores, and the log store's own segments and indexes; an
  archive with a JSON manifest for several files in one; Markdown for text; plain text for one value, such as
  `ENGINE_PIN`. A format fixed by a tool or a system that is not ours stays as it is, and TOML and YAML are only for
  those. Plain JSON: no comments, a key that is there twice is refused, `null` is a wrong type and never a field
  left out, a mistake is named by its line, and by its key too unless it is one of syntax. Only the node file has
  `note` fields for a person's comments; the site directory and what goes into it refuse them
  (`data-and-service-patterns.md`, "File formats").
- At open the crate's exact `CREATE` text is compared with the store's, and any difference is a
  typed refusal before anything is written.
- From the tag of v0.5.3 to `v0.12` a pull request that changes a table which v0.5.3 has adds a line to
  `docs/layout-1-to-2.md`: what becomes of its old rows (`configuration-identity.md`, AIO-1167).
- A change, its journal entry and any outbox row it causes are one transaction. A change is
  stored, not stored or not known.
- A write that raises authority goes to equipment only if its change is stored. A release, an
  expiry or a stop never depends on storage: it goes ahead from memory and is recorded when
  storage returns (pattern 10). The trip of a stop switch waits for no disk at all. A release or an
  expiry that is alone, with no write under way, gives a slow disk just under 2 s at most; the last of
  many waits longer until AIO-1280 (v0.6).
- A journal body has at most 16,384 bytes and an entry at most 1,024 side subjects, checked before the
  transaction; more is refused with its change, and that is not a storage error. A kind that lowers
  authority has only bounded fields and no list: many ended claims are one entry each. If its entry is
  refused all the same, the release still goes to the equipment (AIO-611).
- Only `kelva-base` stamps an act (time, trust, start, boot, boot clock). A late entry keeps the stamp. It is
  late when a try to store it failed, or it waited behind one that had or for a writer that the store had not
  taken yet, not for a moment in a queue (AIO-621).
- The node's own acts name a node service: a code from the closed list in `kelva-base`, with its `sv_`
  id in `base_service`, which the start of the node gives. One that is no id refuses the
  start until AIO-1057. A supervised part has the part's code there.
- Error and reason codes are snake_case words of one shared enumeration, one word with no dot
  (`setting_fixed_floor`). Only names have dots: a setting's key, a journal kind, an operation.

## A new crate's first pull request

- The `//!` header names the design note and lists the crate's record kinds.
- Ports (the clock, the store, a sibling's trait) are taken at construction; no global state. The
  clock port decides ages, deadlines and leases; runtime timers only wait.
- Once the journal exists (AIO-611), every change someone else must see writes a journal kind with
  a schema.
- Every queue has a cap and a dropped count; every input is bounded before it is parsed.
- Tests on a simulated clock cover restart, a clock step, a full queue, a store of another shape and,
  where records are exported, the export round trip.
- A table that reaches a graph, an export or an agent names its term in its issue, and once the
  term ledger exists the term is in it. Kelva mints no term for a building concept; its own terms use
  `https://w3id.org/kelva/vocab#`.
