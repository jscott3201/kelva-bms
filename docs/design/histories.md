# Kelva histories and trends design note (AIO-55)

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Accepted 2026-12-19. Design only: nothing here is built. The size figures marked measured come from the storage pass of 2026-12-22; every other size and time is an estimate until the bench measures it.

**Amended by [site-link.md](site-link.md) (AIO-51, owner, 2026-12-20).** A copy held off the node through the site link reads the manifest by cursor and states its cursor on each read; the node reports how far each paired off-site reader lags and raises a Node alarm when that lag nears the hot store's retention, so nothing is pruned before the copy has it.

**Amended by the storage pass (AIO-1041, owner, 2026-12-22).** The hot store keeps one compressed record per batch, not one row a sample, and reads of the hot span come from a compressed copy in memory. Measured, the row layout wrote about 580 MB a day at the edge load, over the 400 MB share of all history; the batch layout writes about 150 MB. With it go changes of the design lead: every batch is synced, sealed files use smaller row groups and are synced before the batches of their day are deleted, and “Expected size” follows the measurement.

**Amended by the alignment review (AIO-135, owner, 2026-12-20).** The copy to the site's archive target is a push the node makes (since 2026-12-21 it also carries scheduled bundles, owner, AIO-827, [configuration-identity.md](configuration-identity.md)), and [site-link.md](site-link.md) names it as the second scoped exception to its pull rule, beside log destinations. It goes through the egress guard. *(A hosted retention service still pulled then; see the next amendment.)*

**Amended for copies that another party keeps (AIO-135, owner, 2026-12-24).** The archive target is the one path or bucket the site names, and the bucket may be run by somebody else for it, so a hosted service either pulls through the two read calls or is that target. An option encrypts each history file to the site recovery key before it leaves (“Encrypted archive copies”). With it the design lead settled how a copy is checked, what a read gets for a span that only the archive holds, how such a span comes back, and what a restore does.

## At a glance

The node records every enabled point by default, keeps recent samples in SQLite, seals each day into immutable Parquet files with digests, and never deletes history unless a person writes a rule. Gaps are written down, so no reader has to guess whether a flat line was a steady value or a dead link.

*Diagram: Samples flow one way into sealed files, and every reader uses one read call (history data flow · collection, store, read)*

Samples move left to right and are never edited after sealing. Device logs and imports enter through the recorder and only fill gaps. Every consumer, including replay, reads through one call that states what was held and what was unknown.

**Status.** Accepted by the owner on 2026-12-19 as the baseline for the history service, Linear issue AIO-55, feature set FS-14. All nine owner questions are answered and listed near the end. The replay cost is a design estimate until the bench measures it; the size figures were measured on 2026-12-22 with synthetic samples (AIO-1041). Amended on 2026-12-19 with the corrections of the cross-feature reviews; the section “Amendments after the cross-feature reviews” lists each change and its source.

## What is already settled

This note designs inside decisions the owner has already made. It does not reopen them.

| Settled | Where | What it means for history |
| --- | --- | --- |
| All on-site history is open, with no retention cap and open export. Hosted long retention is commercial. | Owner, 2026-12-18 | The node never deletes history by default, and the stored files are themselves an open format. |
| The node is one Rust binary with no server dependency, and must later fit ARM hardware. | Platform outline; site node decision | No external database. The store is embedded and its writes are gentle on flash. |
| A point is a stable id (`pt_` plus a ULID). Its protocol address lives in a separate table. | Driver binding note (AIO-8), site model note (AIO-9) | A history is keyed by point id, so a rename or a new address does not start a new history. |
| Drivers push samples to the latest-value table. Each sample has a value, a quality, a source time and an age. History reads the sample stream directly. | AIO-8 and runtime host note (AIO-7) | History is a consumer of the stream. It never calls a driver for live values. |
| The node collects only enabled points. | AIO-8 decision | Only enabled points can have live history. |
| Units are converted at the binding, never in the driver. | AIO-8 | History stores values in the point’s own unit and records which unit that was; display units convert only at the API and the workspace. |
| Site model changes take effect as published revisions. | AIO-9 decision | A history records which site revision, by number and model section digest, each stretch was collected under. |
| A sequence commands equipment only after a shadow run with a divergence report. Replay over past data is part of verification. | Sequence deployment note (AIO-31), AIO-62 | History must turn stored samples into replay frames with the same input checks the live host applies. |
| Regulated compliance (21 CFR Part 11) is designed for now and certified later. | Owner, 2026-12-18 | Sealed history is immutable and carries digests. Nothing is edited in place. |
| Under overload the host sheds shadow instances, then fault rules, never active sequences. | AIO-7 decision | History must never slow a driver or a scan thread. When it falls behind it records a gap, it does not block. |

Metering and energy views (FS-21) and reports (FS-16) are out of scope here. This note stores counter values as collected and leaves consumption arithmetic to FS-21.

## The record: series, samples and gaps

A history is a series of samples for one source, and a gap is a recorded fact, never an absence a reader has to guess at. The service lives in the crate `kelva-history`.

### Series

A series belongs to one source. There are three kinds of source.

| Kind | Key | Example |
| --- | --- | --- |
| Point | The point id (`pt_...`) | A zone temperature read over BACnet |
| Derived point | The point id of the derived point in the site model | An aggregate over a declared population |
| Program output | The output’s published point id (AIO-194), which survives revisions of the same deployment | A shadow sequence’s damper command, a fault rule’s fault state |

Program output series let the divergence report and the daily conformance check read one store. A series is the point id plus its epoch number and takes no prefix of its own (AIO-17). Where a binding reads the value beneath a level (AIO-166), that value is recorded as its own series, the point plus the level, so replay does not feed the present value in its place. Alarms and events are not series: they belong to the alarms note (AIO-10). Command claims stay in the command ledger (AIO-15).

Each series has a value type fixed at creation: real (64-bit float), integer (64-bit, also used for multistate and enumerations), Boolean, or short text (capped at 256 bytes). A point whose type changes gets a new series epoch, described under identity below.

### Sample

| Field | Type | Meaning |
| --- | --- | --- |
| Time | Integer, microseconds since 1970 UTC | When the value was true. Node receive time unless the device supplied one. |
| Value | By series type, may be empty | Empty on a status mark. |
| Status | One byte | Two fields, kept apart as the point keeps them. Quality: ok, stale, bad (with its cause), down, disabled, never read. Device flags: in alarm, fault, overridden, out of service. |
| Origin | One byte | collected, device log, import. |
| Time source | One bit | Node clock or device clock. |

### Gaps are written down

A reader must be able to tell “the value did not change” from “the node did not know”. Three rules give that.

1. **Status marks.** When a point’s quality leaves ok, the recorder writes a sample with the new status and no value. The stretch until the next ok sample is a known gap with a reason.
2. **Heartbeat.** A series recorded on change still writes its current value at least once per heartbeat period (default 15 minutes). A reader may hold a value forward for at most one heartbeat plus a margin. Beyond that the value is unknown.
3. **Node marks.** At start, the recorder writes a gap mark on every series from the last committed time to the start time. Where the start time is the earlier of the two, as after a reboot with a clock chip that fell behind, the mark stands at the last committed time and says that its length is unknown; it never runs backwards. If the recorder itself drops samples under load, it writes an overflow mark with a count on every series that it records, because it is not told whose samples are gone.

Nothing is interpolated or filled in storage. Filling is a choice a reader makes at read time, and the read says so in its result.

## Collection

The recommendation is that every enabled point is recorded from the publish that enables it, with a policy chosen from its class, and that a person changes the policy only where the default is wrong. This is owner question 1.

In some building management systems (BMS) a point has no history until someone adds one to it, and each history has a record capacity that rolls over. That costs engineering hours and loses data nobody thought to trend. With no retention cap on site, the cheaper mistake is to record too much.

### Two recording policies

| Policy | A sample is written when | Used for |
| --- | --- | --- |
| On change | The value moves by more than the dead-band since the last written sample, or the status changes, or the heartbeat is due. A minimum spacing (default 1 s) bounds a chattering point. | Temperatures, pressures, flows, positions, setpoints, states, modes |
| On interval | The wall clock reaches an aligned instant (1, 5, 15, 30 or 60 minutes). The recorder writes the latest value and its status. | Meters, accumulators, anything a utility or a report expects on a fixed grid |

Defaults come from the point’s accepted class and quantity in the site model: a dead-band per quantity (candidate 0.1 K for air temperature, 1 % for a damper position, zero for a state) and on-interval at 15 minutes for meters. A point with no accepted class is recorded on change with a zero dead-band. The default table ships with the node as schema-checked text and is tuned on the bench before it is trusted. When a published revision first gives a point an accepted class, or changes it, the point's default policy follows the new class at once and starts a new series epoch, like any policy change; a policy a person set by hand is kept (design lead, 2026-12-21, [device-onboarding.md](device-onboarding.md)). The class change and the policy switch are one epoch, citing the site revision; the switch is journaled with that revision. A point bound as an input to a deployment keeps its zero dead-band while the deployment exists, whatever its class default says.

A policy change takes effect at once and starts a new series epoch, so a reader can see which rule produced each stretch. Recording policy is an operated field in the configuration note’s terms (AIO-17): a person with the right changes it at once, the change is journaled, and it never moves a site revision.

### Inputs of deployed programs

A point bound as an input to any deployment, shadow or active, is recorded with a zero dead-band while the deployment exists. Replay and the conformance check then see every change the driver delivered, not a thinned copy. This costs storage on those points only and is owner question 5.

### The path from driver to store

1. A driver pushes a sample to the latest-value table in `kelva-points` (AIO-8).
2. The same push then goes to the sample stream. The recorder holds one bounded queue on that stream.
3. The recorder applies the series policy and hands accepted samples to one writer thread.
4. The writer commits a batch to the hot store every 10 seconds on the edge and industrial PC classes and every 2 seconds on a server, or sooner when the batch is full ([performance budget](performance-budget.md), finding 2).
5. When the batch is stored, its samples join the copy in memory that reads use. So a read never shows a sample that a power cut could take back.

The queue never blocks the driver. If it fills, the oldest waiting samples are lost, and the recorder is told how many and not whose. It writes an overflow mark on every series that it records and takes the state of the points whose last change was lost from the latest-value table ([driver-binding.md](driver-binding.md), “The path of a sample”). A power cut loses at most the uncommitted batch, and the start-up gap mark covers it. That holds only because every commit is synced (`synchronous = FULL`): with `NORMAL`, SQLite may roll back batches it has already committed.

### Clocks

Every live sample is stamped with the node’s receive time on its wall clock, which follows NTP, plus the start counter and a sequence number. A forward jump beyond the lost time limit (a site setting, 2 seconds by default) that the monotonic clock did not see is recorded as a clock event, with the time lost once the loss is confirmed (AIO-405). A backward step larger than 2 seconds is recorded as a clock event, samples are stored with the times they were given, and the sequence number keeps two samples at one wall time apart. Replay frames carry their nominal instant and a wall label (AIO-7). A device-supplied time is used only for device logs (see backfill), with the measured offset between the device clock and the node clock recorded beside it.

## The store

The recommendation is a hot store in SQLite for recent samples and sealed, immutable Parquet files for everything older, read by a narrow reader written for this service. This is owner question 2. It confirms the platform outline’s proposal for storage and departs from it on one point: no DataFusion in the node for now.

### Options

| Option | For | Against | Verdict |
| --- | --- | --- | --- |
| SQLite rows only | Already the node’s state store. Simple, crash safe. | About 25 to 40 bytes a sample with a per-series index on disk. A large site reaches hundreds of gigabytes a year, which defeats “no retention cap”. | No, and since 2026-12-22 not for the hot store either |
| SQLite hot store plus sealed Parquet files | Columnar compression suits slow signals. The stored files are an open format that pandas, Polars, DuckDB and Spark read directly, so export is a file copy. Sealed files are immutable, which suits digests and offload. | Two tiers to merge on read. Late samples need a rule. | **Recommended** |
| DuckDB embedded | Reads Parquet, strong SQL and rollups. | A large C++ library behind unsafe bindings, in a binary that forbids unsafe code and must stay small on ARM. | Not in the node. Anyone may point DuckDB at the files. |
| DataFusion in the node | Pure Rust SQL over Parquet. | A heavy dependency for build time and binary size. The reads this service needs are a time range over named series, which Parquet statistics already answer. | Defer. Revisit when ad hoc query on the node is a real need. |
| An embedded time series crate (for example tsink) | Purpose built. | Small projects with private file formats. The store would no longer be its own open export. | No |
| An external database (TimescaleDB, InfluxDB) | Mature query and retention. | A second process to install, secure and upgrade. Breaks the one-binary rule and the path to controller hardware. | No |

Crate facts read on 2026-12-19: `parquet` 60.2.0 is Apache-2.0, `rusqlite` 0.44.0 is MIT, both inside the node’s licence policy. `rusty-haystack` already pins `parquet` and `arrow` 59.3.2, so the stack is known to the owner’s other code.

### Hot store

One SQLite database, separate from the node store (the one SQLite file for configuration, the ledger and the journal) so history load and history disk use cannot hurt control state. Write-ahead logging, one writer thread, batched commits.

| Table | Holds |
| --- | --- |
| `series` | Series number, source kind and key, value type |
| `series_epoch` | From-time, unit, recording policy, binding reference (bn\_ id), site revision number and model section digest, reason for the new epoch |
| `hot_batch` | One row per batch, in arrival order: UTC day, first and last time, start counter, first and last sequence number, sample count, and a body. The body is its format revision (1), then one zstd frame with its content checksum, holding the samples in columns (series number, time, sequence number, value, quality, flags, origin, time source), sorted by series and time |
| `damaged_batch` | One row per batch that could not be read: its number, when that was found |
| `segment` | One row per sealed file: name, tier, time range, row count, number of the last batch row it holds (day and late files only), SHA-256, previous digest, state (sealed, superseded, archived, removed, lost with the old box), until when a file fetched from the archive stays or that a person brought it back, when it was last checked |
| `archive_copy` | One row per copy at the archive target, catalog and rollup files included: file name, target, object name, digest of the plain file, digest and size of the bytes sent, every recipient's key id or none, state (sending, verified, lost), when it was last read back |
| `seal_job` | The note of the seal job under way, at most one row (“Sealed files”) |
| `annotation` | Series, time range, kind (invalid, note), reason, who, when |
| `log_cursor` | Per device log or import job: where the last read ended |

**A batch.** A row holds samples of one UTC day. A batch that touches more days, at midnight, after a backfill or after a corrected clock, is written as one row for each of them, in one transaction. A batch has at most 65,536 samples and 4 MiB before compression, and commits early at either limit. A body is hostile input like any stored file: the reader refuses one that is larger, has a format revision it does not know or fails its checksum, and never panics. The description of the body is part of the layout digest ([data-and-service-patterns.md](data-and-service-patterns.md), “Layout check instead of version numbers”), so a changed encoding cannot pass for the old one.

**A commit whose outcome is not known.** The writer keeps the batch, and in the next change it looks for it by start counter and sequence range, and stores it if it is absent. Its samples join the copy in memory only then. Samples that arrive meanwhile wait in the recorder's bounded queue, whose overflow is marked as a gap like any other.

**The copy in memory.** The samples of the days not yet sealed, up to 1.25 days since a day closes 6 hours after its midnight, are also kept in memory: per series, in compressed chunks of up to 120 samples, with the newest chunk open. Reads of the hot span and the seal job use this copy and not the file. Measured, a closed chunk costs 5.9 bytes a sample, so the copy takes about 27 MB at the mid-size site and 1.1 GB at 100,000 points, plus the open chunks (at most about 14 MB and 290 MB). The index it replaces took 73 MB and 3 GB and still sent every read to the disk. A sample that arrives out of time order goes to a late list of its series, which closes as a chunk of its own at 120 samples, so chunks may overlap and a read merges them. The copy has a limit, the setting `history.copy.limit`: 80 MB on the edge class, 700 MB on an industrial PC and 2.8 GB on a server, about twice what the design load needs. It covers the closed chunks: open chunks always stay and are not counted. It may be set from 16 MB to twice the default of its class; lower is safer, because a smaller copy costs speed and never data. A change takes effect at once: under a lower limit the oldest chunks leave, and a higher one fills as new samples come. Its group is Supervision and resources. Past the limit the oldest chunks leave memory, their span is read from the batches, and those answers are marked as slower.

**At start.** The copy is rebuilt in the background from the batches, so the API answers on time; a day at the mid-size site took about 0.3 s to read and decode on an x86-64 cloud machine. Until it is ready, a read decodes the batches whose time range it touches and its answer is marked as slower. Reads that wait at the same time share one pass over the batches, so many charts cost one decoding and not one each. Writing goes on meanwhile, and no new seal run starts. Live samples need no duplicate check, because each carries the start counter and a sequence number. A backfill (device logs, imports) waits for the copy and uses it to find an existing sample before inserting; for a span that has left memory it reads the batches, and for a sealed day the sealed and late files.

**A damaged batch.** The span of a batch that cannot be read, first to last time, becomes a gap mark on every series with the reason “batch unreadable”. It is marked once, by a row in `damaged_batch`, in the transaction that writes the gap marks, so a later start skips it and writes them no second time. The mark is a row of its own because SQLite reads a whole row to change or delete it, and fails on one with a damaged page. It raises the node health condition for the store, and the day is sealed without it. A marked batch stays, also after its day is sealed, until a person clears the condition. At most 16 MiB of them are kept; past that the oldest leaves first, and the log says so. One that cannot be deleted stays for good and is not counted: a delete that fails on a row marks it, leaves it and goes on with the others.

**Why not a plain append file.** The same batches appended to a file of our own wrote 39 MB a day instead of about 150. SQLite is kept because the batches then commit with the catalog in one transaction, and recovery after a torn write is SQLite's and not ours. The body is the same either way, so the choice can be revisited if flash wear on the edge reference box asks for it (AIO-136).

### Sealed files

A day closes 6 hours after its UTC midnight, which leaves room for late samples. The seal job walks the day’s series in series-number order, a run of series at a time sized to one row group of at most 131,072 rows; monthly files use the same size. In the storage pass, one series' day read in 2 to 3 ms from groups of that size and in 13 to 14 ms from groups of a million. It takes each series from the copy in memory, in time and sequence order, and writes the row group. Beyond that copy, memory stays bounded by one row group whatever the site size. Where part of a day has left memory, the job decodes the day's batches once for each run of series whose samples fit 64 MB on the edge class and 256 MB on the others, and writes several row groups from each. That is two passes at the edge load and about 20 for a server's day, and costs read time and not writes.

**From batches to a file, without a moment in which a stop loses the day.** One job runs at a time, and it keeps a note in the history SQLite file, in a table with one row.

1. **The note.** When a day closes, one transaction writes what this run will make: the day, the number of its last batch row, the sample count of its rows up to that number that are not marked as damaged, the name of the file, and a random number of the run. Rows of that day with a higher number hold late samples. They stay in `hot_batch` and in chunks of their own in the copy, and the next daily run writes them to a late file by these same steps, so a late row never changes a count under the job.
2. **The file.** The job writes the catalog file and then the sealed file under temporary names, the sealed file with the run's number in its metadata. It syncs both, gives them their names, the sealed file last, and syncs the directory. It never gives a file a name that exists: a name has the day, the kind (day, late or month), the node version and a running number, and the call that sets it fails when the name is taken.
3. **The check.** It reads the sealed file back, takes the digest from what it read, and compares the sample count with the note's.
4. **The record.** One transaction adds the file's row to `segment`, with its digest and the number of the last batch row it holds, and clears the note. From here the day is sealed. A row of that day up to that number is no longer read or counted, whether it is still there or not, and its chunks leave memory.
5. **The delete.** The job deletes those rows in chunks, each a transaction of its own. In one transaction, a server's day took 0.7 s on a fast cloud machine, too near the 2 s guard for a slow disk.

**What a stop, an error or an older file leaves.**

| When | What is there | What happens |
| --- | --- | --- |
| Before step 1, or in it | Every batch | The run starts at step 1 |
| In step 2 | Every batch, the note, perhaps a temporary file or a catalog file with no sealed file | The next start removes the temporary file, and the run starts again at step 1 with a new name and a new number |
| After step 2, before step 4 | Every batch, the note and the whole file | The next start syncs the directory, because a name that is there may not be on the disk yet, and goes on at step 3, before the copy is rebuilt, if the file carries the note's run number and count. If not, the file is not of this run: it stays, and the run starts again at step 1 |
| Step 1 or 4 ends as “not known” | One of the two states around it | The job looks for its run number in the note, or for the file's row in `segment`, in a new change, and then goes on or does the step again |
| In step 5 | The row in `segment`, some batches | The next start deletes the rest. No read shows a sample twice, because reads pass over those rows from step 4 on |
| An I/O error or a full disk in step 2 or 3 | Every batch | The run ends, removes what it wrote, and is tried again with the next daily run. It never syncs the same file a second time after a failed sync |
| The count differs in step 3 | Every batch | The run removes the file it has just written, raises the store's health condition and starts once more at step 1, from the batches alone, which also finds a batch that has become unreadable. If the count differs again, the day stays in the hot store, readable, until the next daily run |

**What the job may delete.** A temporary file of its own, a file that the same run wrote and has not recorded, and batch rows that a row of `segment` covers. Nothing else, and never a file that has a row, whatever a count says. So a sealed file with no row in `segment` is kept. It is what remains when the history SQLite file was lost, restored from an older copy or rolled back, and it may be the only copy of its days. The store's health condition names it, no read uses it, and only a person takes it in or removes it. Taking it in adds a row for it when the store holds nothing of its span, and otherwise fills gaps only, as an import does. A row whose file is missing raises the same condition, but for a file that the archive target alone holds or that a restore did not bring (“Copies at the archive target”). Catalog and rollup files have no row of their own and follow their sealed file.

The writer gives each batch row its number, always higher than any number that `hot_batch`, `damaged_batch`, `segment` or the note names, so a number is never used twice, also after a day's rows are gone.

These steps were walked with a small model that stops them before and after each operation, lets a power cut take back a name that was not synced, and also brings back older copies of the SQLite file, 50,000 random runs with stops alone and as many with older copies: no sample was lost that a batch or a named file still held, and with stops alone none was read twice. The model stands for the order of the steps. The kill tests of the build and the power cut test on the box prove the rest. Reading back in step 3 sees the system's cache and not the flash, so it finds a mistake of the job; the syncs in step 2 are what make the delete safe, and the daily check finds decay.

**The daily check.** Once a day the node runs SQLite's integrity check on the history SQLite file, and reads sealed files again against their digests, those that were read longest ago first: a thirtieth of all their bytes a day, so every file is read within about 30 days, at 20 MB/s at most ([node-lifecycle-security.md](node-lifecycle-security.md), “Health, logs and the support bundle”). A file whose digest differs is kept and marked in its row, and an answer that uses it says so.

| Column | Type and encoding | Note |
| --- | --- | --- |
| `series` | Text, dictionary | The source key itself, so a file is readable without the node |
| `t` | Int64 microseconds UTC, delta | Sorted within a series |
| `real`, `int`, `bool`, `text` | One nullable column per value type; `real` with byte stream split | Only one is set per row |
| `quality, flags`, `origin`, `time_source` | Small integers, run-length | Mostly constant, so close to free |

Rows are sorted by series, then time. Row group statistics on `series` and `t` let a reader skip to the series and range it wants. Compression is Zstandard. File metadata carries the site id, the format revision (1, changed in place until the first candidate of v0.12; from then a sealed, late or catalog file keeps the revision it was written with for good and is never converted, and every build reads every revision the node has written, owner, 2026-12-21, [data-and-service-patterns.md](data-and-service-patterns.md)), the node version that wrote it and the site model revisions spanned. A catalog file written beside each sealed file lists the series in it with name, unit, class and equipment at seal time, so a folder of files is useful to an analyst with nothing else.

Each `segment` row holds the digest of the row before it, so the manifest is a hash chain. A sealed file's name carries the node version that sealed it. A sealed file is never edited and never converted, so the chain and every copy off the box stay valid by digest; the manifest's SQLite file converts with the layout number and keeps its digests. Late samples for a sealed day go to a small late file for that day. A day may have several, because two devices may bring their backlog on different days, and compaction later writes one merged file and marks the old ones superseded.

### Rollup files

At seal time the job also writes a rollup file: one row per series per 15-minute UTC bucket with minimum, maximum, time-weighted mean, last value, sample count and coverage (the fraction of the bucket with a known value). Rollups are derived and rebuildable. They are never the record. Fifteen minutes is the base because every time zone offset in use is a multiple of it, so hourly, daily and monthly figures in site local time are sums of whole buckets.

## Expected size

A mid-size site should need roughly 8 to 10 GB of disk a year, which a commodity SSD holds for decades. The figures below are arithmetic on bytes per sample measured on 2026-12-22 with synthetic samples (AIO-1041); AIO-123 repeats the measurement on the bench.

Measured: sealed Parquet cost 5.7 to 6.5 bytes a sample. Times took most of it, and the test gave every sample a time of its own, which is the worst case. With one receive time shared by everything read in a poll it cost 3.4 bytes, so real sites may land lower. A batch costs about 42 bytes a sample written, half of it to the write-ahead log, and about 21 on disk at the mid-size rate; small batches cost more a sample and large ones less, because SQLite fills whole pages. Rollups are assumed to add about 10 % to sealed size.

| Site | Enabled points | Average rate per point | Samples a year | Sealed a year | Hot store at any time |
| --- | --- | --- | --- | --- | --- |
| Small (one air handler, 20 zones) | 500 | 1 every 2 minutes | 0.13 billion | 0.7 to 0.9 GB | about 15 MB |
| Mid (school or office) | 5,000 | 1 every 2 minutes | 1.3 billion | 7 to 9 GB | about 100 MB |
| Large (campus building, plant) | 25,000 | 1 a minute | 13 billion | 74 to 85 GB | under 1 GB |

What this means for hardware:

- **Commodity Linux.** A 256 GB SSD holds the large case for two to three years and the mid case for longer than the hardware will live.
- **ARM controller hardware.** 64 GB of eMMC or SSD, the floor of the edge class, holds the mid case for about five years but not the large case, which needs an external disk or an archive target. So at the edge the disk fills before the flash wears out, which the budget puts at about 10 years ([performance-budget.md](performance-budget.md), “Assumptions on top”). Write volume is the other limit on flash: the mid case writes about 150 MB a day to the hot store plus about 25 MB of sealed file and rollups, well inside the 400 MB share, but it should be measured on the edge reference box (AIO-136).
- **Memory.** The recorder keeps one small struct per series (last written value and time). The seal job and the reader work one row group at a time. A budget of 64 MB for the service at the mid size, beside the copy of the hot span, is a target to verify.

The bench should replace these numbers. One follow-up issue records a simulated site for a week and reports bytes per sample by point class, seal time, and read time for a one-year chart.

## The use cases the store is designed around

The store exists to answer a known set of questions quickly and honestly, and each design choice above traces to one of them. If a use case here is wrong or missing, the design should change before the code does.

| Who | What they ask | What it needs from history |
| --- | --- | --- |
| Operator | What did this zone do last night? Why was it cold at 7? | Several points on one chart for the last day or week, in under a second, with gaps and overrides visible. Served from the hot store and the newest daily files. |
| Operator, technician | Is this week different from last week? | Rollup reads over weeks with minimum and maximum, so a short spike is not averaged away. |
| Integrator at commissioning | How does this loop respond when I step the setpoint? | Samples every 1 to 5 seconds on a few points for an hour. A timed fast capture: chosen points recorded with a zero dead-band at the driver’s fastest rate until an end time (default 1 hour), then back to their policy. |
| Energy manager | What was the 15-minute demand and the monthly use? | On-interval series on an aligned grid, coverage on every figure, wide CSV for utility and report templates. The arithmetic itself is FS-21. |
| Fault detection | What did the inputs look like when this fault was raised? | A window of the rule’s input series attached to the fault by reference, not by copy. Program output series for the fault state. |
| Sequence verification | Would this program have behaved on last winter’s data? Does it still match the trended outputs? | Replay frames and the conformance comparison, from samples recorded without thinning. |
| Data specialist | Give me everything for these air handlers for two years. | Bulk export as files that open directly in Polars, pandas or DuckDB, with a catalog that explains each series. |
| Agent | Summarize how this plant ran last month. | Rollups with coverage first, narrow raw windows second, and gaps stated in the data. |
| Owner, auditor | Has this record been changed? How far back does it go? | Immutable sealed files, a digest chain, annotations in place of edits, no silent deletion. |
| Hosted and fleet services (commercial) | The same questions across many sites and many years. | Sealed files as the unit of transfer. The store that answers cross-site questions lives off the node. |

Two things follow. Most questions on a node are about recent data on a handful of points, or a long range at coarse resolution; both are served without a query engine. The questions that want free-form query across everything are the data specialist’s and the fleet’s, and they are served by open files off the node.

## Rust data tooling: Arrow, Polars and a time series database

The node’s read path is built on Arrow from the start, Polars and DataFusion are tried on the bench before either goes into the node, and a time series database is a question for a service off the node.

| Tool | What it is | Where it fits | Position |
| --- | --- | --- | --- |
| Arrow (`arrow` 60.2.0, Apache-2.0) | The standard in-memory columnar format, with compute kernels for filtering, sorting and aggregating | The `parquet` crate already reads into Arrow record batches. The read path passes record batches end to end, and the API can stream them as Arrow IPC so Python, Polars and DuckDB clients parse nothing. | Adopt. It arrives with Parquet. |
| Polars (`polars` 0.55.2, MIT) | A dataframe engine with lazy queries over Parquet, time-window grouping and as-of joins | As-of joins are exactly the aligned read, and time-window grouping is the rollup. It is also the natural tool for specialists working on exported files. | Trial on the bench for the node. Recommend it to users off the node now. |
| DataFusion (`datafusion` 56.0.0) | A SQL query engine over Arrow and Parquet | Free-form SQL on the node, if that becomes a real need | Same trial |
| A time series database | A server built for ingest, retention and query at scale | Many sites, many years, many concurrent readers: a service off the node | Not for the node |

The bench trial writes the aligned and rollup reads three ways (Arrow kernels by hand, Polars lazy, DataFusion) against one recorded data set and reports binary size, build time, peak memory and read time on x86 and ARM. The node takes the smallest tool that meets the read targets. A second engine can be added later without touching stored data, because all three read the same files.

No time series database was evaluated for this note. What this design guarantees any of them is a clean feed: immutable Parquet segments with digests, a catalog and a manifest, which any of them can ingest.

## Reading

One read call serves the workspace, the API, export and replay: a list of series, a time range and a shape. It merges sealed files, late files and the hot store, so a reader never needs to know where a sample lives.

| Shape | Returns | Served from |
| --- | --- | --- |
| Raw | Samples as stored, with status and origin | Sealed files and hot store |
| Aligned | One value per series at each instant of a grid, with a per-cell state: value, held, or unknown | Raw samples, held forward under the rule below |
| Rollup | Per bucket: minimum, maximum, time-weighted mean, last, count, coverage | Rollup files for whole buckets, raw samples for the edges and for today |

A span that only the archive target holds is named in every answer and never looks like a gap in recording (“Reading what only the archive holds”).

### Rules a reader can rely on

- **Hold, do not interpolate.** An aligned value is the latest sample at or before the instant. It is held for at most the series’ heartbeat plus a margin, or until a status mark. After that the cell is unknown. Linear interpolation is offered for charts only and is labelled in the result.
- **Coverage travels with every aggregate.** A daily mean over 9 known hours says so. A caller may set a minimum coverage below which the bucket returns no value. This follows the ontology decision that an aggregate over a declared population returns no value when a member is missing: a number that silently ignores a hole is not offered.
- **Marked-invalid spans are left out by default.** A caller may ask to include them. See retention for annotations.
- **Time zones.** Storage is UTC. Day, week and month buckets use the site’s time zone from the site model, including daylight saving days of 23 and 25 hours.
- **Units.** A read returns the unit of each epoch it crosses. If the unit changed inside the range, the reader converts to the newest unit where the conversion is in the node’s unit table, and otherwise returns the stretches separately.

### Limits

Every read is bounded before it runs: a ceiling on series times buckets, a ceiling on raw samples per page, and a time budget. A read over its limit is refused with a typed error that names the limit, or is paged. A chart of a long range uses rollups, drawing the minimum and maximum of each bucket so short spikes stay visible.

Live charts do not poll history. They take recent samples from history once and then follow the API’s event stream (AIO-18).

Saved trend views, chart styling and comparison layouts belong to the operator workspace (FS-15). The history service only guarantees that the three shapes above are fast and honest.

## Identity across renames, rebinding and replaced devices

A history follows the point id, and the point id never changes, so renames and moves cost nothing. What can change under a point is recorded as a new epoch of the same series, not as a new series.

| Event | What happens to the history |
| --- | --- |
| Point or equipment renamed, moved to another space | Nothing. Names are labels read from the site model at read time and written into each catalog file at seal time. |
| Point’s class or owner changed in a published revision | New epoch citing the site revision number and the model section digest. Samples continue. The recording policy default is re-evaluated. |
| Point rebound to a new address on the same device | New epoch naming the binding. Samples continue. |
| Device replaced (AIO-8: bindings suspend until a person confirms or the known device is back) | Status marks cover the suspension. On confirmation of the other device a new epoch starts, with the reason “device replaced”; when the known one is back the epoch goes on. |
| Unit changed | New epoch with the new unit. Reads convert or split, as described under reading. |
| Value type changed (analog becomes multistate) | New series under the same point id, linked to the old one. The two are not merged. |
| Point disabled | A disabled mark, then no samples. History is kept. |
| Point deleted from the site model | History is kept and stays readable by id, shown as retired. Removing it is a retention action a person takes, never a side effect of a model edit. |
| Two points found to be the same physical point | Not merged automatically. A person may link them, and reads can then follow the link. |

The epoch table is small and is the answer to “why does this trend look different after March”: every change of unit, policy, binding or model section is a dated row with a reason.

Point ids are never reused (AIO-9), so a new point can never inherit an old point’s history by accident.

## Backfill from devices and import from an existing BMS

Samples that did not come through the live stream enter by two doors, and both obey one rule: they fill only where the node has no collected sample, and they are marked with their origin. A backfilled or imported sample never replaces a collected one.

### Device logs (store and forward)

The node keeps no buffer inside a driver. When the node or the network is down, the only copy of that period is in the field: a controller’s BACnet Trend Log, or the history of a supervisor.

- **BACnet Trend Log.** `bacnet-ops` already reads Trend Log, Trend Log Multiple and Event Log objects in pages with a resumable cursor by sequence number, one request at a time under the device’s rate limits (`Device::read_trend`, read in the code at rusty-bacnet `f7b6df9`). A point’s BACnet row may name the log object that trends it. A person sets it by hand at review until the stack's inventory reports what each Trend Log logs (rusty-bacnet #3144, below); from then the node proposes the pairing and a person accepts it (design lead, 2026-12-21, [device-onboarding.md](device-onboarding.md); it was a binding field, but bindings are per consumer and backfill is per point). After a gap, and on a slow schedule, the node reads forward from its stored cursor and fills the gap.
- **Haystack.** The driver reads with an ordinary `hisRead`, one short range at a time, and continues from the last sample it stored. The client’s `his_read` holds the whole reply in memory, so the size limit of the node’s own HTTP client is the bound. The client’s streamed read (`his_read_stream`) does not serve here: it accepts only the reply format of rusty-haystack’s own server and refuses an ordinary one (tried with 0.10.1 against a local stub on 2026-12-23). An ordinary reply in bounded batches is asked of the stack ([driver-binding.md](driver-binding.md), “What this asks of the engine, library and drivers”).
- **Modbus.** Has no log concept. A Modbus gap stays a gap.

Device clocks are often wrong. At each log read the node records the difference between the device’s clock and its own, stores the corrected time, and sets the time-source bit. A log record older than the series’ first epoch, or one the device marks as a failure or a time change, is kept as a status mark, not a value.

Device log backfill is designed here and proposed for after the first read-only milestone. That is owner question 6.

### History from an existing BMS

A site that already runs a BMS has years of history the node should be able to show. Three routes exist, in order of preference.

| Route | Needs on the BMS | Notes |
| --- | --- | --- |
| Haystack history read | A Haystack server on the BMS | Pulls by point, resumable, and keeps status. The same code as live Haystack backfill. |
| BACnet | Histories exported by the BMS as Trend Log objects | Works with the BACnet driver the node already has, but only for histories someone exported. |
| File import | A chart or history export to CSV from the BMS | Always available. Needs a mapping from each history name to a point id. |

oBIX is not used: it was dropped as a protocol. The BMS’s own history database files are a private format and are not parsed.

The import door is general and not tied to one product: an import job takes CSV or Parquet in the node’s documented shape plus a mapping file, runs as a draft that reports how many samples each point would gain and what it would skip, and lands only when a person accepts it. Name matching, and which route a site uses, belong to the BMS coexistence note (AIO-19). The proposal for timing is owner question 7.

## Retention, compaction and a full disk

The node keeps every sample until a person writes a rule that says otherwise. No default deletes or thins history.

### Compaction

Compaction changes how samples are packed, never which samples exist. After 60 days, a month’s daily files and late files are rewritten as one monthly file in the current format revision with a new digest, by the steps of the seal job (“Sealed files”): its note names the files that go in, the count is the sum of theirs, and the transaction that records the monthly file marks them superseded. Only the row of a day or late file has a batch number. The row of a month file, and of a file that a person took in, has none and covers no batch, so a late sample that still waits is never taken for sealed. The rows it supersedes go on covering theirs. Only after it are they removed, and a later run removes any that a stop left. A month with a file missing is not compacted. The monthly file's metadata lists the digests of the files it replaces, so after a rollback the health condition can say which missing files an unrecorded one holds. Fewer, larger files compress better and open faster.

In the same way a file that a retention rule or the archive lets go leaves the disk only after the transaction that marks its row removed or archived, and a later run finishes what a stop left.

### Retention rules

A site may add rules, each scoped by point class, equipment or series kind: keep raw for N years, then keep rollups only; or delete after N years. A rule is configuration with an author and a date, its first run is a preview that lists what it would remove, and each run is an audit record. With no rules, nothing is removed.

### Corrections

Stored samples are never edited or deleted one by one. A person with the Mark history invalid right ([settings-and-rights.md](settings-and-rights.md)) may mark a span of a series invalid, with a reason. The annotation is kept beside the data, reads leave the span out by default, and the raw samples remain for anyone who asks for them. This is owner question 4. It fits the Part 11 direction, where a record is corrected by a signed addition and not by erasure.

### When the disk fills

History has its own disk budget, separate from the node’s state, so history can never take space that control needs.

| Free space in the history budget | Behaviour |
| --- | --- |
| Plenty | A capacity view shows the growth rate and the projected date the budget fills. |
| Under 20 % or under 90 days at the present rate | An alarm, repeated weekly. |
| Under 5 % | Files fetched from the archive go first (“Reading what only the archive holds”). Rollup writing and compaction stop. Recording continues. A second, higher alarm. |
| Reserve reached | What is left of the fetched files goes first. Then recording stops and every series gets a gap mark with the reason. Beyond those files nothing old is deleted. Recording resumes by itself when space returns. |

The alternative at the last step is to delete the oldest files to keep recording. The recommendation is to stop, because silent loss of old history breaks the “no retention cap” promise without anyone choosing it, and a site that prefers rolling storage can say so with one retention rule. This is owner question 3.

### Archive targets and hosted retention

Sealed files and the manifest are the whole interface. Apart from the archive target that the site names, which the node pushes to (below), anything that holds history off the node does two things: list the manifest after a cursor, and fetch a file by its digest. Both are ordinary read calls on the node’s API, under a read grant, and work over the site link.

- **Open, on site.** The node can copy sealed files to the one archive target the site names: a mounted path or an S3-compatible bucket, its own or one that somebody else runs for it. The node treats every bucket alike and knows none by name. The copy is read back and verified against the digest. Scheduled bundles use the same target and client: each is verified by digest after the copy and removed from the box only then, unless the bundle retention cap forces it earlier with a node alarm, and the target keeps them under its own retention ([configuration-identity.md](configuration-identity.md)). The bucket's client goes through the egress guard and is an outbound row of the exposure statement; its trust anchors are the key register's archive target purpose, and the target and its credentials are an Administrator's authority change ([settings-and-rights.md](settings-and-rights.md)). A store beside the node or on another machine of the site is at a private address: the target may allow exact private addresses of its own, never loopback, link-local, the node's own addresses or a field subnet, as a log destination may ([logging.md](logging.md)). A mounted path, NFS or SMB included, is the operating system's mount: the node writes files to it, and no node-side guard sees that traffic. A site rule may then drop the local copy after N years, once the copy has been read back again, and the catalog keeps listing the archived span and where it went.
- **Commercial, hosted.** A hosted retention service pulls through the same two calls, or is the bucket that the owner names as the archive target. It gets no private hook and no format of its own. What is paid for is the storage, the long horizon and whatever is built on many sites’ data.

The archive target is in open core (owner decision, question 8), encrypted copies included. It follows the pattern already set for remote access: self-hosting open, the hosted service commercial. The node speaks the S3 protocol as a client, proposed through the object\_store crate (0.14.3, MIT or Apache-2.0), so any S3-compatible store works. It is taken with `default-features = false`, `aws-base` and `aws-lc-rs` and given the node's own HTTP client as its `HttpConnector`; its `aws` feature brings `reqwest` and a licence that `deny.toml` refuses (checked 2026-12-23). One gap is open: S3 takes the condition “only where none exists” for an upload in parts too, but the crate's own upload in parts finishes without it (0.14.3, read 2026-12-24). So the node makes that last call itself, or the crate gains it first. S3 takes at most 5 GB in one piece. RustFS, an S3-compatible object store written in Rust, is the first candidate for a site to keep buckets on, and is the store the bench should test against. From its repository page (a copy dated 2026-10-30): RustFS is a server, not a library to embed, licensed Apache-2.0, with a single-node mode, and its build targets Linux on x86-64 and arm64. The page states no minimum hardware, and its S3 coverage is tracked in a compatibility matrix that was not read. So it runs beside the node or on another machine, and the node stays a plain S3 client. Its footprint on a small machine and its release maturity are still to check on the bench.

### Copies at the archive target

The owner decided that a site has an archive target of its choice, that somebody else may run its bucket, and that the copies may be encrypted (AIO-135). The rules in this section and the two after it are the design lead's (2026-12-24). Their amounts and times are constants of the build, not settings.

Whoever runs the bucket can delete, change or hold back a file at any time, so what comes back from it is hostile input, and every exchange with it has an end.

- **Names.** Every object lies in a folder with the site's id, history and bundles apart. The node writes an object only where none exists, and never overwrites or deletes one. If the name is taken, it reads that object back: the bytes it meant to send count as its copy, for a lost connection may have hidden that they arrived. Anything else stays, and the copy goes out under the next free number. After three taken names it fails until the next day, with a Medium node alarm.
- **The record.** `archive_copy` has one row per copy (“Hot store”). The row, with the object's name and the digest of the bytes to send, is committed before the first byte leaves. Temporary files of the archive have a directory of their own, so the seal job never takes one for its own.
- **The check.** After sending, the node reads the whole object back and compares its digest. A checksum that the bucket reports is not enough. Only then is the copy verified. On a mounted path this first read may come from the system's cache, so there it finds a mistake of the job and not a fault of the disk.
- **Before a local file goes,** for a retention rule or at the end of a fetch, the node reads the whole object back again, in the same run. A copy that is missing or different no longer counts, raises a Medium node alarm, and is made again from the local file, which stays.
- **Bounds.** The node stops reading at the recorded size. An attempt that moves less than 1 MB in a minute ends, in both directions. Read-backs take at most 10 GB a day on the edge class and 100 GB on the others, and the copying or the retention run goes on the next day where it stopped.
- **When the target stays away,** no local file goes. After three days a Medium node alarm says so, and the alarms of a filling disk (“When the disk fills”) then name the archive as the reason. The form that sets the target says that recording can stop because of it.
- **The test at the setup** writes one object in one piece and one in parts, as large files are sent, and then tries to overwrite both. A store that allows it is refused. The node removes the parts of an upload that broke off. Where its key may not, a rule of the bucket has to, and the form says so.
- **What stays there.** The copies of day files stay beside that of the month they were merged into, so a site pays for both until a rule of its own bucket removes the older ones. Once a local file went, nothing on the box can bring it back if the bucket loses it. The form that adds a bucket and the preview of a retention rule say that whoever runs the bucket can still delete the only copy.

**After a restore,** the store may name files that the new box does not have, and the bucket may hold files that the store does not name.

- **Files that the bundle did not bring.** A configuration bundle has the manifest and no history files. A row whose file is not on the box becomes `archived` where a verified copy exists, or where a file in the site's folder proves to have the digest that the row lists. The others become `lost with the old box`, in one journal entry. Neither raises the store's health condition.
- **Files copied after the bundle was made** are in the site's folder without a copy record. The restore lists them, within a bound on their number, for a person to take in as an import that fills gaps only. One whose digest a row lists is proven by it (above). The others are marked as not provable, since no digest of them came with the bundle.
- **A replacement** keeps the site's id and so its folder. An old box that still runs cannot overwrite what the new one writes, nor the other way round, but both would fill the folder. The restore screen says to withdraw the old box's credentials.
- **A copy** has a site id of its own, and its archive target is off until an Administrator sets it up again. So a bench never sends its history to the building's bucket.

### Reading what only the archive holds

An ordinary read never waits for the archive: a month's file is about 0.7 GB at a mid-size site, up to 7 GB at a large one and up to 29 GB on the server class, and its digest covers the whole file. A read answers at once with what the box holds and names each span that it does not, with the reason: `archived`, `archived, encrypted`, `archived, copy lost` when the last attempt found it missing or different, or `lost with the old box`.

| Reader | What it gets for such a span |
| --- | --- |
| Raw | The span with its start, end and reason, and no samples |
| Aligned | Unknown cells with the reason. No value is held into the span or out of it |
| Rollup | Whole buckets from the local rollup files where a rule kept them. Otherwise the span is not covered, so it lowers the coverage and a minimum coverage works as for any hole |
| Charts | A marked stretch with the reason and, where it can be fetched, the act that does so |
| Energy figures | What rollups give: a figure under its minimum coverage has no value. A month already closed keeps its figures |
| Exports | The span and its reason in the manifest, or as a row in the long CSV and empty cells in the wide one. An export says at the start that it is not complete |
| `hisRead` | One `NA` row at the start of the span |
| Replay of a program or a fault rule | Refused before the first frame, naming the span and the reason, as is the daily conformance check |

**Fetching a span** is a job ([agent-tools.md](agent-tools.md), “Long work is a job”). Whoever may read history can start one, an agent under its grant, and sees its size and expected end first.

- **A pace for the day.** Fetches take 2 GB a day on the edge class and 20 GB on the others. A job goes on over as many days as it needs, and after a restart, from the last part on disk. So no file is too large for a day: 7 GB take four days on the edge class, and 29 GB take two on a server.
- **A limit for the year.** On the edge class and the industrial PC that pace is above the whole daily write budget ([performance-budget.md](performance-budget.md)). So fetches are an exception to it and counted by themselves: in 12 months at most 30 GB on the edge class, 300 GB on the industrial PC and 1.5 TB on a server, under a tenth of what the budget lets each class write. That is over three years of history at the size of site each class is meant for. An open job reserves its size. A job that goes over the limit needs an Administrator, who sees what it adds.
- **Room.** A job that would leave less than 10 % of the history budget free is refused, with the room that is missing and the longest part of the span that fits. A running one pauses there.
- **Turns.** Three jobs may be open and one file moves at a time. A person's job goes before an agent's, and then the one with the least left, which pauses a larger one inside a file if need be. So a day from last year does not wait behind five years. Agents together have one of the three places, a quarter of the pace and a quarter of the year.
- **The end.** After an attempt that failed or was too slow, the next one waits, at first a minute and at most an hour. The job ends at a deadline set at its start: twice its expected time, plus seven days. Time spent waiting for its turn or for room does not count. A target that is slow, silent or gone is the same case, and one that sends a byte a day gains nothing. What was fetched by then stays, as below, a partial file for seven days too, and a new job for it goes on from there.
- **Digest first.** The digest of the whole file on disk is compared before a byte of it is parsed. Then the reader for sealed files opens it, with its own bounds. A file that differs is deleted, the span becomes `archived, copy lost`, and a Medium node alarm says so.
- **For seven days** after the job the span reads like any other. Then the local file goes again, after the read-back above. Its end date is in its row before the file takes its name. A restart may find a file of an archived row with neither an end date nor the mark that a person brought it back. It lets go of such a file only after the read-back above. If the copy is missing or different, the file stays and is copied again: an older store put in place by a rollback or a restore lacks the mark, and the file may be the only copy.
- **When the disk fills,** under 5 % free, partial files go first, with no read-back, and then fetched files, each after its own. If the target cannot be reached, those stay until the reserve and then go without it: each was whole when it was fetched, and new samples have no other copy. The journal names them. A file whose copy was found missing or different stays, as does one that a person brought back.

### Encrypted archive copies

A history file shows when a building is empty and how it is run, and whoever holds the bucket can read it. So the archive target has an option, off unless chosen, that encrypts each file before it leaves. The form that adds a bucket asks for the choice and says what it means.

- **How.** Each sealed, late, catalog and rollup file is encrypted whole with age, to the same recipients as a bundle ([configuration-identity.md](configuration-identity.md), “Who can open a bundle”), and goes out under its own name with `.age` added.
- **What stays visible.** Names, sizes and times. Points are recorded on change, so a quiet day makes a smaller file, and sizes can still show when a building is empty. The form says so. Files are not padded, because hiding that would make every day as large as the busiest.
- **The same bytes on every try.** Encrypting twice gives different bytes. So the node writes the encrypted file to its own disk first, one at a time, and a retry sends that file. It goes once the copy is verified. After a restart, one whose digest is in a row not yet verified is sent again, and any other is removed. Without room for it above the free-space floor the copy waits, with a Medium node alarm.
- **The node cannot open them.** It holds only the public half, so such a span cannot be fetched. A person opens the file with the recovery key and an age tool on another computer and brings it back. A file whose digest equals that of a row that is archived or lost with the old box becomes that row's local file again, and stays until a person lets it go.
- **When the box is lost too.** Every bundle carries the history manifest and the rows of `archive_copy`, so the newest one has the digests. With the recovery sheet alone a person can open the files but not prove them: anybody who has the public recipient can make a file that opens.
- **Recipients.** The row names every recipient of the copy, not only the recovery key. One who is removed later, an integrator for example, can still open the copies made before. The form that removes a recipient says so.
- **Before a local file goes,** the preview of a retention rule also says that the span can then be read only with the recovery sheet, and shows when the sheet was last confirmed to exist. If the sheet and the local file are both lost, that history is lost.
- **A new recovery key.** Copies already made stay encrypted to the old one, and stop counting for a retention rule until the node has copied the files that it still holds again, or a person confirms that the old sheet is still held. That confirmation needs Administer access, a fresh sign-in and a reason, and is in the audit trail. Bundles have no such rule ([configuration-identity.md](configuration-identity.md), “Bundle retention”), because a new bundle holds the state again and a history file is the only record of its days.
- **Changing the option** applies to files copied from then on. The archive view counts both kinds, and how many copies each key opens. Turning it off is the looser direction ([settings-and-rights.md](settings-and-rights.md)).

## Export, and the open and commercial boundary

Export is open and complete: anything the node holds can leave it in a documented format, with no size limit and no licence check.

| Format | What it is | For whom |
| --- | --- | --- |
| History bundle | The sealed Parquet files for a range, their catalog files and the manifest with digests | Analysts, archives, another Kelva node. Reads straight into pandas, Polars, DuckDB or Spark. |
| Filtered Parquet | One file written on request for chosen series, range and shape | Data specialists who want one tidy file |
| CSV, long form | One row per sample: series, time (ISO 8601 with offset), value, status | Spreadsheets, any tool |
| CSV, wide form | One row per grid instant, one column per series, from the aligned shape | Utility and report templates, and the engine’s commissioning verifier |
| JSON over the API | The three read shapes, paged | The workspace, agents, integrations |
| Haystack history read | `hisRead` on the read-only Haystack view from v0.17 Integrate; every status, gap and overflow mark and the start of each marked-invalid span and of each span held only in the archive is an `NA` row (AIO-531) | Haystack clients such as analytics tools |

Every export is logged with who asked and what left. An export of raw samples includes marked-invalid spans with their annotations, so nothing is hidden from the party that owns the data.

### The boundary

| Open core | Commercial |
| --- | --- |
| Recording, the store, rollups, reads, charts | A hosted retention service that keeps history off site |
| All on-site history, no cap, for as long as the disk lasts | Cross-site history, benchmarking and portfolio analytics (reserved for a paid portfolio service) |
| Every export format above, and import |  |
| The manifest and fetch calls any archive or service uses |  |
| The archive target: one path or bucket that the site names, with the option to encrypt the copies |  |

Nothing moves from the left column to the right later. The commercial side is built only on calls the open side publishes.

## History as replay frames

Stored history becomes replay input through one adapter in `kelva-history` that produces the columns the engine’s replay crate already accepts. The run itself belongs to `kelva-runtime`, which defines the frame source as a port; the adapter implements it and the node binary joins the two, so the runtime never depends on history ([runtime-host.md](runtime-host.md), AIO-916). This section answers AIO-62.

The engine side is fixed and not touched: `oce-replay` takes frames as rows by input slot, `(t, values)` with a missing value allowed, from owned typed columns, a bounded CSV reader or per-input change lists. `oce-verify` runs the commissioning comparison from CSV bytes. Both were read at engine `a6f44d6f`.

### From samples to frames

1. **Which points.** The deployment’s binding lists each program input and the point bound to it, with its conversion, range and bad-value reaction. The adapter reads exactly those series.
2. **Which times.** Frame k is at `t0 + k x period`, with the deployment’s period (1 to 60 s) and a `t0` aligned to it. The node forms these instants itself until the engine’s nominal-instants helper lands (engine issue #1190).
3. **Which value.** For each input at each frame, the latest sample at or before the frame time. This is what the live host sees when it samples the latest-value table at frame start.
4. **Qualification.** The same input gate as the live host (AIO-7), byte for byte: quality must be ok, the device fault flag holds the input unless the binding passes it, out of service holds it only where the binding says so, and other flags never do, as in the live gate; the value must be inside the binding’s range, and the unit conversion of the epoch in force is applied. A status mark, a gap mark or an expired hold makes the input missing for that frame.
5. **Missing inputs.** A missing input is handed to replay as missing, never as an invented value. Replay’s policy is set from the binding’s reaction: hold refuses the frame, last-good or fallback substitute only on a sequence, where the binding names them. A fault rule’s binding takes hold only. Every refusal and substitution lands in the replay trace, which the engine already writes.
6. **Frame continuity.** Replay computes the continuity input with the same trackers as the live node, the instance’s cadence tracker and the live node’s rule for an input that was silent ([runtime-host.md](runtime-host.md), “Late and missed frames”), fed by the recorded rows and the gap marks, so a replayed flag matches the live one. Gap marks stay as they are and are never turned into substituted rows, which would hide the gap (decided by the owner, 2026-12-19; the engine decided #1272 the same way on 2026-12-20). The breaks that the live node reported to a tracker, each with its cause, its fresh starts and its restores are in the journal with their times, and replay reads them from there: samples and gap marks alone do not show a clock step, so without them a replayed flag cannot match the live one. An imported change-of-value log without a heartbeat has unknown continuity, and no gaps are derived for it.

### What replay cannot reproduce exactly

- **Age.** The live gate checks a sample’s age against a maximum. History drops unchanged samples, so age is not stored. Replay treats a value as fresh until a status mark or the heartbeat limit. A binding with a tightened maximum age is replayed approximately and the report says so.
- **Thinned inputs.** For a point recorded with a dead-band, replay sees steps of dead-band size. This is why inputs of deployed programs are recorded with a zero dead-band. Replay over data from before a deployment existed carries a note naming the dead-band of each input.
- **Sub-poll timing.** History holds what the driver delivered, at poll or change-of-value resolution. Replay is faithful to that and no finer.

So replay over node history is evidence about the program on this site’s data. It is not a bit-exact rerun of a past live run. The engine’s own trace of a live run is the tool for that, and it is the runtime’s to keep.

### The commissioning comparison

The daily conformance check compares a program’s computed outputs with trended outputs. The adapter writes the wide CSV form for the inputs and the trended outputs, in memory, and hands the bytes to `oce-verify`. An entry that takes typed columns directly would avoid printing and re-reading numbers as text. That is a request to the engine, listed below.

### Rough cost: one year of one-minute data for one program

All estimates until measured.

| Step | Size | Estimate |
| --- | --- | --- |
| Frames | 525,600 |  |
| Samples read (20 inputs, at most one a minute each) | about 10.5 million, from 12 monthly files | 2 to 10 s on a commodity x86 node, mostly decompression |
| Engine time | 525,600 frames at about 2.5 microseconds for a 213-block Guideline 36 program (the engine’s Apple M5 figure) | about 1.5 s. No ARM timing exists. |
| Memory | 20 columns of 525,600 values, 8 bytes each, read a month at a time | under 100 MB whole, under 10 MB chunked |
| Total |  | well under a minute on x86. Unknown on ARM, likely a few minutes. |

Replay runs on a worker at low priority and is the first thing shed under load, ahead of shadow instances.

## With AI off, with AI on, and the language of the service

**With AI off** nothing in this note changes. Recording, sealing, rollups, reads, export, backfill and retention are plain code with no model or agent in the path. Default recording policies come from the site model’s classes, which people accept.

**With AI on**, an agent is one more reader, through the same API, grants and limits as a person.

- Agents read rollups with coverage first and raw samples only for a narrow window, so a question about a month does not pull a million rows. The read limits above apply to them unchanged.
- Every read result states gaps, held values and invalid spans in the data itself, so an agent cannot mistake a hole for a flat line without ignoring a field.
- An agent may propose a recording policy, a retention rule, an invalid-span annotation or an import mapping. A person accepts each. An agent never writes, edits or removes a sample.
- Agent reads and proposals are in the audit record like anyone’s.

The tool shapes an agent sees belong to the API note (AIO-18).

**Language.** The service is Rust, in `kelva-history`, inside the node binary: it shares the sample stream, the SQLite library and the gate with the rest of the node. It depends downward on `kelva-points` and `kelva-model` only. Python and other languages meet history through the API and through the exported files, which is where data specialists already work.

## What this asks of the engine, library and drivers

The design needs nothing new before its first build. Four requests would make later milestones cleaner. The owner approved filing them, and they went in on 2026-12-19 as three items: engine issue #1257 (typed columns for the commissioning verifier), a comment on engine issue #1241 (which replay shapes a host builds on), and rusty-bacnet issue #3144, which merges the two driver rows. On a closer read the log record kinds are already typed in rusty-bacnet, and what each log column samples is already readable per log, so #3144 asks only for a one-pass description of every Trend Log on a device and a short note on reading each record kind.

| Repository | Request | Why | Needed by |
| --- | --- | --- | --- |
| Engine | A commissioning entry in `oce-verify` that takes typed columns, beside the CSV byte entry | The node holds trends as typed columns. Printing them to CSV text and parsing them back costs time and adds a rounding question to an exact comparison. | The conformance check (v0.10) |
| Engine | Confirmation that `oce-replay`’s columnar source and trace are the supported entry for a host, and how their shapes are pinned while leverage crates sit outside the 1.0 freeze | The frame adapter is written against them. Engine issue #1241 already covers leverage crate stability, so this may be a comment there. | Replay over history (v0.10) |
| rusty-bacnet | Inventory reports each Trend Log’s logged object and property, its interval or change-of-value mode and its buffer size, so the node can propose which Trend Log a point's BACnet row names | `bacnet-ops` reads a log by object id today. Finding which log trends which point is left to the caller. | Device log backfill |
| rusty-bacnet | A documented meaning for each log record kind the reader returns (value, failure, time change, log interrupted, buffer purged) | The node maps each to a sample or a status mark and must not guess. | Device log backfill |

Already covered elsewhere, so not asked again: the nominal-instants and frame-continuity helpers (engine #1190 and #1239, now priority work), and published memory figures (engine #1243).

Nothing is asked of the library or the ontology. Dead-band defaults by quantity could one day live beside the library’s point dictionaries, but they stay in the node until the bench has tuned them.

One note for the node’s own repository: `ENGINE_PIN` in Kelva names the library’s own engine pin, `2fc24871` (engine 0.12.0), and the gate holds the two equal (AIO-75). This note read the engine at `a6f44d6f`, its development tip at the time.

## Owner decisions

Nine questions, put to the owner one at a time as decision cards. Until a row says decided, the recommendation is a proposal and the rest of the note is written as if it holds.

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | Is every enabled point recorded by default, or only points someone chooses to trend? | Every enabled point, with a default policy from its class | Decided 2026-12-19: every enabled point |
| 2 | Which store: SQLite hot store plus sealed Parquet files with a narrow reader, or a query engine (DataFusion or DuckDB) in the node from the start? | SQLite plus Parquet, no query engine in the node yet | Decided 2026-12-19: SQLite plus sealed Parquet first. A time series database stays open for the hosted offering. Arrow and Polars to be explored for the read path. Decided 2026-12-22 (AIO-1041): the hot store is compressed batches inside SQLite, not one row a sample. |
| 3 | When the history disk budget is exhausted: stop recording and keep everything, or delete the oldest to keep recording? | Stop and alarm. A site that wants rolling storage writes a retention rule. | Decided 2026-12-19: stop recording and alarm |
| 4 | May a person edit or delete stored samples? | No. A person may mark a span invalid with a reason; raw data stays. | Decided 2026-12-19: no edits, mark invalid only |
| 5 | Are inputs of deployed programs recorded without a dead-band? | Yes, while a deployment binds them | Decided 2026-12-19: record every change |
| 6 | When does backfill from device logs (BACnet Trend Log, Haystack history) arrive? | Designed now, built for v0.12, not for v0.5 | Decided 2026-12-19: built for v0.12 |
| 7 | When does import of existing history arrive, and by which routes? | General file import in v0.6. Haystack pull from a BMS in v0.12. Route choice per site left to AIO-19. | Decided 2026-12-19: file import v0.6 (v0.8.1 since the releases were re-cut), BMS pull v0.12 |
| 8 | Is a self-managed archive target (the site’s own disk or bucket) in open core? | Yes. Hosted retention stays the commercial offer. | Decided 2026-12-19: open, the site’s own disk or bucket. Since 2026-12-24 (owner) the bucket may be run by somebody else for the site, and copies may be encrypted |
| 9 | File the four requests to the engine and rusty-bacnet as public issues? | Yes, technical content only | Decided 2026-12-19: file all. Filed as three items. |

## Follow-up implementation issues

These are named here and cut in the Site services project once the note is accepted. Milestones are proposals against the accepted release plan (AIO-20). Each issue carries its own tests for bad input, restart, clock steps and a full disk.

| Milestone | Issue | Outcome |
| --- | --- | --- |
| v0.5 Watch | History catalog and hot store | `series`, `series_epoch`, `hot_batch` tables; writer thread; the copy in memory; start-up gap marks |
| v0.5 Watch | Recorder and default policies | On-change and on-interval recording from the sample stream; status marks, heartbeat, overflow marks; the default policy table |
| v0.5 Watch | Seal to Parquet with manifest | Daily sealed files, catalog files, digest chain, late files; format documented at revision 1 |
| v0.5 Watch | Read call: raw and aligned | Merged reads with hold and unknown states, limits and typed refusals |
| v0.5 Watch | Export: bundle and CSV | History bundle, long and wide CSV, export audit record |
| v0.5 Watch | Bench measurement | Bytes per sample by class, seal time, one-year read time on x86; replaces the estimates in this note |
| v0.8.1 Operate | Rollup files and rollup reads | 15-minute rollups with coverage; local-time day and month buckets |
| v0.8.1 Operate | Annotations | Mark-invalid spans and notes, honoured by reads |
| v0.8.1 Operate | Capacity view, disk budget and alarms | Growth projection, the four disk stages |
| v0.8.1 Operate | File import with draft and accept | CSV and Parquet import with a mapping file |
| v0.10 Sequences | Program output series | Outputs of shadow, active and fault rule deployments recorded |
| v0.10 Sequences | Frame source for replay (builds AIO-62); replay on the canvas follows at v0.10.1 Engineer | The adapter in “History as replay frames”, with the approximation notes in its report |
| v0.10 Sequences | Trend input for the conformance check | Wide CSV bytes to `oce-verify`, or typed columns if the engine adds the entry |
| v0.12 First release | Compaction and retention rules | Monthly files, rule preview and audit |
| v0.12 First release | Device log backfill | BACnet Trend Log and Haystack history reads with cursors and clock offset |
| v0.12 First release | Archive target | Verified copy to a path or bucket, encrypted to the recovery key if chosen, catalog of archived spans, fetching a span back |
| On the edge reference box once the bench has it; holds no tag | ARM measurement | Size, write volume and read time on the box (AIO-136). The arm64 virtual machine gives stand-in figures before that |

The thin slice (v0.1) needs no history. Two more issues come from the use cases and tooling sections: a read engine trial on the bench (Arrow kernels, Polars, DataFusion) in v0.8.1 (AIO-124), and timed fast capture for commissioning in v0.7.1 (AIO-129).

## Amendments after the cross-feature reviews

Made on 2026-12-19, in place in the text above, by owner decision (fold the review corrections into the accepted notes). Sources: the data flow review (DF), its boundary items agreed with the command and safety review, and the loose ends doc. No owner decision of this note was changed; the disk-full rule (stop recording with gap marks) already matched and now governs the command authority note too (DF16).

1. Quality and device flags are stored as two fields, quality “bad” replaces “fault”, and the replay gate is the live gate byte for byte, so an overridden point is not refused in replay, and a point whose device reports a fault is held unless the binding passes it (DF6, DF9; AIO-118, AIO-62, AIO-69).
2. Samples carry the node’s receive time, start counter and sequence number; device time is for logs only; batches are laid in arrival order and each sample keeps its sequence number; replay frames carry nominal instants (DF10; AIO-118). Replay computes frame continuity from rows and gap marks, as the live node does (decided by the owner, 2026-12-19; AIO-62).
3. Values are stored in the point’s own unit with the unit recorded; display units convert only at the API and the workspace (DF11).
4. Epochs cite the site revision number and model section digest, and the binding by its bn\_ id (DF2, DF3).
5. A series is the point id plus its epoch number, with no prefix (DF4; AIO-109).
6. Program outputs are published points whose id survives revisions, so each output’s history is one series (DF13; AIO-194).
7. Recording policy is an operated field (DF14; AIO-17).
8. The value beneath a level, where read, is its own series (AIO-166).
9. History stays apart from the node store, the one SQLite file for configuration, ledger and journal (loose ends; AIO-180).

## What was checked and what was not

**Read in code or records on 2026-12-19.**

- Kelva repository at `7859e9d`: `kelva-history` is a placeholder crate; the workspace forbids unsafe code and denies missing docs.
- rusty-bacnet at `f7b6df9`: `bacnet-ops` `Device::read_trend` pages Trend Log, Trend Log Multiple, Event Log and Audit Log records with a cursor (oldest, sequence, position, or time) and reads the log’s logged object property.
- rusty-haystack at `bda6630` (local): `haystack-client` has a buffered history read, and a streamed one for the replies of its own server only (tried on 2026-12-23), and the workspace pins `parquet` and `arrow` 59.3.2.
- Engine at `a6f44d6f` (0.13.0 development): `oce-replay` frame sources, missing-sample policy and trace; `oce-verify` commissioning entry takes CSV and table bytes. The library’s `ENGINE_PIN` names `2fc24871`, engine 0.12.0.
- crates.io: `parquet` 60.2.0 (Apache-2.0), `rusqlite` 0.44.0 (MIT), `datafusion` 56.0.0, `duckdb` 1.20001.0 (MIT), `redb` 5.0.1, `tsink` 0.10.2.
- The accepted notes for the runtime host, driver binding, site model and command authority, and the engine side’s review positions of 2026-12-19.

**Not checked.**

- At acceptance no code was written and nothing was measured. Bytes per sample and hot store size were measured on 2026-12-22 with synthetic samples on an x86-64 cloud machine (AIO-1041). Seal, read and replay times on the supported boxes are still estimates.
- What is said of existing BMS products is from general product knowledge, not from vendor documents read for this note: that a point has no history until one is added, that histories have a record capacity, that a BMS can export histories as BACnet Trend Log objects, and that a Haystack module serves history reads. The owner’s experience should correct these.
- Whether `bacnet-ops` inventory already lists Trend Log objects with their logged property in a form the node can use to propose a point's Trend Log.
- Binary size and build time added by the `parquet` crate, and its behaviour on 32-bit or small ARM boards.
- Flash wear on the edge reference box.
- How other products size and structure their stores. The comparison in this note is limited to the usual BMS model and to the storage options.

**Related.** Feature set FS-14 (AIO-36), replay feed (AIO-62), alarms and events (AIO-10), API (AIO-18), BMS coexistence (AIO-19), release plan (AIO-20).
