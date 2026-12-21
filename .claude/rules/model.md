---
paths:
  - "crates/kelva-model/**"
---

# kelva-model: the site model

Source: [`docs/design/site-model.md`](../../docs/design/site-model.md) (AIO-9),
[`file-store.md`](../../docs/design/file-store.md) (AIO-979),
[`configuration-identity.md`](../../docs/design/configuration-identity.md) (AIO-17) and the owner
decisions recorded on them. If a rule here disagrees with a note or a later decision, the note
wins: tell the lead so this file is corrected.

- Ids are a type prefix plus a ULID (`st_`, `bd_`, `sp_`, `eq_`, `gr_`, `pt_`, and the AIO-17
  register for the rest), never derived from a name and never reused. The id type and the register
  live in `kelva-base`; this crate uses them. IRIs are
  `urn:kelva:<site>:<id>`. Display paths are labels only.
- Typed SQLite tables are the working store. The Brick graph is generated from them on each publish,
  loaded into Oxigraph with no reasoner, inverse edges written, and never edited directly.
- Oxigraph is the in-memory store (default features off, no RocksDB). Shifty (crates `shifty-engine` and
  `shifty-parse`, never the unrelated crate `shifty`) validates the generated
  graph at publish and imported models, off the frame thread and bounded; a failing graph keeps the
  previous revision serving. Oxigraph's version is the one the Shifty release names.
- Every class, owner and relation row is proposed or accepted, with its source and basis in words
  and no confidence score. Only people accept (in bulk by template). Only accepted facts reach the
  binder, the graph or automation. Device profile and naming rule proposers and review by equipment
  arrive in v0.5, templates and bulk accept in v0.7; agents get vocabulary lookup, a proposal check
  (acceptance checks and SHACL as a dry run), a rule trial, a template fit and draft writes, all on
  the pinned pack (`device-onboarding.md`). The proposal check runs the acceptance checks, which decide,
  and where the graph is on validates a trial neighbourhood graph against the shapes as advice; it is
  bounded (500 facts, 2 s, 64 MiB with the copy, one at a time and 30 a minute per principal, two per
  node). Naming rules and templates in use live in the `model` section. A point with an accepted
  class needs an accepted owner to publish; a point with neither never blocks. A device's place is the model relation `device_place`.
- Edits happen in drafts; a publish makes a numbered revision with a digest, computes its impact,
  and never touches a running instance. A binding that a publish undercuts is marked as needing
  rebinding.
- Vocabulary: Brick plus the named extension classes in open-control-ontology, as one compiled-in
  pack fixed by the engine and library pins. There are no site-defined classes; site tags are free
  key and value pairs that never drive binding.
- Haystack tags are evidence in and a generated view out. The view is also served read only to
  Haystack clients from v0.8 Operate (AIO-531); it shows accepted facts only, never site tags.
  The Turtle export of a revision is on neither query path: written on first request after a
  publish into the cache directory, never backed up, removed at the next publish or node update;
  the last revision that passed its check keeps its file until a newer one passes.
- Generated output is deterministic: the same revision gives the same bytes and digest.
- Attached files (photos, documents, floor plan images, controller backup files) are files named by
  SHA-256 under the files directory plus an attachment row (`at_`) that names its record; the record
  never names the file. The bytes are on disk before the row commits. An image is decoded and
  written again in the limited child process and only that image is kept; a PDF is never parsed.
  A full file store refuses the file, never the record, and deletes nothing to make room. A removal
  takes a reason, deletes the bytes when no other attachment names them, and keeps the row.
