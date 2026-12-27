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
- The node file fills one row for each network, device, point, rule, rule input and setting, with the classes of the table
  in `configuration-identity.md`, "Sections of the site configuration". Every subsystem is built from the rows of the
  head, never from the file's copy of them. Only the node settings come from the file and, until each has its place
  in a revision, the allow list, the level table and the commands per minute (AIO-1029).
- Every class, owner and relation row is proposed, accepted, rejected or retired, in revisions too, with source and basis
  in words and no confidence score. What it says never changes. Only people decide (in bulk by template). A fact whose
  point is gone stays and counts for nothing: no fact refuses a start. Only accepted facts reach the binder, the graph or automation. Device profile and naming rule proposers and review by equipment
  arrive in v0.5.1, templates and bulk accept in v0.7.1; agents get vocabulary lookup, a proposal check
  (acceptance checks and SHACL as a dry run), a rule trial, a template fit and draft writes, all on
  the pinned pack (`device-onboarding.md`). The proposal check runs the acceptance checks, which decide,
  and where the graph is on validates a trial neighbourhood graph against the shapes as advice; it is
  bounded (500 facts, 2 s, 64 MiB with the copy, one at a time and 30 a minute per principal, two per
  node). Naming rules and templates in use live in the `model` section. A point with an accepted
  class needs an accepted owner to publish; a point with neither never blocks. A device's place is the model relation `device_place`.
- Edits happen in drafts; a publish makes a numbered revision with a digest, computes its impact,
  and never touches a running instance. A binding that a publish undercuts is marked, with every
  reason, until a new one is made ("When a binding needs rebinding"). The plan's token has a digest of them. The impact names alarm rules left without a point (AIO-986), through an interface
  this crate declares, `kelva-alarms` answers and `kelva-node` wires; a publish with no answer is
  refused. Bulk edit refuses alarm rule fields.
- A plan carries a digest of the draft's changes; a publish with another digest is refused. It does its work from one read
  before its turn to write, then only compares head, draft and newest binding, and writes. One plan or publish at a time in a node, 250 MB;
  publishes go before plans, and one that waits 8 s is refused as busy. Prepare asks all subsystems at once, 5 s in all; no
  answer is a refusal, a yes holds for one head only, and a second round asks again. Head and changes together have a
  limit on what they take in memory, worked out from the stored text before anything is built (AIO-725). A plan
  names the class of each row. An edit compares stored rows as text and never builds a section: 8 MB with what the call
  brings, two at a time; a published draft is held against its entry once for each reading (AIO-1096).
- The confirm window comes at v0.7 (AIO-1112, AIO-1113, then AIO-470). From v0.4 until then a plan with a reachability
  change has the finding `reachability_needs_confirm_window`, except that of the node file, and settings of this class are
  shown and cannot be changed (AIO-552).
- A draft with a reachability change holds nothing else, except in a revision of the node file, which waits for nothing.
  One is unconfirmed at a time; meanwhile every publish is also checked with the reverse change on top, one that
  changes its rows is refused, and so is one that gives the reverse change a finding it had not; no update runs. What
  was taken away since stays out of the reverse change. It is
  confirmed only once every subsystem that takes the changed rows runs it. A start undoes one that it finds: in memory
  first, then stored; no finding and no limit stops it. When the rows from before cannot come back, a new window begins
  and at its end the change stays (`model.revision.kept`). Adding or removing a provider, its mark, the
  remote ranges and removing an ACME server are of the class authority and never wait (AIO-1112).
- From v0.7 a publish goes through when all its findings are old ones. Old: the head has it too, it is on a row of a record
  that carries how people reach the node (where the record holds other fields too, such as the network row, it names a
  field of the class reachability), and the draft leaves that row, or the field that the finding names, as it is.
  A finding that rests on several fields names none. A rule that such a row keeps from being checked is a finding.
  Any finding on a grant, role, owner, point or budget still refuses. Two are the same by their full names, and counted.
  The token names a digest of the old ones; any difference is planned again (AIO-1112).
- A subsystem that cannot take a revision stays on the one before and says so; at a start it may go back to it. One that
  decides who may do what never goes back: it stays without a revision and gives nobody anything (AIO-733). One that hangs
  keeps the head it was given, and new heads go on without it. Until AIO-1116 (v0.4) it refuses every publish. From
  then on a publish waits for it as before during its first 60 s of silence, in prepare or while it takes a revision. After
  that it has a gap and is neither asked nor waited for; the plan and the answer name it. Only a change of a record that it
  decides rights by is then still refused, at once.
- A rollback is a draft against the head: rows changed since are left out and named, and so is what only gives authority
  back. An older draft, or an apply by the base revision of its manifest, that would give it back or undo a later change
  of authority has a finding (AIO-1091). A draft that is still being filled has a
  mark, a finding until the last call takes it away; a failed call discards it (AIO-734, AIO-468). The entry that opens a
  rollback names the revisions that it reverses.
- From v0.4 an act that only takes authority away (AIO-1091) is checked in memory, counts, is stored as a waiting row, then
  is published as a revision of its own, without prepare (AIO-1131); no place, finding, damage or full disk refuses it. It only takes
  out rows or the remote flag. Each record and field declares whether that only takes away; there is no default. No rule of
  the whole site may turn such an act into a finding. Each head is given out with the waiting acts on top.
  The list in memory (`kelva-base`) counts against every revision until the act is published, then against older ones.
  A start that can read neither the waiting rows nor their journal entries gives nobody anything.
- Vocabulary: Brick plus the named extension classes in open-control-ontology, as one compiled-in
  pack fixed by the engine and library pins.
- A site type (v0.7.1, AIO-1185) is the site's own name under exactly one released class. A row that
  names a type always holds that class as an accepted one too, checked at acceptance and at publish.
  The binder request, rules and sequences read released classes only and never see a type or a
  subclass statement; nor does any reader outside the note's short list. Only a person accepts a type or
  its place on a unit.
- A site tag is declared before it is used (v0.7.1, AIO-1186): one spelling, set kinds and values. It
  never drives binding. A type or tag change that moves something in an alarm scope or a schedule target
  is a binding basis change, in a grant's scope (tags only) an authority change; the plan names it.
- A tenant is a record with dated spaces and dated meter shares (v0.16, AIO-925), not a site tag: one tenant
  or *vacant* per space at a time, inherited from the space above unless a row says otherwise; shares
  of a meter never above 100 %; “none recorded” instead of a guess; never in the graph, the Haystack
  view or the Turtle export.
- Tenants, tenancies and shares are operated records, never in a site revision, its difference or its
  export without Read tenant records. A save is previewed, takes effect at once and marks the
  after-hours records it touches; a person confirms them. The model asks through an interface that
  `kelva-node` wires to the schedule service, and refuses the save if no answer comes; `kelva-model`
  never depends on `kelva-schedules`.
- A tenant's name and reference are personal data (it may be a sole trader) and can be erased in every
  version. Changes need Tenant work. No agent holds either right, and no agent tool returns tenants.
- Haystack tags are evidence in and a generated view out. The view is also served read only to
  Haystack clients from v0.17 Integrate (AIO-531); it shows accepted facts only, never site types or site tags.
  The Turtle export of a revision is on neither query path: written on first request after a
  publish into the cache directory, never backed up, removed at the next publish or node update;
  the last revision that passed its check keeps its file until a newer one passes.
- Generated output is deterministic: the same revision gives the same bytes and digest.
- Attached files (photos, documents, floor plan images, controller files) are files named by
  SHA-256 under the files directory plus an attachment row (`at_`) that names its record; the record
  never names the file, except that a floor plan revision names its image's digest and a site setting
  names the firm's logo. The bytes are on disk before the row commits. An image is decoded and written again in the limited child process and
  only that image is kept; a PDF is never parsed.
  A full file store refuses the file, never the record, and deletes nothing to make room. A removal
  takes a reason, commits the row, then deletes the bytes when no other present or replaced attachment
  names them. After a sign-off only an owner administrator who is vouched for removes a file
  (`access_not_vouched_for`). Only a person in a session adds or removes a file or reads its bytes;
  every token is refused. A key sent again with other bytes or other query fields is a different body. The driver never writes the store: the device action that asked does.
- From v0.10 a unit's values are rows on equipment: name, value with unit and limits, source, proposed or
  accepted, confirmed or assumed, at most 64. While a deployment in shadow or active reads one, a publish that
  removes or renames it, changes kind or unit, unaccepts it or moves its limits outside the input's is refused.
  Class read behaviour, so never an agent's; an assumed one for an active deployment also needs Promote (`engineering-workflows.md`, "Values for each unit", AIO-1069).
- Company records (`co_`, v0.9, AIO-984) live here; the name is kept apart so it can be erased, and none of
  it reaches the graph. Records and whose company is whose are Authority changes (`alarm-handling.md`,
  "Companies"). A company is not a tenant.
