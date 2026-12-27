# Kelva internal data schema and service patterns

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request.

Accepted by the owner on 2026-12-19. Design only: nothing here is built or measured.

**Since acceptance.** The branches this note cites (AIO-68, AIO-70) have merged, and the shared store opener it proposes is now in `kelva-base` behind the feature `store` (kelva pull request 38). Where a sentence below says “on the branch”, “in progress” or “moves to `kelva-base`”, read it as done. The build lead’s review of 20 December corrected this file against the built code: the primary id convention, the start counter and the boot id, the error codes, the value of a point and the clock rule. The proposals marked “Proposed” below (the identity rule, the 50 ms lock budget, the journal envelope, the caps of a journal entry and the others) are adopted as the design lead’s call and change by pull request; D14 is decided.

## Summary and recommendation

Kelva’s data design is already decided, but it is spread across 21 accepted notes. This note gathers it into one map, adds the rules no single note owns, and fixes the points where the notes and the open issues disagree. It is written before the first SQLite table lands (AIO-70 has since merged; AIO-79 and AIO-110 follow at v0.2), so each service starts from the same pattern.

It decides nothing an accepted note decided. Where it proposes, it says so. Status: design only, nothing built or measured.

1. **Seven homes of data, each with one job.** The node settings file, the node store, the history store, the log store, the file store, memory, and files written out (exports, bundles, snapshot memory tier). Every table belongs to one home and one crate.
2. **Eight record kinds.** Every table is one of: entity, content revision, operated record, ledger record, append-only log, queue, derived, runtime. The kind fixes its identity, whether it may change, whether it may be deleted, how it is journaled and where it is exported. A new table picks its kind first.
3. **One identity rule.** Mint a prefix id for anything another crate, the API or the journal names. A row reached only through its parent is keyed by parent id and ordinal. Immutable content is named by its SHA-256. Some records in the notes had no rule; the note proposes a prefix for most of them and keys the rest by parent or digest.
4. **Node store conventions** that every crate follows: one SQLite file, a connection per crate, table names prefixed by crate, strict tables, ids as text, units in column names, enumerations as one word shared with the API, immediate transactions, full durability, short write transactions, and a shape check that refuses a store of another layout. The first table (AIO-70) already does most of this; the note makes it the rule and moves the opener to `kelva-base`.
5. **One journal envelope.** AIO-79’s entry and AIO-17’s audit envelope differ today. One merged envelope, appended through the caller’s own transaction.
6. **Service patterns,** most already visible in the merged code: ports given at construction, a synchronous core that takes time as an argument, one-way handles, one owner per fact, bounded queues that drop and count, typed refusals, a common prepare and apply contract for configuration, and every service a supervised child.
7. **Ontology alignment by a term ledger.** Every IRI the node writes into a graph, an export or an API resource is listed in one checked-in file and checked by the gate against the pinned vocabulary. The per-revision model graph stays model-only. Operations facts (cases, claims, schedules, programs) are exported as an as-of snapshot, because they are not revisioned.
8. **Two asks of the ontology** come out of the check: a fault case should cite the engine version beside the content id (#43), and a command claim needs an outcome for a write that got no answer (#44).

The one owner question, the namespace for Kelva’s own terms (AIO-281), is decided: `https://w3id.org/kelva/vocab#` (owner, 2026-12-19). Everything else is a design-lead call that the build lead can change by pull request.

## Where data lives

The node keeps its data in seven homes. Each has one job, one writer pattern and one place in the backup, and every table names its home and its owning crate. The last column names the note that settles each; this note only lists them side by side.

| Home | Holds | Written by | Survives | In the site export | In the bundle | Settled in |
| --- | --- | --- | --- | --- | --- | --- |
| Node settings file | One small JSON file per box (“File formats”): data directory, listeners, interfaces, certificate paths, log level. In v0.1 it also names the points and bindings, until the site model takes them | The box’s administrator, checked by `kelva-node --check` | Everything; read at start | No | Reference copy | AIO-17 |
| Node store | One SQLite file: every crate’s configured and operated tables, the claim ledger, the journal, the secrets table, flash-tier snapshots | Each crate through its own connection, its own tables only | Power cut, from the last committed transaction | Configured and operated rows, as canonical JSON | Yes, by SQLite online backup; snapshots left out | AIO-17, AIO-79, loose ends (AIO-180), the build lead’s answers (D1) |
| History store | A second SQLite file (compressed batches of the newest samples, series, epochs, segment manifest), plus sealed Parquet day files and rollups | `kelva-history`, one writer thread | Power cut; the gap is written down at start | No | A full bundle holds it with its files; a configuration bundle holds the manifest alone | AIO-55 |
| Log store | Compressed segments of the node log with their indexes under `/var/lib/kelva/logs/`, bounded by age, size and a daily write share | The log writer, one thread | Power cut, from the last flushed segment | No | No; the support bundle carries 7 days, cleaned | [logging.md](logging.md), AIO-796 |
| File store | Photos, documents, floor plan images and controller files under `/var/lib/kelva/files/`, each named by its SHA-256. What a file is and which record it belongs to is an attachment row in the node store | `kelva-model`, from one place | Power cut: a file is on disk before the row that names it | Floor plan images only | Full bundle, new files by digest between whole ones; the configuration bundle carries the rows and the floor plan images | [file-store.md](file-store.md), AIO-979 |
| Memory | Latest values, instance state, sample stream, alarm evaluation state, open streams | The one owner of each (the intake for latest values, the scan thread for an instance) | Nothing; rebuilt from the stores and fresh samples | No | No | AIO-8, AIO-7 |
| Files written out | Site directory exports, bundles, audit exports, support bundles, snapshot memory tier under `/run/kelva` | The `kelva` tool and the node, on request or on schedule | Depends: `/run` dies with the machine | They are the export | The bundle is one | AIO-17, AIO-177, AIO-393 |

Two things follow for every service:

- **History is never in the node store, and control state is never in the history store.** History load and disk use cannot reach the ledger or the journal. A service that wants a value over time reads history; it does not keep its own series.
- **The graph is not a home.** Oxigraph holds a graph generated from node store tables on each publish and rebuilt at start (AIO-9). Nothing is written to it except by the generator, and nothing reads a fact from it that the tables do not hold.

## Record kinds

Every table in the node is one of eight kinds, and the kind decides most of its design. The notes already use all eight without naming them; naming them lets a new service, a reviewer and the export code apply one rule per kind instead of re-deriving it per table. Proposed.

| Kind | What it is | Identity | May it change? | Deleted? | Journal | Export and bundle | Examples |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Entity | A thing in the world or one a person creates | Minted prefix id | Only through a site revision (configured fields) | Never: retired, keeps its id | The publish that changed it | Site export and bundle | site, equipment, point, device, network, person, agent, grant, alarm class |
| Content revision | An immutable version of a document | SHA-256 of canonical bytes, or a minted id where the content is assembled (binding revision `bn_`) | Never; a change is a new revision | Never | Its admission or save | Bundle; site export where the owning section is exported | site revision, program revision, binding revision, schedule and calendar revision, floor plan revision |
| Operated record | A value people change in daily work, under a right | The entity it belongs to, plus a per-record revision number | Directly, by a person with the right; never moves a site revision | Never; each change keeps the earlier version | Every change | Export and bundle; `apply` never overwrites it unless named | schedule content, alarm rules and routes, recording policy, snoozes and exclusions, node-held defaults |
| Ledger record | A state machine with an owner and an end | Minted prefix id | Only by named transitions | Never: ended with a cause, which may be the end state itself | Every transition, in the same transaction | Bundle only | claim, alarm occurrence, fault case, deployment mode, work item, proposal, demand event, attachment |
| Append-only log | Facts that happened | Sequence number, or parent id and ordinal | Never | Only by a retention rule a person writes | It is the journal, or is cited by a journal entry | Bundle; audit export | journal, deployment record, checkout record, discovery record, delivery attempt, case notes |
| Queue | Work not yet done, with a cursor | Parent id and sequence | Consumed in order | Delivered items may be pruned; the attempt log stays | Outcome of each delivery | Bundle (a restore resumes) | outbox per destination, history `log_cursor`, reader cursors, `model_applied` (where each subsystem stands in the stream of site revisions, and the one it can go back to after a restart; not journaled) |
| Derived | Computed from other tables | Its source’s keys | Rebuilt, never edited | Freely; rebuilt | No | Never | generated graph, class closure, rollups, applicability table, full-text index, resolved schedule targets |
| Runtime | State that means nothing after a restart | Its owner’s key | Constantly | With the process | Only its consequences | Never | latest values, instance state, open streams, evaluator timers |

Three rules hold across kinds:

1. **Configured, operated and runtime are never mixed in one row.** A deployment’s mode is configured, its instance state is runtime, and its promotions are a log: three tables, not three columns of one (decided in the data flow review; AIO-31 text loses to it).
2. **Nothing of the first five kinds is ever deleted by the node.** A row ends, retires or is superseded with a cause. This is what lets the journal and the history store cite any id forever, and it is the shape the regulated-site audit asks for. The exceptions, each a person’s act or a stated retention rule, and each an audit record or an entry of the log it shortens: a tenant’s name and reference, and a company’s name, are blanked in every version when they are erased; the occupant reference on a request or a comfort call is blanked after 13 months; a comfort call’s caller text is blanked after its retention, 1 year by default; after-hours use records may be pruned after an export, as the audit trail may; the bytes of an attached file may be removed, while its row and digest stay ([file-store.md](file-store.md), “Removing a file”); and a passage in the free words of a savings study may be blanked in every revision ([energy-baselines.md](energy-baselines.md), “No tenant in the words”); a fault case keeps the logic snapshots of its first episode and its 15 most recent ones; and a program’s layout record keeps its last save only ([graph-views.md](graph-views.md)).
3. **A derived table can be dropped and rebuilt at start without loss.** If rebuilding needs something not in the store, the table is not derived and must be stored as one of the other kinds.

A new table’s issue names its kind. A reviewer then checks the eight columns above instead of reading the design afresh.

## Identity

The id rules of AIO-17 stand: a prefix and a ULID, never derived, never reused, one id in every surface. What no note says is which records get a minted id at all. The register in `kelva-base` is the list of kinds; the notes name more records, with no rule for them.

**The rule (proposed).** Pick the first that fits:

1. **Immutable content** is named by the SHA-256 of its canonical bytes, except where the content is assembled from parts and needs an id that other records cite before it is complete (the binding revision `bn_`): a program revision, the parts of a site revision’s sections, a bundle, a report, a factor set, a sealed history file.
2. **Anything another crate, the API, a URL, an export or the journal names** gets a minted prefix id, registered in `kelva-base` by the issue that builds it.
3. **A row reached only through its parent** is keyed by the parent’s id and an ordinal (`fc_…/3` for a case’s third episode). It is shown that way in the API and the journal, and gets no prefix.
4. **A surrogate integer key** is allowed inside one crate’s own tables when size matters (the history store’s series number). It never leaves the crate: the API, the journal and every file use the id.

**Records the notes name without a prefix,** with the proposed answer. Each prefix is added by the issue that builds the record, not in advance.

| Record | Note | Named by others? | Proposal |
| --- | --- | --- | --- |
| Device profile | AIO-8 | Devices that use it, API, journal, site directory | Mint a prefix of its own, registered by AIO-1330. An entry is reached only through its profile and is `<profile>/n` |
| Alarm occurrence | AIO-10, alarm handling | Ack, notes, owner, notifications, journal | Mint `ao_` |
| Commissioning job | AIO-176 | Checkout records, test plan, route override, package | Mint `cj_` |
| Job (long work: a survey, capture, replay, trial or export) | [agent-tools.md](agent-tools.md) (AIO-932) | API, event stream, journal, the proposal or case that cites it | Mint `jb_`. A ledger record in the node store, in `kelva-base` beside the journal; its progress stays in memory |
| Remark, look-again (what an agent wants a person to know, and what it will come back to) | [assistant-and-operator.md](assistant-and-operator.md) (AIO-1253) | API, event stream, journal, notifications | Mint `rk_`, `la_`. Ledger records in `kelva-base` beside the journal |
| Point checkout record (a test write) | AIO-176, AIO-185 | Readiness board, qualification gate, package | Mint `ck_` |
| Sensor check | AIO-929 | Readiness board, package, visit report; never the qualification gate | Mint `sk_` |
| Functional test run | AIO-176 | Package, readiness board, API | Mint `tr_` |
| Notification destination (webhook or mail endpoint) | AIO-10, notifications | Routes, outbox, journal | Mint `ds_` |
| Rota | Notifications | Routes, contact plans | Mint `ro_` |
| Session | AIO-17 | Journal envelope, sign-out, audit | Mint `ss_` |
| Floor plan | AIO-175, AIO-227 | Pages, markers, export | Mint `fp_` |
| Attachment (a photo or a document on a record) | AIO-979 | Pages, package, journal | Mint `at_` |
| Saved view | AIO-175, AIO-224 | URLs, sharing | Mint `vw_` |
| Tenant | Site model (AIO-925) | After-hours records, API, export | Mint `te_` |
| After-hours use record | Schedules and calendars (AIO-926) | API, export, journal | Mint `ah_` |
| Occupant request | [after-hours-requests.md](after-hours-requests.md) (AIO-159) | API, event stream, journal, after-hours use records | Mint `oq_` |
| Comfort call | [occupant-services.md](occupant-services.md) (AIO-1251) | API, event stream, journal, work items | Mint `cc_` |
| Savings study | [energy-baselines.md](energy-baselines.md) (AIO-1002) | API, report, journal | Mint `es_`; its baseline revisions are `es_…/b/n`, its month results `es_…/m/<month>/n` and its adjustments `es_…/a/n` |
| Import of a utility file or bills | [energy-baselines.md](energy-baselines.md) (AIO-1003) | Study, API, journal | Mint `im_` |
| Fault episode | AIO-16 | Only through its case | `fc_…/n` |
| Waiver, sign-off, trend review | AIO-176, AIO-1082 | Only through its commissioning job | `cj_…/n` |
| Commissioning finding | [engineering-workflows.md](engineering-workflows.md) (AIO-1070) | Job, worklist, work items, package, API, journal | Mint `fd_` |
| Pattern | [engineering-workflows.md](engineering-workflows.md) (AIO-1076) | Palette, layout record, site directory | Mint `pn_` |
| Roll out | [engineering-workflows.md](engineering-workflows.md) (AIO-1072) | Deployment records, API, journal | Mint `ru_` |
| Contact method | Notifications | Only through its person; the journal names it this way | `us_…/n` |
| Company | Alarm handling, “Companies” (AIO-984) | People, destinations, work items, site summary | Mint `co_` |
| Bundle, report, factor set, traffic capture | AIO-17, AIO-225, AIO-334, toolbox | By digest; a closed month’s site summary is also found by its month (AIO-946) | SHA-256 |

Check before minting: `ao`, `cj`, `jb`, `ck`, `sk`, `tr`, `ds`, `ro`, `ss`, `fp`, `at`, `vw`, `te`, `ah`, `oq`, `co`, `cc`, `es`, `im`, `fd`, `pn`, `ru`, `rk` and `la` collide with no registered prefix today.

**Two wording fixes.** The sequence deployment note calls the program and deployment ids “node-local”; they are the registered `pg_` and `dp_`. The journal's table is `base_journal`, as the store conventions below ask; the alarms note called it `event` until 2026-12-22. The first goes to the docs sweep, not a decision.

## Node store conventions

The settled base (the design lead’s answers to the build lead, 2026-12-19, D1): one SQLite file, a connection per crate, each crate writes only its own tables, the same open settings everywhere, table names prefixed by crate, no foreign key across crates, and before the first candidate of v0.12 a changed table means a recreated store. The one opener for all crates is in `kelva-base` (AIO-79). It opens the store with every setting below and refuses a table of another shape. A fault event is an entry of the journal, `faults.rule.answered`, and has no table of its own. `faults_newest_event` has one small row for each rule and equipment, which names the newest event, so that a second try stores nothing twice (AIO-621).

### Opening the file

| Setting | Value | Why |
| --- | --- | --- |
| `journal_mode` | `WAL` | Readers never block the writer; many crates read while one writes |
| `synchronous` | `FULL` | In WAL mode `NORMAL` can lose the last commits on a power cut. A claim must be durable before any device traffic (AIO-15 step 7), so the node store pays one sync per commit. The history store has the same setting: with `NORMAL` a power cut can take back batches already committed, and the histories note promises to lose at most one (AIO-1041) |
| `foreign_keys` | `ON` | Off by default and per connection, so it is set on every open |
| `busy_timeout` | What is left of the writer's limit when its turn comes, 5 s at most | A writer waits for the lock instead of failing. One limit covers the wait for the turn and for the lock (“One writer per crate, short transactions”); past it the change is refused with a typed error, and a health event says so |
| `application_id` | One fixed Kelva number | `Store::open` in `kelva-base` refuses a file that is not a Kelva store |
| Transactions that write | `BEGIN IMMEDIATE` | Takes the write lock at the start. A deferred transaction that reads and then writes can fail in WAL mode in a way the busy timeout does not retry |
| Tables | `STRICT` | A column holds only its declared type |
| `trusted_schema`, defensive mode | `OFF`, on | A restored bundle is a database file from outside. Its schema may call only the functions that SQLite marks harmless, and no statement may write the schema table or a page of the file directly |
| Triggers and views | None of ours; switched off in SQLite from AIO-1054 (v0.5.2, before a bundle can be restored) | A trigger on a table of ours is another shape, and the start is refused. Any other is never run, because no statement of ours touches its table |
| SQLite itself | The one copy bundled with `rusqlite`, at the version in `Cargo.lock`, never older than 3.51.3 | Every box and the bench run the same SQLite. Versions 3.7.0 to 3.51.2 can corrupt a WAL file when two connections write or checkpoint at one instant, and one connection a crate is that case. A test in `kelva-base` refuses an older library |
| The database file, its `-wal` and its `-shm` | Opened only through SQLite inside the node's process, with one exception: to count what is written, the store reads the header of the `-wal` when it opens, after a commit and around a checkpoint, because SQLite does not say when the log begins anew, and the length of that file after a checkpoint that failed and when the store closes, where SQLite cannot give the number of pages (AIO-394). SQLite holds its locks on the other two files and never on that one. A copy of a store that is open, for a bundle or the updater's preflight, is made only by SQLite's backup call | Closing any other handle on a file drops the locks SQLite holds on it, and a plain copy can miss what is still in the log |
| A database that is missing or has 0 bytes, beside a `-wal` that is longer than its header of 32 bytes | Refused before anything is opened or made, by each way to open a SQLite file of the node, for reading too (design lead, 2026-12-25, AIO-1265, v0.5.2). A file that cannot be looked at counts as there, and behind a link the look goes to where SQLite puts the log. Nothing is altered | SQLite takes such a database for a new one and deletes the log (tried, 3.55.0). The log can have open claims that nobody would then know of |
| A node store that is missing, has 0 bytes or is a new database (no table, and not the node's `application_id`), beside its mark | Refused, whatever the log is, and nothing is written (design lead, 2026-12-26, AIO-1265, v0.5.2). The mark is an empty file with the real path of the database and `.begun` after it, such as `node.db.begun`. Only a start of the node writes it: after the commit that gives the file the node's `application_id`, and before the tables are made. So the node's own store without tables is a first start that was cut short, and it goes on. A start that finds a store without a mark writes one. When it cannot, it is refused as long as the store has no table. A store with tables goes on with a WARN line, because its claims have to be released, and the next start tries again. The mark and its folder are synced before the tables are made. A store that has no mark yet, after that WARN or before the first start of a restored copy, is not protected: if it is lost whole, the next start begins a new one and says so in the log. The same holds when the `path` or a link now leads to another folder. A connection that only reads looks for the mark too. The history file has none: it holds no claims | A node whose database file is emptied while it runs can clear its log later as well (seen in a review). Nothing else then shows that there was a store, and the next start would begin a new one without its open claims. A person begins anew by moving the mark aside with the rest of the store, or the folder as a whole |
| A `-wal` beside a database of another moment, or a log that was taken away after a kill | Neither file tells, so no start refuses it. Neither says which other one it belongs to: SQLite takes the log for its own, shows the rows of the wrong one, and its integrity check finds nothing (tried, 3.55.0). A database without its log looks like one that was closed in order, and what only the log had is gone, open claims too. So the log and the database are only ever moved together: by the restore and the move to v0.12 as whole directories ([configuration-identity.md](configuration-identity.md), “The last step of a restore on a stopped node”), and by a person as the guide says | A check that finds some of these cases would be taken for one that finds all |

### Why SQLite, and what would change that

Decided by the owner on 2026-12-22 (AIO-1041): SQLite stays the node's database for the long term. Every candidate but DuckDB ran the same durable change (a claim, its journal entry and an outbox row) on an x86-64 cloud machine. The other claims are their authors' own, read on 2026-12-22: [SQLite's support to 2050](https://sqlite.org/lts.html), [Turso's state](https://github.com/tursodatabase/turso), [Fjall's plans](https://fjall-rs.github.io/post/fjall-3/) and [DuckDB's releases](https://duckdb.org/2026/10/21/announcing-duckdb-200).

| Candidate | Typical and 99th percentile | Memory | Written a change | Why, or why not |
| --- | --- | --- | --- | --- |
| SQLite 3.55 | 0.15 and 3.9 ms | 7 MB | 27 KB | Kept: constraints, SQL, online backup, a file format its authors keep readable, and support planned to 2050 |
| Turso 0.8.4, SQLite rewritten in Rust | 0.76 and 4.2 ms | 60 MB | 31 KB | Not yet 1.0, and its authors advise independent backups until then. It uses the same file format, so a later move stays possible |
| redb 5.0 | 0.65 and 5.7 ms | 160 MB | 64 KB | A key-value store: constraints, indexes and queries would be ours to write |
| Fjall 3.1 | 0.08 and 3.1 ms | 183 MB | 1.7 KB before compaction | The same, and its author expects feature work to wind down |
| DuckDB 2.0 | not run | not run | not run | Built for large scans, not small durable changes, and a library of 69 MB |

The owner looks at it again after Turso's 1.0. The design lead adds: after about a year of production use of that release, and also when a second process must write to the node store, or when a standby pair needs its changes copied. At the edge budget of 100 MB a day, 27 KB a change is about 3,700 changes, and one secondary index on the journal was 10 KB of it: a new index on a table that is written often gives its reason in the issue that adds it.

### One writer per crate, short transactions

- Each service part that writes has one write connection of its own, also in a core crate, as the state writer has. The core parts of a crate may have more than one. The writes of each connection go one at a time through its `Writer`; `Writer::change` is synchronous, and each crate decides on what thread it runs (the ledger uses a blocking task, the fault recorder its own thread behind a bounded queue). Readers use their own connections. No scan thread, driver I/O task or API request handler touches the disk directly (the runtime’s state writer is the model).
- SQLite allows one writer at a time in the whole file. So a long transaction in any crate delays a person’s override in another. Proposed bound: a write transaction holds the lock for at most 50 ms at the design load. Bulk work that need not be atomic (a scan import, a history import, a journal export) commits in chunks. A site publish writes its new parts in chunks first, and only its last, short transaction must be atomic ([configuration-identity.md](configuration-identity.md), “Site revisions”). Its lock time is measured again in AIO-1314, that of the typed tables it fills in AIO-706, and the claim commit latency beside it in the boundary runs (B7). Measured in AIO-110, with whole documents and before the parts: at 5,000 points, with a `drivers` document of 1.5 MB and a `model` document of 1.1 MB, a publish that writes one or both anew and checks the rest held the lock for 11 to 12 ms in the median and 33 ms at most, over 50 publishes of each kind in a release build on an Apple M5 laptop with macOS 27.3, `synchronous = FULL` and the drive's own cache written out each time. The edge class, whose processor and flash are much slower, is not measured yet: the run on the edge stand-in (AIO-400, v0.6) gives a first figure, marked “stand-in”, and the run on the edge reference box, once the bench has it, is the proof (AIO-200; holds no tag).
- **Writers take turns** (AIO-1041). SQLite does not queue its writers: one that finds the lock taken sleeps and tries again, and can lose every time to a job that commits chunk after chunk. Measured with three such jobs holding the lock 20 ms at a time, a small change waited 0.9 to 2.3 s at the 99th percentile. So `Store` keeps one queue for its writers, and `Writer::change` takes its turn there before `BEGIN IMMEDIATE`. In the same test one queue in order of arrival, behind all three jobs, gave 97 to 124 ms; with the small change in a lane that goes first, as below, it was 21 to 27 ms, about one turn. The rules:
  - Two lanes: the command lane, for what `kelva-points` stores (claims and stop switches), and one for every other crate. The lane is chosen when the writer is opened, and no other crate opens one in the command lane. Each lane is served in the order of arrival. The command lane goes first, but after eight command changes in a row a waiting change of the other lane has its turn.
  - A turn is one transaction. It ends when the transaction does, a panic or an interrupt included, and a job that commits in chunks goes to the back of its lane after each.
  - A change has one limit for everything it waits for: its turn, then the lock. It is set when the writer is opened, and what is left of it when the turn comes is SQLite's busy timeout for that change. It is 5 s and never more. The command lane's is 800 ms, so a wait there ends as busy before the one second after which the ledger stops waiting for the disk and answers “not known”. Past the limit the change leaves the queue and is refused with the typed busy error, with nothing written.
  - A refused wait says nothing about the disk. The ledger takes the next change at once and starts no pause.
  - The 2 s guard is for the change of a service. It counts from when the change has the lock, never the wait, and ends before the commit begins. A slow change of a core part is told and not interrupted ([`supervision-recovery.md`](supervision-recovery.md), “The supervisor”; AIO-540).
  - Reads take no turn. The lock itself is waited for only when a writer outside the process has it, such as an offline command.
  - The queue reports its longest wait for each lane to the resource meter (AIO-394).
- **An I/O error ends the connection** (AIO-1041). This is SQLite's `SQLITE_IOERR`, any extended code, in a statement, the commit or a checkpoint.
  - An error before the last step of a change leaves it “not stored”; in the last step it is “not known”. An error of a checkpoint ends the checkpoint's own connection and changes nothing for any change: those are stored. The next checkpoint copies the same pages again.
  - The `Writer` opens the new connection itself, at its next change or read, and compares the tables again. If that fails, it tries again no sooner than 1 s later, doubling to 60 s. Until then its changes and reads are refused with a typed error, and the store's health condition stands. Two writers have an exception at a stop, because they have no later try: the event recorder (AIO-540) and the journal's last entries (AIO-1110). Their last act asks the disk whatever the pause says.
  - The crate keeps the duty it has after every “not known”: its second try looks for the change first, inside the new one. That try is safe because SQLite counts a change in the log's index only after its sync, so one whose sync failed is written again and not trusted. A new connection does not make the system's page cache honest: what a failing disk did to older pages is for the daily check to find.
  - A full disk does not end the connection. SQLite has rolled the change back and the connection is sound. It has the outcomes of an I/O error: “not stored” before the last step, “not known” in it. If it stops a checkpoint, the change before it is stored, and the checkpoint is tried again after the next commit.
- **The store runs the checkpoint itself,** on a connection and a thread of its own, once the log has 1,000 pages. SQLite's automatic one is off, because SQLite drops its error: nobody would learn of a failed sync there, and the log would grow in silence. The history store's file does the same.
  - It is passive: it takes no write lock and, below the bound in the next point, no turn, so no change waits for it. Measured by the build lead on SQLite 3.55.0, another connection made 6,200 commits while one ran, the slowest in 1.75 ms.
  - One runs at a time, and the 2 s guard does not apply, because SQLite forgets all the work of an interrupted one: on a slow disk it would never finish, and the log would grow without end. If the log still has 1,000 pages at the next commit after one has ended, another starts.
  - **The log stays below 30,000 pages, about 120 MB, on a disk that is quick enough for the turn described here and while no read transaction is open for longer than 50 ms,** also while a job commits chunk after chunk without a pause (design lead, 2026-12-23, AIO-1095, v0.3). SQLite begins the log anew only when all of it has been copied, and a checkpoint without a turn always ends a little behind such a job: in a first trial with three of them the log grew to about 5 GB in 15 s. So when a checkpoint has ended and the log still has 10,000 pages (about 40 MB) or more, the checkpointer takes one turn in the lane that is not the commands' and runs a second one in it. To close only that lane, so that commands go on meanwhile, did not hold the log. The second one is of SQLite's kind `RESTART` (design lead, 2026-12-27), because a passive one stops at the first page that a reader still needs: with ordinary reads of 5 ms the log grew to 3.1 GB in 12 s in a second trial.
  - **How long a read may be** (design lead, 2026-12-27). `RESTART` has to wait for the readers that are there, once before it copies the last pages and once after. The checkpointer asks for it again and again, 2 ms apart, for 200 ms in one turn at most. So a read transaction of the node is open for at most 50 ms, and a job that reads more reads in steps of at most 50 ms, each a read transaction of its own. A plan and a publish read in such steps too, and compare the numbers of head and draft at the end (AIO-1314, v0.3). Until then one of them can take the log past its bound. In the second trial, with one and with four readers that read without a pause, the log stayed at 105 to 112 MB with reads of 5 and of 50 ms, and a command waited at most 149 ms. With reads of 75 ms and more it reached 1.3 to 2.6 GB within 8 s in most runs. Each turn that is missed costs about 250 MB, so a read that is open for longer than 50 ms can take the log past its bound. Up to 5 s only the length of the log shows that; the point on that length, below, says what follows, and what is said of a read that is open for longer.
  - One turn follows a checkpoint that a commit has asked for, and none follows the one in the turn. In the turn nobody writes, so the two numbers that it returns are exact. When they say that all is copied, nothing more is done until the next commit, and the condition for the length ends.
  - The turn is interrupted 500 ms after it began, its waits for readers included, and the work of its copying is lost then. The sync at its end cannot be interrupted. It writes what the checkpoints before it have left in the system's cache, because SQLite syncs the database only when the whole log is copied. So on a slow disk the turn can last longer than the 800 ms, and a raising write is refused as busy meanwhile. AIO-1095 measures the longest turn on the edge stand-in and lowers the 10,000 pages if it passes 500 ms.
  - To interrupt is right here and wrong for a checkpoint without a turn. Those are never interrupted and go on copying, so little is left for the one in the turn. After an interrupted one the next that takes a turn comes no sooner than 10 s later. After one that a reader kept from copying everything, or from beginning the log anew, it is 1 s, because a turn that is missed costs about 250 MB.
  - The checkpointer waits for its turn as long as any change does, 5 s at most. Then it gives up until the next commit.
  - From 100,000 pages (about 400 MB) on, the turn is not interrupted and runs to its end, however long that takes. Otherwise nothing would bound the log on a disk where every turn is cut short. Commands are refused as busy meanwhile, with the checkpoint named as the holder, every other change after its 5 s as well, and releases go out from memory. Once a stop is asked for, the copying is interrupted at any length, and no new turn is taken. Behind a reader that stays open no turn can end the log's growth.
  - The interrupt comes from another thread, and it is taken off before the turn ends, because a late one would end the next checkpoint. It needs that thread: SQLite's progress handler is not called while a checkpoint copies. The 10,000 and 100,000 pages, the 50, 200 and 500 ms, the 1 s, the 5 s and the 10 s are constants, not settings.
  - The length of the log is the number of pages that SQLite gives with each commit, so it is that of the last commit, and when the store opens it is what SQLite finds in the log. The size of the file is no measure, because it stays at its longest, and the two numbers that a checkpoint without a turn returns are of the moment when it began.
  - On a disk too slow for that turn, or behind a long reader, the log can pass its bound. So its length is a value beside the checkpoint's times. From 100,000 pages (about 400 MB) on it is said in the log, and the store's health condition stands until it is below 10,000 again or a checkpoint in its turn has copied all of it. A long reader is not cut off: a job that reads much reads in steps, each a read transaction of its own, and one that is open for longer than 5 s is said once, with its crate. The daily check of the store is the one reader that cannot read in steps, because SQLite checks a whole file in one statement. So it gives way by itself: it ends when the log has 10,000 pages, and does not begin while it has (design lead, 2026-12-26, AIO-448). It is not told as a long reader.
  - Its time is reported beside the longest waits. One that fails, or that lasts longer than 60 s, raises the store's health condition, which stands until one succeeds, and 10 minutes more ([`node-lifecycle-security.md`](node-lifecycle-security.md), “How a node condition opens and clears”). One that was interrupted has not failed. It is counted beside the times. Until that condition is built (AIO-1304) it is in the log and in a value beside the longest waits. It has no heartbeat, because one that hangs holds up nobody. The one with a turn is the exception from v0.3 on: when its sync hangs, every change waits. For the health condition of a store that is held for 10 s ([`supervision-recovery.md`](supervision-recovery.md), “The watchdog chain”) that turn counts like a change.
  - The store's stop waits for a running one within its stop limit. A process that ends in the middle of one loses nothing: the log still holds every change.
- A change, its journal entry and any outbox row it causes are one transaction (decided, AIO-79). The journal append takes the caller’s open transaction (next section).
- A change has three outcomes, as `configuration-identity.md` gives them: stored, not stored and not known. `Writer::change` returns them as such.
- A write that raises authority goes to equipment only if its change is stored. A release, an expiry or a stop never depends on storage: it proceeds from memory and is recorded when storage returns (pattern 10). Before the device is asked, a release or an expiry that is alone, with no write under way, gives a slow disk just under 2 s at most. Until AIO-1280 (v0.6) the last of many waits longer ([`supervision-recovery.md`](supervision-recovery.md), “A core write that has to wait”).
- A service part, also one in a core crate, runs none of its own code inside a write transaction: it hands its writer a prepared change, the writer runs only that, a change past the 2 s guard is interrupted before its commit, and every change checks its writer's generation, so a stalled service cannot hold the lock the ledger needs ([`supervision-recovery.md`](supervision-recovery.md), "The supervisor").

### Names and types

| Thing | Convention | Example |
| --- | --- | --- |
| Table | `<crate>_<thing>`, the crate without `kelva-` | `points_claim`, `model_equipment`, `base_journal` |
| Primary id | Column `id`, `TEXT NOT NULL`, the canonical 29-byte id, with a named unique index. Never `PRIMARY KEY` or `UNIQUE` inline on it: SQLite then makes an automatic index with no `CREATE` text, and the shape check refuses the store. A ledger or log table may key on `sequence` and carry its id in a column named for the kind, as `points_claim.claim` does | `eq_01arz3ndektsv4rrffq69g5fav` |
| Reference | Named for its role, `TEXT` holding the id; a foreign key only inside one crate | `equipment`, `point`, `writer` |
| Civil instant | Suffix `_utc_us`; `INTEGER` microseconds since 1970 UTC from the clock port | `read_utc_us` |
| Monotonic time | Suffix `_ns`; `INTEGER` nanoseconds of the boot clock, always beside the boot id it belongs to | `ends_boot_ns` with `ends_in_boot` |
| Engine time | Suffix `_ns`; `INTEGER` nanoseconds of the instance’s own time, beside the instance’s run it belongs to; in a snapshot, beside the number of the node start that wrote it | `engine_time_ns` with `run_number` and `run_origin_ns` |
| Session offset | Suffix `_ns`; `INTEGER` nanoseconds of the monotonic clock from a session’s origin, comparable only within that session | `due_ns` with `session` in a fault event |
| Duration | Suffix for its unit, `_ms` or `_ns` | `stale_after_ms` |
| Value of a point | `TEXT`, tagged, one schema shared with the API (`number:21.5`, `boolean:true`, `state:3`, `bits:<hex>`), so a number is exact and a value that is not a finite number can still be stored; always in the point’s own unit, with the unit as its register code and scale | `value`, `unit`, `scale` |
| Other number | `REAL` where the value is always finite; SQLite stores NaN as NULL | `deadband` |
| Enumeration | `TEXT`, one snake\_case word per case, from one table in the code that the store, the API and the exports share; a `CHECK` lists them | `answer IN ('fault','clear','not_evaluated')` |
| Boolean | `INTEGER` with `CHECK (x IN (0, 1))` | `continuous` |
| Digest | `BLOB`, 32 bytes, with a length check; printed as 64 lower-case hex digits | `program_key` |
| Document | `TEXT`, JSON, only for a value with its own schema that is stored and read back whole, or a part of a site revision's section; never searched with JSON functions on a hot path | frame `inputs`, binder request |
| Text from the field or a person | `TEXT`, cleaned and capped as `FieldText` does | `name` |

Codes are the snake_case word of the shared enumeration (`out_of_range`, `not_finite`, `wrong_unit`), the same in the store, the code and the API; the API’s problem `type` is the code as an address. Several are stored, such as `points_claim.outcome_code` and the reason in the body of `faults.rule.answered`.

The one exception is the body of a history batch, where quality, flags, origin and time source are packed small integers, because it holds millions of samples a day (AIO-55, AIO-1041).

### Layout check instead of version numbers

Formats stay at revision 1 until 1.0, so the revision cannot tell one layout from another. So each crate compares at open the exact `CREATE` text that SQLite keeps for its tables and indexes with the text compiled into it, and refuses any difference before anything is written.

- The shared opener in `kelva-base` takes each crate’s list of statements and does that check for every crate, so a crate cannot skip it. A refusal is a typed error (`OtherShape`); naming the crate and the table in it is a small follow-up in `kelva-base`.
- Before the first candidate of `v0.12` the remedy is to recreate the store (the bench, developers, and the demo's store), as agreed there. Nothing is converted and nothing is deleted by the node. A site of v0.5.2 Install is the exception: it stays on that version and its patches, and v0.12 takes it over (owner, 2026-12-24, AIO-1167; [configuration-identity.md](configuration-identity.md), “When store conversions begin”).
- From that candidate on (owner question 7 of [configuration-identity.md](configuration-identity.md), decided by the owner 2026-12-19; start moved by the design lead 2026-12-23) the updater converts one layout number at a time, never release by release.

**The layout number** (AIO-840). One integer names the frozen set: the node store, the history store's SQLite file, the bundle and audit export envelopes, and the site directory, canonical documents and device profiles (owner, 2026-12-21, AIO-840). It is 1 for the layout of v0.5.2 Install, 2 for that of `v0.12`, and from then on grows by one at each minor version whose first candidate changes anything in the set; patches and later candidates keep it. The builds between v0.5.2 and `v0.12` have no number and compare the texts alone, so they refuse a store of either as soon as a table differs (design lead, 2026-12-24, AIO-1167). The build compiles in a digest of each crate's statements, of the description of a history batch's body and of each envelope's description beside the number, and that digest is the check at open: a store whose digest is not the one compiled in for its number is refused (`OtherShape`). The manifest's `layout` and `converts_from_layout` are these numbers, and the node's self-description returns the same one.

**What the freeze covers** (owner, 2026-12-21, AIO-840). From the first candidate of `v0.12`, every part of the set changes only with a new layout number, and each change ships one forward conversion from the number before, tested against that release's fixture site and carried by every build until 1.0:

- The node store and the history store's SQLite file are converted on a copy inside the switch. The history file's `segment` table converts with it and keeps every digest as written: no sealed file changes, so the manifest's hash chain gains no new digests.
- Sealed, late and catalog files are outside the layout number and are never converted (owner, 2026-12-21, AIO-840). Each keeps the format revision it was written with, for good. A new revision appears only at a minor version's first candidate, as a layout does; it adds a reader and never changes an old file. The set of readers is permanent from the first candidate of `v0.12`: no reader is ever dropped, 1.0 included. Every build reads every revision the node has written, as a bounded hostile-input parser, and refuses a newer revision it does not know with a typed error. Files sealed before that candidate say revision 1 too and may have other columns, so a reader also checks the columns against its revision's and refuses a file that differs. The files that v0.5.2 sealed are the exception: `v0.12` has a reader for their columns too (AIO-1167). Copies at the archive target or with a hosted reader therefore stay valid by digest.
- Rollups are rebuilt from the sealed and hot data after a layout change, never converted.
- An older bundle, audit export, site directory, canonical document or device profile is converted through the same chain when it is loaded (a restore, an import). Its signature, where it has one, is checked on the bytes as written, before conversion, with the envelope description of the layout it names; `kelva` carries those descriptions with the conversions.
- The file store's directory layout, the bundle's file part and the floor plan images in the site directory change only with the number too ([file-store.md](file-store.md), “The two parts”; design lead, AIO-979). A conversion may move an attached file and never rewrites one, so its digest holds.
- The log store stays outside the set, as [logging.md](logging.md) says: logs age out and a foreign segment is read as hostile input.

The node store reads only its own layout; an older exchange file is converted when it is loaded, and a sealed file is read in its own revision.

### References across crates

Ids are never deleted, so a reference can only dangle through a bug. A record past its retention that is still cited, such as an occupant request behind an after-hours use record, keeps its row and loses only its personal fields. The change pipeline’s validate step already checks every reference against an existing, unretired id (AIO-17). From v0.3.1 on the daily check of the node store also looks at the references between crates and tells of any that it cannot resolve (design lead, 2026-12-24, AIO-1271):

- **Each crate declares its references as data:** the table, the column and the kind of the id. A reference to a node service resolves by the service's code. The actors and subjects of the journal are not declared, because an entry keeps the id and the name of its time. The same holds for every other actor kept in that form, such as who opened or changed a draft.
- **An id is known when any published revision of this store has a row for it,** not only the newest, or, for a kind that a table owns, when that table has it. A claim and a binding keep the id of their point for good, also after somebody took the point out. An id that no revision ever had is the defect.
- **The check collects the ids first,** and then looks for them while the same run walks over every revision (AIO-1270), so each revision is read once. A reference is a finding only when every revision was read. When one cannot be read or does not match its digest, that is a finding of the walk over the revisions and not of the ids. The entry counts the ids that are still open and names as many as fit, and they do not keep the run from being whole. A finding of such an id from an earlier run stays.
- **A kind that nothing owns yet** is counted and named in the entry of the run as not checked, and raises nothing. It does not keep the run from being whole. In v0.3.1 those are people. An equipment is known when a table of the model has it, or when a rule of any published revision names it (AIO-708). One test holds the list of these kinds, so a new record changes it on purpose. The same test goes over every text column of the node's tables: each is declared as a reference or excepted, with a reason from a short fixed list.
- **An id of another kind than declared,** or a text that is no id, is a finding in every case.
- What was found is in node health ([node-lifecycle-security.md](node-lifecycle-security.md), “Health, logs and the support bundle”). The check repairs nothing.

## File formats

**A file whose format Kelva defines is JSON** (owner, 2026-12-23, AIO-1126), but for the kinds that this table names. It is the syntax of the API, of the tools that agents call and of the canonical documents, so one kind of schema and one set of tools serve them all.

| What the file is | Format |
| --- | --- |
| Settings, configuration, manifests, indexes, profiles, packs, naming rules, budgets, lists that a check reads, reports, the plain header of a bundle | JSON |
| Records that are written or read one at a time: the audit export, the start log, the log records inside a segment | JSON Lines |
| A table that a person opens in a spreadsheet, or that another system takes or gives | CSV, beside the JSON where the node writes both |
| A report or a program that a person files or prints | One self-contained HTML file, made from the JSON document |
| Sealed history | Parquet ([histories.md](histories.md)) |
| The stores | SQLite; the log store’s segments and their indexes as [logging.md](logging.md) says |
| Several files in one, such as a bundle or a release file | An archive whose manifest is JSON |
| Text for people, the source of a security advisory among it | Markdown, with the front matter that its tool reads |
| One value | Plain text, such as `ENGINE_PIN` |
| A file whose format is fixed by a tool or a system that is not Kelva's | That format: TOML for Cargo and the tools around it, YAML for workflows, the connection profile of the `bacnet` tool, CSAF, Green Button XML, BACnet EDE |

TOML or YAML in a format of our own needs the owner's word, in the note that defines the format, with what JSON cannot do there. The node reads YAML in one place, the front matter of the library's cards, until the library gives the same facts as data. Where a note says “schema-checked text”, as for a profile, a naming rule, a template or a test script, the text is JSON.

**What is there today.** Two files of ours are still TOML: the node file until AIO-1126 and `npm-licences.toml` until AIO-1128, both in v0.3 Collect. The reader below comes with AIO-1293, and AIO-1126 takes it for the node file. Whatever reads JSON of ours before then, such as the scale bench its file of change rates (`bench/crates/kelva-bench-load/mix.json`), refuses a key that is there twice by itself.

**How the node reads JSON that a person or another program wrote** (design lead, 2026-12-23, except where it names the owner):

- **Plain JSON** (RFC 8259) in UTF-8, without a byte order mark, comments or a comma after the last entry. The text is one object with nothing after it. An escape that stands for no character, such as half of a surrogate pair, is refused. A file with comments is not JSON to most tools: `jq`, Python and Node each refused one when it was tried on 2026-12-23.
- **A comment is a `note`** that the node ignores (owner, 2026-12-23). The node file has it: each of its objects may hold a `note`, a text of at most 1 KiB (its bytes in UTF-8, after its escapes are read), whose length is checked and which then changes nothing. The reader in `kelva-base` hands a `note` on, so that a tool that rewrites the file can keep it, and the node's own check drops it. The site directory and what goes into it (profiles, naming rules, templates, test scripts) have none and refuse it like any key they do not know.
- **What a `note` does to a digest.** Whether the file says something new is judged by its content, so a changed `note` publishes nothing and counts as no change of the allow list or the level table. A digest of the file in the journal is of its bytes, so it does change. The bundle's reference copy of the node file has its notes; the support bundle leaves them out, because a person may have written anything there.
- **`$schema`** may stand at the top of the node file and of a file of the site directory, for an editor. The node never opens or fetches what it names. It is no part of the revision, nor of a digest of the content, and an export does not write it.
- **A key that is there twice is refused, at every level.** Keys are compared after their escapes are read. The three tools above keep the last one and say nothing.
- **A key that the schema does not have is refused.** So is `null`, which is a value of the wrong type and never a field left out: `jq` writes it where a filter found nothing, and a point with `"enabled": null` must not count as one that is on.
- **A whole number is read from its digits,** never by way of a double, and has no fraction and no exponent.
- **Every format has bounds,** and its note names them. The node file has at most 256 KiB, 256 entries in a list and 8 levels, with the outermost object as the first. It was 128 KiB as TOML: 256 points that a scan printed take about 136,000 bytes in JSON (an estimate with made-up points).
- **A mistake is named by its line and its key.** One reader in `kelva-base` gives both. It stops at the first mistake of syntax, because a guess about what was meant could hide the next one. Every other mistake is found in one run: the first 100 are shown and the rest are counted.
- **What is shown of the file is hostile text too.** A key is shown cleaned and cut to 60 characters. The value of a key that the schema does not have, and a `note`, are never shown or logged.
- **A time is a text** in RFC 3339 with its offset.
- **A file that a person edits by hand has a JSON Schema** (draft 2020-12) in the repository. It never refuses a file that the reader takes, and the gate holds the two to each other as far as a schema can say it. The reader refuses more: a schema sees no key that is there twice, counts a length in characters and not in bytes, and takes `1.0` for a whole number. A list or a budget that only our own scripts read needs no schema; its script refuses what it does not know.
- **What a program writes for people** has two spaces for each level, one field a line, its keys in a fixed order and a line feed at the end.

A trial of the reader with `serde_json` alone (its `raw_value` feature) gave the line of every key and value and found each key that was there twice. In a release build on x86-64, the worst case it had was a file of 13,000 keys, with 162 ms, because the trial compared every key with all before it; the reader keeps a set instead. The other hostile files of 128 KiB took 5 to 8 ms. A second trial (2026-12-27) had the reader in one pass with a set of keys and a limit on its depth: the worst file of 256 KiB took 33 ms and 20 MiB on x86-64, and 60,000 levels were refused in 4 ms. The reader has to count lines as it goes. The scale bench counts them from the beginning for each object, and takes 9.5 s for 65,000 small objects in 256 KiB. Nothing is known yet about the edge hardware: AIO-1293 measures the reader itself.

## Shared types and the journal envelope

A handful of types cross every crate. Most exist already; the rest belong in `kelva-base` because the journal needs them, and come with the issue that the table names.

| Type | What it carries | Home | State |
| --- | --- | --- | --- |
| `Id<K>`, `EntityId`, the register | Minted ids, typed by kind | `kelva-base` | Merged (PR 11) |
| `Clock`, `Moment` | A monotonic and a civil time read together | `kelva-base` | Merged (PR 16) |
| Start counter | Which start of the node a record belongs to: orders records and restarts across the node’s life | `kelva-base` | AIO-457. Used by the journal (`start`), history receive stamps and the API’s sample field. Until it lands, the node uses time of day as a stand-in; the field now called `boot` is renamed when it does |
| `BootId` | Which run of the operating system’s boot clock a monotonic time belongs to | `kelva-base`, beside the clock, from AIO-611 on (`kelva_points::command::BootId` until then); `kelva-node` reads the operating system’s id | Merged; moves with AIO-611, because the journal stores it. The claim ledger stores deadlines beside it (`made_in_boot`, `ends_in_boot`), so a lease stays valid across a node restart in the same boot. Never folded into the start counter, which would void every lease at every restart |
| `Digest` | A SHA-256, stored as 32 bytes, printed as hex | `kelva-base` | AIO-110; the hash chain uses it. `ProgramKey` (runtime, merged) wraps it |
| `Actor` | Who acted: principal id, display name at the time, sponsor for an agent, session or token, origin, and how the name is known: signed in, only given by the caller (the build lead’s answers, D7), or the node’s own. The id is missing only for a person whose name the caller gave and for “at the device, actor unknown” | `kelva-base` | AIO-611 |
| Node service (`sv_`) | A part of the node that acts on its own, such as the node itself at a start: a code from one closed list in `kelva-base`, and the id this site gave it (“Who acts when nobody asked”) | `kelva-base` | AIO-611 |
| `SiteRevisionRef` | A site revision number and the digest of the section relied on | `kelva-base` | AIO-110; cited by bindings, history epochs, the stream and the journal |
| Driver `Sample`, `Value`, `DeviceText` | What a device sent, unjudged | `kelva-drivers` | Merged (AIO-68) |
| `Observation`, `Value`, `Quality`, `DeviceFlags`, `FieldText` | The node’s judged value, quality kept apart from the device’s flags | `kelva-points` | Merged (PR 22); the collection code converts driver samples into it |
| Unit register (`Unit`, `Scale`) | QUDT code, difference flag, engine spelling, protocol codes | `kelva-points` | One unit merged; the register as accepted in the units note |
| `ProgramKey` | SHA-256 of a program’s CXF source | `kelva-runtime` | Merged (AIO-70) |

The split between the driver’s `Value` and the point layer’s `Value` is deliberate and is the pattern for every edge: raw and unjudged where it enters, judged once at one intake, and only the judged type inside.

### One journal envelope

AIO-79 describes a journal entry with seven fields. AIO-17 describes the audit record, which the owner decided is the same table, with more. Built from AIO-79 alone, the journal could not answer the audit questions. The merged envelope, which AIO-611 builds:

| Field | From | Note |
| --- | --- | --- |
| `sequence` | Both | One sequence for the node, assigned inside the writer’s transaction |
| `previous_hash`, `hash` | Both | SHA-256 over the stored bytes of every other field, `previous_hash` and the entry’s `base_journal_subject` rows included (“What the hash covers”), so a body schema changed in place before 1.0 leaves old entries verifiable. A store conversion never rewrites entries: it appends one entry that names the layouts converted from and to, and the chain runs on through it |
| `at_utc_us` | Both | The node’s civil time when the act happened. Order is by `sequence`, never by time. An act recorded late (a release made from memory while storage failed) gets a later `sequence`, keeps the time it happened and is marked as recorded late (“The stamp of an act”) |
| `recorded_late` | AIO-17 | Whether the store did not take the entry at once: a try to store it had failed, or it waited behind one that had, or for a writer that the store had not taken yet (“The stamp of an act”) |
| `clock_trusted` | Alarm handling | Whether the node’s clock was trusted at `at_utc_us`. The one clock trust gate (AIO-83) answers, never the caller; until it exists every entry says no, as the claim ledger does |
| `start`, `boot`, `boot_ns` | AIO-17 | The start counter, the boot id and the boot-clock reading, so a gap or a clock step is measurable |
| `source_utc_us` | AIO-79 | The device’s or sender’s own time, where there is one; never used for order |
| `kind` | AIO-79 | `<crate>.<thing>.<what happened>`, such as `points.claim.placed`, from a closed list per crate |
| `operation` | AIO-17 | The API catalog name when a call caused it; missing for the node’s own acts |
| `actor_kind`, `actor`, `actor_name`, `actor_sponsor`, `actor_session`, `actor_origin`, `actor_known` | Both, widened | The `Actor` type above: its kind (person, agent, application, node service, or at the device and unknown), its id, its display name at the time, the sponsor, the session or token, where the call came from, and how the name is known |
| `subject`, `subject_kind` and the `base_journal_subject` rows | Both | The main reference in the entry (an id, or a parent id and ordinal such as `fc_…/3`, stored as text with its kind), and every other id it touched in a side table, so “everything about `eq_…`” is an indexed read |
| `outcome`, `reason` | AIO-17 | For acts that can be refused: applied, shadowed, refused, failed, unknown, with the stable reason code |
| `body` | Both | JSON, one schema per kind, of at most 16,384 bytes as stored; a bigger record is stored by its owner and cited by id. The group id of a bulk act is in the body of the kinds that have one |

**How a crate appends.** The append function takes the caller’s open `BEGIN IMMEDIATE` transaction, reads the highest sequence and the last hash under the write lock, and writes the entry. The change and its entry commit together or not at all. Because the whole file has one writer at a time, the chain needs no lock of its own, even with a connection per crate.

**After damage** (design lead, 2026-12-22, AIO-1057). One damaged row never gives a number twice. It never keeps the node from starting or from storing a change either, but for the cases at the end of this list:

- **The end of the journal is read once for each change,** while the change has the write lock, on a second connection that only reads. SQLite lets a transaction write nothing more once a read in it has met a malformed page (tried, 3.55). So a change reads nothing itself that may be damaged, and its second entry goes on from its first. The same holds for the changes that store what a reader or the daily check has found.
- **The next number** is one more than the highest that counts among the last 64 rows of `base_journal`, as they lie in the table, and in its index by kind. A number counts from 1 to 2^52: one above comes only from damage. Where one of the two cannot be read to its end, what was read of it counts. The end of the journal, against which a cursor is held, is the same number.
- **The previous hash** is that of the row with this number. Where there is no such row, it cannot be read or that is no hash, it is 32 zero bytes. The chain check still names the damaged entry.
- **An id that is no id,** in `base_journal_identity` or `base_service`, is replaced in the change that raises the start counter. Both tables are read on the second connection. A damaged row cannot be changed by itself, because the index still has its old value, so the table is emptied as a whole and written anew: the good rows as they were, and a fresh id for each code that lost its own. Old entries keep the old id of the service and the name that stands in them. A record that has to find its service again, such as a claim that a service places, keeps the service’s code beside the id or in its place, and no rule asks whether an id is the present one. A draft keeps the service’s name, and a start finds the drafts of the node file by it (AIO-1029). A code and a name stay on the list for good and never change, also when the service is gone.
- **It is said.** The entry `node.identity.replaced`, right after that of the start, says which id and why: missing, unreadable, or a service’s code that is none of the list. A journal or a service that is new has no such entry.
- **The condition “node store damaged”** goes up when the two places differ, one of them cannot be read, or the last hash is no hash ([node-lifecycle-security.md](node-lifecycle-security.md), “Health, logs and the support bundle”). It is stored as a finding of that table in the same change, because the next entry can make the two places agree again. It counts as one of SQLite's check, so a whole run of that part which began after it takes it away. An entry that SQLite refuses for any reason other than a busy or a full store raises it too. The log says it once for each process.
- **A page that an append needs and cannot read,** the last one of the table or one of an index: nothing can be stored. That is a damaged store, and a person restores a bundle. The equipment is released all the same. The node does not build the index anew, since SQLite has to read the damaged one for that and fails (tried, 3.55).
- **A number above 2^52 in the last page, in a row that is not the last one.** SQLite looks for a place by halves, so it can put an entry then where a search by number does not find it (tried, 3.55). The look sees such a row among the 64 and raises the condition; the rest is as for a damaged page. Such a number takes several damaged bytes in the right place, a hand, or very rarely one flipped bit in the place of a row in its page.
- **A number of exactly 2^52 in the last page** stops every entry, and one just below it does so after the few numbers that are left. That is a damaged store as well.
- **`base_journal_subject` has no foreign key to the journal.** With one, a row in the wrong place made SQLite refuse entries that it stores without it (tried, 3.55). Side rows without an entry are found by the check of the chain.

**What the hash covers.** SHA-256 over these columns of the entry, in this order: `sequence`, `previous_hash`, `at_utc_us`, `recorded_late`, `clock_trusted`, `start`, `boot`, `boot_ns`, `source_utc_us`, `kind`, `operation`, `actor_kind`, `actor`, `actor_name`, `actor_sponsor`, `actor_session`, `actor_origin`, `actor_known`, `subject`, `subject_kind`, `outcome`, `reason`, `body`. Then come the number of its `base_journal_subject` rows and each row’s id and kind, ordered by the bytes of the id. An id is there once for an entry, and the main subject is not repeated. The bytes are:

- Each value begins with one byte: 0 when it is missing, and nothing follows; 1 when it is there. Then come its length in bytes, as an unsigned 64-bit number with the highest byte first, and its bytes.
- An integer or a boolean is 8 bytes, signed, highest byte first. Text is its UTF-8 bytes, and a blob is as it is. The body is the stored text, never written out anew.
- The hash covers the bytes of a value and not its column type, so an integer and a text of the same 8 bytes give the same hash. The node’s own check compares the types too, and so must a checker outside the node that reads the store itself. A checker of an export need not.
- The number of side rows has the form of a length, with nothing before it.
- The first entry has 32 zero bytes as its previous hash, and so has one that follows an entry whose hash cannot be had (“After damage”). For a checker outside the node the second is a break, like the entry before it.

A test holds one entry with its known bytes and hash, because the checker outside the node has to work out the same. An export therefore carries the body as the stored text. An entry is hashed over the columns of the layout in which it was written: a later conversion that adds a column changes no old hash, and the conversion’s own entry says from where on the new columns count.

**What may be missing.** `source_utc_us`, `operation`, `actor_sponsor`, `actor_session` and `actor_origin` where there is none. `actor` for a person whose name the caller gave. `actor`, `actor_name` and `actor_known` for “at the device, actor unknown”. `outcome` for a fact that nobody could refuse, and `reason` where the outcome has none. `start` for an entry that a `kelva` step writes while no node runs. Nothing else is ever missing, and none of these is written as an empty text.

**The stamp of an act** (design lead, 2026-12-22). `at_utc_us`, `clock_trusted`, `start`, `boot` and `boot_ns` are one stamp, taken when the act happens, and only `kelva-base` makes one. An act that goes ahead from memory keeps its stamp with the change that waits, so there are never more late entries than changes waiting, and each crate states its bound (for the ledger, one for each claim it holds). They wait in memory only and so always belong to the start that stores them. What was not stored when the process ended is lost, and what the next start does about a claim is an act of its own. An entry is late when a try to store it has failed, or when it waited behind one that had failed or for a writer that the store had not taken yet. A moment in a queue does not make it late, or every fault event would be: its recorder stamps it when it finds it and stores it right after (design lead, 2026-12-23, AIO-621).

**A second try after “not known”.** Whoever tries a change again looks first, in the same transaction, whether it is there already, and then appends nothing.

That is the rule for a change that is tried again as it was. **An entry of the node about itself is not tried again,** such as `node.part.changed` or `runtime.scan.overran`: the next one is a new entry with the newest state, and it has what the refused one had. When nobody knows whether the first was stored, it counts as refused, so if it was stored after all, the next one has the same again. A sum over these entries can then be too high, and is never too low because of it. The description of each such kind says so. This is only for counts that help to find a fault. What must be stored once, such as a fault event, has a condition that the store checks (design lead, 2026-12-23, AIO-621).

**The caps** (design lead, 2026-12-22). A body has at most 16,384 bytes, and an entry at most 1,024 side subjects. Both are fixed floors and not settings. They are checked when the entry is built, before any transaction begins. More is refused with a typed error that is not a storage error, and only the change it belongs to is given up; other changes that wait go on. An act that touches more, such as a publish, names the record that lists them.

**A cap never keeps equipment held.** A kind that lowers authority (a release, an expiry, a stop) has only fields of bounded size, names a small fixed number of side subjects and holds no list. An act that ends many claims writes one entry for each of them, and one for itself with the counts; the group id in their bodies joins them. A test stores each such kind with every field and every side subject at its longest. If such an entry is refused all the same, the release still goes to the equipment, as when storage fails, and the log says so.

**Indexes.** The side table by id, and `base_journal` by `subject` and by `kind`, each with the `sequence`. A start finds the entries of the start before it by `kind`, so it does not walk the journal while it holds the lock.

**Who acts when nobody asked** (design lead, 2026-12-22). A node service has an `sv_` id like every principal. The table `base_service` in `kelva-base` holds one row for each: its id and its code. It is an entity table with no configured field, so no site revision carries it: it is in the bundle and not in the site export. The codes are one closed list in `kelva-base`, with the display name of each; the issue that builds a service adds its row, as with the prefix register. The code has a unique index and no `CHECK` with the list, unlike other enumerations, since each new service would otherwise change the table. The start of the node gives every service in the list its id, in the change that raises the start counter, and hands each service its own once that is stored. An id can therefore be older than the first entry of its service. The service could not mint it itself: its writer runs no code of its own inside a change, and the hash of an entry covers the id (design lead, 2026-12-23, AIO-621). It never changes and is never deleted, unless damage left no id there (“After damage”). Until AIO-1057 is built, an id in `base_service` that is none refuses the start, whichever service it belongs to. A copy or a restore of the store keeps it. The first code is `node`, for the node’s own process. A service that is a part of the supervisor has the part’s code, so that one thing has one name in the journal: the second is `event_recorder`. The third is `node_file`, the node’s settings file as the author of what it says of the site (AIO-1029).

**The start and the stop of the node** (design lead, 2026-12-22). Two kinds, both by the service `node`, which is also their subject:

- `node.process.started`, in the transaction that raises the start counter. If it is not stored, or nobody knows whether it was, the node does not start, just as when its number cannot be stored. Its body has the version of the node and of the engine, and how the run before ended:
  - **First start:** no start was counted before.
  - **Stopped:** the start before left its stop entry, whose sequence is named.
  - **Without notice:** the start before left its start entry and no stop entry. That is a kill, a loss of power, or a store that did not take the last entry, also where the process never learned that its start was stored.
  - **Not known:** the journal cannot say. The start before has no start entry, because it was counted before there was a journal; or the store was restored since, which the restore records with a mark (AIO-115). A copy of a store file that somebody puts back by hand has no mark, and says “without notice” when the node ran at the time of the copy.
- `node.process.stopped`, the last thing the node itself writes before it closes the store. It is there whenever the node came to its own end, also when a start failed after its number was counted. It is a step of its own, after every part has ended or was given up, with a limit of 12 s, because a part that was given up can hold the lock for 5 s, once for the entry that is being stored and once for this one, and a dead disk never answers. The whole stop takes 264 s at most: its steps, the last readings of the meter, the last lines of the log and 10 s more. Past the limit the log says so and the process ends. Its body has:
  - the cause, as a code and the part it concerns, with no free text: asked, a part ended, the start failed. A panic’s own text stays in the log, since it can quote a device and has no bound;
  - which parts were given up because they did not stop in time;
  - how many claims may still be on the equipment, those that could not be read included, and how many ends the store does not have. Both are “not known” when the start failed before the ledger was open.

A part that was given up may still write until the process ends, so an entry of the same start can follow the stop entry. A core fault writes a stop entry too, with a cause of its own, in one change with its crash record and inside the 5 s in which it ends the process ([supervision-recovery.md](supervision-recovery.md); AIO-541).

None of this says whether an instance may continue from its snapshot: the snapshot’s own row decides that ([runtime-host.md](runtime-host.md)). The start log of the supervision note is kept apart, because it is written before the store opens ([supervision-recovery.md](supervision-recovery.md)).

**Programs and bindings.** Two kinds (design lead, 2026-12-24, AIO-282): `runtime.program.stored`, one for each new program revision, and `runtime.binding.stored`, one for each new binding revision. Who acts is whoever asked for it, and the service `node` when a start stores them from the node file. The subject is the `pg_` or the `bn_` id. The body of the first has the program key, which tells the revisions of one program apart, and that of the second has the program key, the equipment, and whether it was saved because the newest one before it could not be read. A start that stores nothing new writes neither, and a corrected card or a content id for another engine version is no new revision.

**Reading by cursor** (design lead, 2026-12-22, AIO-617). A cursor names the journal and a sequence number.

- **The journal’s id** (`jn_`) is in `base_journal_identity`, a table of `kelva-base` with one row. It is minted in the change that raises the start counter, before the first entry of that start, when the journal has none or what stands there is no id. It is in the bundle and not in the site export. Whatever puts an older copy of the store in place mints a new one, since that copy gives numbers a second time: a restore, and the return or rollback of an update. Only a store that a restore or a rollback displaced keeps its id when it comes back, because the one that replaced it had its own. A cursor of another journal is refused, and so is one that is ahead of the last entry, and a read of a journal without an id.
- **The node’s own readers go on when the id changes** (design lead, 2026-12-22, AIO-1057). A reader whose cursor is in the node store, such as the notification planner, keeps the number alone and takes the id from the same transaction, since both are of one file. The journal copy has its cursor in the log store: it goes on where the entry with its number still has the hash that it kept, and goes back to the newest chain head that still fits where it has not ([logging.md](logging.md), “Journal copy”).
- **A damaged entry** is one that cannot be decoded, or whose own hash does not match its bytes. A number that is missing counts as one. A page ends before it and names the next number, and a read that begins at it is a typed error that says from which number on there is an entry again. The reader does not follow the chain from one entry to the next: that is the daily check (AIO-1117).
- **Numbers up to the end that have no entry,** with none after them, are one error that names them all, and the reader goes on from the end.
- **An entry that the disk cannot read** (design lead, 2026-12-22, AIO-1058). Only read errors of the disk and “the file is malformed” count, never a busy store or one out of memory. The file is opened anew and the entry read again. Each of the two tries is one unit of work on a thread of its own, and the part that waits for it marks progress for 30 s at most. A try that takes longer is an error of the store: the cursor stays, no second try is started beside it, and the next call waits for the same one. When the second try fails, the reader goes on as the check of the chain does, with the lowest higher number that the table or its index by kind has, until an entry can be read or it has tried 1,000 numbers or for 10 s. Where neither place can say a higher number, it tries one after the other. All numbers between belong to the range. When a call has reached its bound inside a range (1,000 numbers or 10 s), the next call **looks ahead** (next bullet), also where the index can still name numbers: on a bad sector each try waits for the disk, and all of them meet the same lost page. When the range has ended, the node stores it as a known break, with an entry in the same change, and only after that does the cursor move. The change is the proof that the disk still answers, since a commit waits for the disk and an entry that is read can come from memory. So on a disk that is gone the cursor stays where it is, and one bad place never holds a reader back for good while the end of the journal can be read. A range that cannot be read and is stored is gone past at once; any other known break is looked at as ever. Two readers can meet the same place, so the change first looks whether a stored range has the number: then it stores nothing, and the reader goes on after that range. A new range right before or right after a stored one makes that one longer. A reader does not go back when the check later removes a range. A reader outside the node cannot store one, so it reports an error of the store for any other. Whoever reads for a person or for an alarm shows the range as entries that cannot be read, and the part that nobody tried as entries that were not read, never as nothing.
- **Looking ahead** (design lead, 2026-12-22, AIO-1058). The reader asks for the lowest entry at or above a number that is 1,000 further on than the last one it tried, then 2,000, 4,000 and so on, until one look-up answers. Then it halves the distance to the last one that failed. That takes about 100 look-ups at most, however long the journal is.
  - It asks up to the end of the journal, as “After damage” defines it, read in the same moment as the look-up. A number above that end is answered with “none”. A “none” at or below it counts as a failed look-up. Otherwise one row above 2^52 at the end would keep every look-up from an answer. The range never ends later than the end that was read with the answer, so an entry that is stored meanwhile does not fall into it. When the end cannot be read, or lies before the range, it is an error of the store and the cursor stays.
  - An answer is “none”, or an entry whose number is at or above the one asked for and not above the end, and whose hash is right. Only a read error of the disk, a malformed page and an answer that does not count are failed look-ups. A busy store ends the call and keeps the state.
  - From the entry it found, the reader goes back one by one, 1,000 numbers at most, to the first that cannot be read. The range ends there. An altered or missing entry behind it is a break of its own.
  - The range says from which number on nobody tried each one, because with several damaged places an entry in between may be readable. The row of the break and its entry in the journal both have that number.
  - The reader keeps its state in memory between calls and begins anew after a restart. Nothing of a range is stored before it has ended.
- **A replaced file.** Each page looks whether its file is still the one at the path, and is refused when it is not.
- **The first entry of each start** that can be read has a mark, so a reader hears of every start. The look back for the start before is bounded, and an entry for which it finds none has the mark: a second mark for one start does no harm, a missing one does.

**The check of the chain** (design lead, 2026-12-22 and 2026-12-26, AIO-1060 and AIO-1117; it is a part of the daily check of AIO-448). Each run walks the whole chain, from the first entry to the end, in short read steps and within the time limit of the run. The first entry has the number 1 until the audit trail can be pruned (AIO-270). A pruning then stores the first number that has to be there and the hash before it, in the change that removes the entries, and the walk begins at that number. Where it takes away the newest entry that is kept for the look at the end, it keeps the newest one that is left. Nothing goes on the next day: the walk takes less time than SQLite's own check of the same rows. What a walk had found when it was cut off is stored and told, but such a walk takes no known break away and ends no condition. One that comes to its end is whole, however many breaks it met.

- **It goes on after a break.** The next entry that can be read begins a new stretch: its own hash has to be right, and its previous hash is not held against anything, since the break before it is named. So one altered entry is one break, and a later alteration is another. Numbers next to each other that are all missing or all unreadable are one break. One that is still open when the time runs out begins the condition, and the entry of the walk says from which number on. It is stored as a break only when a walk has reached the end of that break, so what a break is does not depend on the time.
- **It never walks through numbers that nobody has.** After a number that is missing or cannot be read, the walk goes on with the lowest higher number that the table or its index by kind has, and tries only these. All numbers between belong to the same break. Where neither can say it, the walk tries one number after the other, 1,000,000 at most in one break. Then the break has no last number, and the walk ends there as at the end. From AIO-1058 on (v0.4) the 1,000,000 are gone, and the walk looks ahead as a reader does (“Reading by cursor”). A break has no last number then only when the end of the journal cannot be read.
- **A stored range is not searched anew** (from AIO-1058 on). Where the walk comes to a number of a stored range, it tries the first and the last number of that range. When neither can be read, the range is known and the walk goes on behind it. Otherwise it walks through it anew. A new range right before or right after a stored one makes that one longer. So the reader and the check do not name one damage twice, wherever each began.
- **No break goes past the end of the journal.** Rows with a number above 2^52 are one break of their own, with the lowest of these numbers, like rows below 1. Otherwise the range up to such a row would grow with each entry and be new every day. Side rows that have no entry are named by the lowest number that such a row has, for the same reason (design lead, 2026-12-23).
- **A break is known once it is stored.** `base_journal_break`, a table of `kelva-base`, has its first and last number, what is wrong, the hashes that tell it from another break there, from AIO-1058 on the number from which nobody tried each one, whether its last number was the end of the journal at the last check, and the number of the entry that names or counts it. The rows and the entry are one change, when the walk ends. The entry has the count of the new breaks and names 100 at most. The table holds 1,000 rows at most, and the 100 findings that every other part stores at most do not apply to it. A walk that finds more goes on to the end, says how many it could not store, and the condition stays up. A row whose break a whole walk no longer finds is removed, and the entry says so. The table is in the bundle and not in the site export.
- **Two breaks are the same** only when the first number, the last number, what is wrong and the hashes are all the same. So one that has become longer is told again, and its row takes the new last number: it is new damage. The one exception is a break that reached the end of the journal at the check before, such as a last page of the side rows that cannot be read. It grows with every entry, that of the check among them. It stays one break: its row keeps its first number, what is wrong and its hashes, takes the new last number and whether this was the end of the journal, and the entry of the walk says how many entries were added to it. The condition stays up for as long as it grows, because each new entry is lost to its readers until the store is restored (design lead, 2026-12-23).
- **Entries that are gone from the end** leave a chain that is whole, so the walk alone cannot see it. Therefore the node store keeps the number and the hash of the newest entry, so a restore brings back both of one moment. Each walk begins with one look at them. When the journal ends before that number, or the entry there has a right hash of its own that is not the stored one, entries were lost or replaced, also when new ones have grown past the number since, and whatever other breaks there are. An entry there that is missing, altered or cannot be read is a break and no loss, and the condition begins with the look, as it does with a break that is still open. After the look the newest entry whose own hash is right is kept instead, among the last 64 rows; where none of them is right, the old one stays. After a loss it is the entry that tells of it, also in a walk that is cut off later (design lead, 2026-12-26).
- **A loss is told once.** It, its entry with both numbers and the new number and hash are one change. No later walk can find it, so it is stored beside the breaks for good: 100 of them at most, and later ones are counted. The condition begins, and ends as with a known break: with the next whole walk that finds nothing new.
- **Nothing mends a break,** so the condition “journal chain broken” ends when a whole check has found only breaks that are known and none that grew. It begins with a new break, also with one that is still open. What is stored keeps them and their count for good. An entry that is altered a second time has other hashes, so it is a new break.

**An entry that is lost.** A journaled fact that is no change of a record, such as a part’s state or a step of the clock, is not tried again when the store cannot take it. The log says so, and the next entry of that kind that is stored says how many before it were not. For the state of a part a new entry with the state of that moment is tried a minute later ([supervision-recovery.md](supervision-recovery.md), “What is written about a child”; AIO-745).

**The clock and the zone data.** Three more kinds by the service `node`: `node.clock.stepped`, `node.clock.trust_changed` and `node.zone_data.changed` ([units-locale-time.md](units-locale-time.md), “Clock trust and steps” and “Zone rules”). One more by the same service, `node.file_authority.changed`, tells what the node file changed outside a site revision ([configuration-identity.md](configuration-identity.md), “The node settings file is kept small”; AIO-1029).

**Kinds as a surface.** Each kind’s body type generates its JSON Schema, and the gate checks the list in, as it does for the API catalog. A new or changed kind is then a visible diff with a changelog fragment, and the stream, webhooks and exports read the same shapes.

## Service patterns

These patterns recur across the notes and the merged code. A new service follows all of them unless its issue says why not. None is new; the point of the list is that the next six crates start from it instead of finding it again.

| # | Pattern | The rule | Where it already is |
| --- | --- | --- | --- |
| 1 | Ports at construction | A service takes everything it reads or writes (clock, store, latest values, journal, command path, sibling ports) when it is built. `kelva-node` wires them. Sibling services meet through a small trait the consumer declares | Clock port; alarms note on posted conditions |
| 2 | Synchronous core, time as an argument | Decisions are plain functions of state, inputs and a `Moment`. The core answers “what is due at this moment” and never waits; a thin shell waits and calls again | Runtime instance; clock port doc |
| 3 | Async only at the edges | Tokio tasks for drivers, the API, the outbox and timers. Engine instances on scan threads. Store writes on each crate’s writer thread. Nothing blocking on a Tokio worker, nothing async below where it is needed | Runtime host note; AIO-68 branch |
| 4 | One-way handles | The writer of a fact holds one handle, readers another that cannot write, proven by a compile-fail test | `Intake` and `LatestValues` |
| 5 | One owner per fact | Each fact has one crate that writes it. Others read it by id, by the journal cursor or through the owner’s port. No copies, except evidence frozen on purpose (a fault case’s inputs) | Alarms and journal notes, data flow review |
| 6 | Raw at the edge, judged once | Outside data enters as an unjudged type, is judged at one intake, and only the judged type travels inward | Driver `Sample` to `Observation` |
| 7 | Configuration changes by revision | Configured fields change only through draft, validate, prepare, plan, publish, apply. Every subsystem that takes configuration answers three calls: can you take revision N (with reasons), take it, and which revision are you running | AIO-17, AIO-110 |
| 8 | Operated changes are direct, recorded and versioned | A person with the right changes an operated record at once; the earlier version is kept and the change is journaled. It never moves a site revision | AIO-17, schedules note |
| 9 | One path to equipment | Every write, device action and schedule write becomes a claim in command authority. A service asks; it never calls a driver’s write half | AIO-15 |
| 10 | Durable before acting, and the asymmetry | What raises authority is committed with its journal entry before it takes effect. What lowers it proceeds from memory if storage fails or is slow | AIO-15, AIO-17 |
| 11 | Bounded everything | Every queue, buffer, page and document has a cap. A full queue drops and counts, or disconnects a reader, and the gap is written down. Input is bounded before it is parsed, and refused with a typed error, never a panic | Frame queue; history gap marks; hostile input rule |
| 12 | Typed outcomes, never one error | A crate returns typed errors with stable snake\_case codes that the API maps to problem types. Refused, failed and unknown stay apart from the store up to the API | Command authority, API note, the reasons of a fault event |
| 13 | Start knows nothing | After any start a service loads its stored state, treats every live condition as unknown until fresh evidence, journals that it started, and never raises authority on its own | Alarms restart rules; runtime start-up; claim grace |
| 14 | Time from the port only | The clock port decides ages, deadlines and leases; civil time is for labels; order is by sequence. Runtime timers (an API heartbeat, a connection timeout) only wait and decide nothing | Clock port; units, locale and time note |
| 15 | Supervised child | A service is a child of the node's supervisor: it declares its specification, marks a heartbeat, restarts as a fresh start (pattern 13) and is parked past its limit while the core runs on (the API and the log writer never are). It holds no claim without an end, so its death lets go | [`supervision-recovery.md`](supervision-recovery.md), AIO-537 |

### A new crate’s first pull request

A checklist the specialists can take into their path rules:

- [ ] The crate’s `//!` header names its design note and lists its record kinds.
- [ ] Each table’s issue line names its kind; names, types and units follow the conventions; the shape check covers every table and index.
- [ ] The crate’s ports are traits it takes at construction; no global state.
- [ ] Every change that someone else must be able to see writes a journal kind with a schema.
- [ ] Every queue has a cap and a dropped count; every input has a size bound before parsing.
- [ ] Tests on a simulated clock: restart, clock step, a full queue, a store of another shape, and the round trip through export where the records are exported.

## Ontology alignment

The tables are the truth and the ontology is how the node describes them to others, so alignment means one thing: every term the node writes is a released term at a pinned version, chosen when the table is designed. Facts below were read at ontology `development` 5c10c32 (modules note merged in #39, module checks in #53) and its open issues.

### Where terms leave the node

- The **model graph**, generated per site revision into Oxigraph (AIO-9, AIO-205).
- The **RDF export** of each published model with the pinned module files (AIO-286, v0.7.1).
- The **class IRI on every API resource** and the vocabulary lookup for agents (v0.4).
- The **Haystack view** generated from Brick and its tags (AIO-9), and later the Haystack alignment graph (ontology #48).

### Each record and its term

| Node record | Term | Module | State at 5c10c32 |
| --- | --- | --- | --- |
| `site`, `building`, `space` | `rec:Site`, `rec:Building`, `rec:Level`, `rec:Room`, `rec:Zone`, `rec:HVACZone` | Brick 1.5.0 with REC 4.0 | Released |
| `equipment`, `point_meaning` class | Brick subclasses and the 51 `oco:` classes | Brick, `oco:` core | Released; scheduled occupancy and time to next occupancy join core (#45) |
| `equip_group` | `brick:Loop`, `brick:System`, a subclass of `brick:Automation_Collection` for a set | Brick; demand group in operations part 2 (#37) | Loop and system released |
| Point unit and quantity | QUDT 3.3.0 unit and quantity kind | QUDT | Released |
| `feeds`, `equipment.parent`, `equipment.space`, `meters`, group members | `feeds`, `hasPart`, `hasLocation`, `isMeteredBy`, `rec:includes` | Brick, REC | Released |
| Field device | `brick:Controller` and its BACnet and Modbus subclasses, `brick:hosts` | Brick | Released |
| `point_bacnet` | `ref:BACnetReference`, export option only | Brick | Released |
| `point_haystack` | Haystack reference | `oco:` references (#48) | Open issue |
| `point_modbus` | None yet | Waits for a host that reads Modbus | Modbus reads are in v0.11.1 (owner, 2026-12-21): ask with the driver crate, AIO-863 |
| Meter role, registers, multiplier, grid region | Meter facts | #52 | Open issue |
| Unit value (AIO-1069) | None yet | Waits for the values that the first routines need | Stays out of the graph until a term exists |
| `derivation`, `pairing`, `population` | Derivation functions name the function; the rest are host facts with no term | `oco:` core (16 functions) | Released; stays out of the graph |
| Schedule `sc_` and what it governs | Schedule class and governing relation | Operations part 1 (#36) | Open issue |
| Fault case `fc_` | Fault case, six states, verified | Operations part 1 (#43) | Open issue |
| Claim `cl_` and its level | Command claim, claim level class | Operations part 1 (#44) | Open issue; Kelva’s seven levels are its own individuals |
| Program `pg_`, deployment `dp_` | Control program | Operations part 2 (#46) | Open issue |
| Demand event, state, group | Demand terms | Operations part 2 (#37) | Open issue |
| Allow list, writable range, protective mark | Affordances | `oco:` affordances (#47) | Open issue |
| Alarm, occurrence, person, agent | None. A holder or actor is an IRI only, never a name | None | Stays out of every graph |

### Two graphs, because only one half is revisioned

The model graph describes one published site revision and is rebuilt on each publish. Claims, cases, schedules and deployments change between revisions, so they cannot live in it without making the graph lie about which revision it shows.

Proposed: operations facts go out as an **as-of snapshot**, a separate graph generated on request, labelled with the journal sequence it was read at and the site revision it sits on. The export (AIO-286) offers both; the query store (AIO-205) loads the snapshot only when asked, and never keeps it current by itself.

### Kelva’s states against the shared sets

The ontology keeps small shared sets and lets a host map onto them (decided on #38). Kelva keeps its finer states in its tables and maps at export, in one code table with an exhaustive match, so a new Kelva state cannot compile without a mapping.

| Kelva fault case state (AIO-16) | Ontology state (#43) | Verified |
| --- | --- | --- |
| New | open |  |
| Acknowledged, Diagnosed, In work, Fix claimed | acknowledged |  |
| Re-test | re-test |  |
| Closed, verified | closed | yes |
| Closed, unverified (including “rule replaced”) | closed | no |
| Dismissed | dismissed |  |
| Snoozed | snoozed |  |

Two gaps the check found, both asked of the ontology lead:

1. **#43 names a case’s rule by bundle id and content id.** Every content id changes once in engine 0.13.0, and content ids are only meaningful with the engine version that computed them. The case should carry the engine version beside the content id, as #46 already does for a program.
2. **#44’s claim outcomes are applied, shadowed, refused and failed.** Kelva also has *unknown*: the write was sent and no answer came (AIO-18), and *write not confirmed* at start-up (the build lead’s answers, D5). Without it an exported claim must claim an outcome the node does not know.

### Keeping the two in step

1. **A term ledger in the repository.** One checked-in file in `kelva-model` lists every IRI the node emits, with the module and version that declare it and the table and column it comes from. The generator refuses an IRI not in the ledger, but for a site type’s, as rule 2 says. The gate checks every ledger IRI against the pinned vocabulary pack and Kelva’s own vocabulary file, so a term that is not released at the pin fails the build.
2. **A table that will reach a graph, an export or an agent names its term in its issue.** If none exists, the issue files an ontology ask through the upstream-ask path, and the table ships without a graph projection until the term is released. Kelva never mints a term for a building concept. A type that a site names is the site’s own and is written as `urn:kelva:type:` and its id, only beside its released class ([site-model.md](site-model.md), “Site types”).
3. **Kelva’s own namespace holds only what is Kelva’s:** its claim levels first. Anything a library row could need belongs in `oco:` core.
4. **Class IRIs are stored as given;** the module is never inferred from an IRI (settled with the ontology).
5. **Pins as settled:** `core` through the library’s pin, the other modules at one ontology tag with a `core` digest lock (AIO-285). A pack update reads the ontology’s migration records (#34) and reports every ledger term that was renamed, moved or retired.
6. **Nothing private in a graph:** no free text, no names of people, no live values, no addresses unless an export asks for them.

## Findings and where they go

Fourteen findings. Only D14 needed the owner, and it is decided. Each finding is recorded on the Linear issue its row names; the two asks of the ontology go to its lead.

| Id | Finding | Fix | Where | When |
| --- | --- | --- | --- | --- |
| D1 | AIO-79’s journal entry has seven fields; AIO-17’s audit envelope, decided to be the same table, has more | The merged envelope, append through the caller’s transaction, a subject side table, kinds with schemas checked by the gate | AIO-79 description | Before AIO-79 starts, v0.2 |
| D2 | The store opener is written per crate (AIO-70 has its own, and says it is temporary) | One opener in `kelva-base`: settings, per-crate shape check (done, kelva pull request 38, which gave `kelva-base` `rusqlite` behind its `store` feature); the start counter is AIO-457 | AIO-79 | v0.2 |
| D3 | AIO-70’s `session` counts its own starts | One start counter for the node, shared by the journal, history stamps and the API; the `session` of a fault event stays a count of the starts of the recorder for one rule and equipment (the instance’s run is `run_number`), and monotonic deadlines stay beside the boot id. When fault events move into the journal, `faults_event` goes and a row of state per rule and equipment holds the newest event; an event is stored only when that one is older (AIO-621) | AIO-457 | v0.2 |
| D4 | One writer at a time in the whole file: a long transaction in any crate delays a person’s override | 50 ms lock budget at design load; bulk work in chunks; measure publish lock time and claim commit latency | AIO-110, AIO-1314, AIO-706, AIO-180, budget boundary runs (B7) | v0.2 to v0.6 |
| D5 | No rule says which records get a minted id | The four-step identity rule | Note amendment to `configuration-identity.md` | With this note’s pull request |
| D6 | Records with no prefix | Each prefix registered by the issue that builds its record | AIO-81 (`ao_`), AIO-112 (`ss_`), AIO-159 (`oq_`), AIO-224 (`vw_`), AIO-227 (`fp_`), AIO-985 (`jb_`), the commissioning issues (`cj_`, `ck_`, `sk_`, `tr_`), the notification issues (`ds_`, `ro_`), AIO-1185 (`ty_`), AIO-1186 (`tg_`), AIO-925 (`te_`), AIO-926 (`ah_`), AIO-979 (`at_`), AIO-984 (`co_`), AIO-1251 (`cc_`), AIO-1254 (`rk_`, `la_`), AIO-1002 (`es_`), AIO-1003 (`im_`) | As each is built |
| D7 | Wording: “node-local id” for program and deployment; journal table called `event` (done 2026-12-22) | `pg_`, `dp_`; `base_journal` | Docs sweep | Any time |
| D8 | Operations facts are not revisioned and cannot sit in the per-revision graph | As-of snapshot graph labelled with journal sequence and site revision | AIO-286, AIO-205 | v0.7.1 (AIO-286), v0.11 (AIO-205) |
| D9 | Nothing checks that an emitted IRI is a released term at the pin | Term ledger file plus a gate check and a generator refusal | New issue, Site model, v0.7.1, beside AIO-285 and AIO-286 | v0.7.1 |
| D10 | Kelva has ten case states, the ontology six plus verified | Mapping table with an exhaustive match and a test | AIO-210 | v0.5.1 |
| D11 | Ontology #43 cites a case’s rule by content id without the engine version | Ask the ontology lead to add the engine version, as #46 does | Relay, public-safe | Before #43 merges |
| D12 | Ontology #44 has no outcome for a write that got no answer | Ask for an *unknown* outcome | Relay, public-safe | Before #44 merges |
| D13 | Dangling cross-crate references can only come from a bug, and nothing would notice | Look for them in the daily check of the store, which has a node condition | AIO-1271, in the run of AIO-448 | v0.3.1 |
| D14 | Kelva has no namespace for its own terms; the export (v0.7.1) needs one for the claim levels | Owner decision, next section | AIO-281 | Before AIO-286 |

The record-kind rules and the new-crate checklist are restated for the specialists in the path rule `.claude/rules/data.md`.

## Owner decision

One question, answered by the owner on 2026-12-19.

| # | Question | Recommendation | Status | Answer |
| --- | --- | --- | --- | --- |
| 1 | Which namespace holds Kelva’s own terms, starting with its seven claim levels (AIO-281)? | `https://w3id.org/kelva/vocab#`, used before it resolves, as the ontology does with `oco:`; the redirect is registered when the repository is public. The other choices: `urn:kelva:vocab:`, which never needs registering but can never resolve; or a term under the open-control namespace, which ties a product’s terms to the engine project | Decided | `https://w3id.org/kelva/vocab#`, as recommended (owner, 2026-12-19). Used before it resolves; the redirect is registered when the repository is public. |

The registration itself is an outside item and is only noted in Linear, Low, unassigned.

## What was checked and what was not

Read on 2026-12-19:

- All 21 accepted notes in `kelva` `docs/design` at `development` fa49990, for every table, record, id and store rule.
- The merged code: `kelva-base` ids and clock, `kelva-points` point, sample and table, `kelva-runtime`.
- The build lead’s local branches, read only: `faults/record-answers-as-events` (AIO-70: `faults_event`, its opener and its codes) and `drivers/bacnet-read` (AIO-68: the driver contract’s `Sample`, and `kelva-points` depending on `kelva-drivers`).
- Linear: AIO-68, AIO-70, AIO-79, AIO-180, AIO-281, AIO-285, AIO-286 and the store and schema issues a search returned.
- `open-control-ontology` at `development` 5c10c32: `docs/design/modules.md`, `dist/modules.json`, open issues #34 to #54.
- The design project’s later notes not yet in the repository: alarm handling, notifications, units and time, performance budget, and the design lead’s answers to the build lead of 2026-12-19.

Not checked: the commissioning and notification build issues by number; the cost of `synchronous=FULL` and SQLite’s lock times on flash and on Arm (D4 measures them; since 2026-12-22 both are measured on an x86-64 cloud machine, AIO-1041); whether `rusqlite` in `kelva-base` changes the build time of crates that need only ids; the ontology’s per-module checks in #53 against an `operations` term, since none exists yet.
