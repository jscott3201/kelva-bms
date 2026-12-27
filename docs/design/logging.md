# Design note: logging across the node (AIO-796)

Status: accepted by the owner on 2026-12-20, with all six owner questions answered as recommended.
Corrected after the build lead's first and second reviews the same day. Push destinations are a scoped exception
to the site link's pull rule (C1), which the owner confirmed as industry practice; the copy of sealed history files and scheduled bundles to the archive target is the second ([histories.md](histories.md), [configuration-identity.md](configuration-identity.md)). Personal fields and
`auth` records sit behind Read audit (C2). The review also brought: the settings declared with an
order; triggers inside the personal-data rule; a reserved lane and flood limits; pausing a security
destination as a looser change; gap stubs, fork markers and redaction on the journal copy; bounds on
the destination client; certificate purposes for destinations; templates instead of interpolated
device text; self-redacting field types; no sequence reuse after a crash; clock steps that neither
delete logs nor stretch raises; a search budget; and the segment readers fuzzed from v0.3.

Design only: nothing here is built or measured, and every size and timing is a starting value for the
bench and the performance budget to confirm. It builds on the
[node lifecycle note](node-lifecycle-security.md) (AIO-177), the
[settings and rights note](settings-and-rights.md) (AIO-548), the [driver model](driver-model.md) and
[troubleshooting toolbox](troubleshooting-toolbox.md) notes, the
[supervision note](supervision-recovery.md) (AIO-537), the [site link note](site-link.md) (AIO-51),
the [certificates note](certificates-and-keys.md) (AIO-576) and its
[tooling note](certificate-tooling.md) (AIO-785), the [performance budget](performance-budget.md)
(AIO-393) and the [threat model](threat-model.md) (AIO-409). It amends the lifecycle note's "Logs" line
(question 1) and the site link's pull rule for two kinds of data (questions 3 and 4), and reopens
nothing else.

## Summary

The node keeps one **node log**: structured records of what the software did and why it failed. It has
its own bounded store on the box, which the workspace can search, and warnings and worse also go to the
system journal. A person tunes it in four layers and may send it to outside services over two open
protocols. The journal stays the record of truth and is never tuned down.

| Topic | Rule |
| --- | --- |
| What a log is | Diagnosis only. A fact that must last is a journal entry, never only a log line, so the node may delete logs by its own limits |
| The record | Laid out on the OpenTelemetry log data model: times, epoch and sequence, severity, category, event name, message template, subjects, classed fields, request id |
| The register | Every log event declared once in code with its category, default severity, template and the class of each field; the gate refuses an undeclared event or an unclassed field |
| Local store | `/var/lib/kelva/logs/`: compressed segments of JSON lines, limited by age (with a trusted clock only), size and the daily write share (question 1) |
| System journal | Warn and worse, rate-limited; everything before the log store opens; anything the store refused (question 1) |
| What | Levels per category as operated site settings, scoped by site, network or device, and equipment, with an order: more detail on a personal category is a looser change (question 2) |
| When | Timed raises that end by themselves; a flight recorder in memory written only when a trigger fires (question 2) |
| Where | OpenTelemetry over HTTPS and syslog over TLS, pushed through the egress guard from the store by cursor, a scoped exception to the site link's pull rule, beside the archive copy; pull through the API and the site link (question 3) |
| Journal copy | Chosen journal kinds with stubs for the rest, chain heads and fork markers (question 4) |
| Who | Read logs for Technician and up and for Security administrator, without personal fields, which need Read audit. Engineer tunes; Administrator sends data off site (question 5) |

## Decisions this note respects

| Decision | Where |
| --- | --- |
| One journal, hash-chained, written in the change's transaction, kept for the life of the node | [command-authority.md](command-authority.md), [configuration-identity.md](configuration-identity.md) |
| Read audit, for the audit trail and sign-in history, is held by Administrator, Auditor, Security administrator and Owner | [configuration-identity.md](configuration-identity.md) |
| Secrets live in types whose printed form is redacted; field text is marked untrusted | [node-lifecycle-security.md](node-lifecycle-security.md), "Logs" |
| No telemetry of any kind; the update check is opt-in | [node-lifecycle-security.md](node-lifecycle-security.md) |
| A bounded, lossy log queue that counts what it drops; protocol stacks left out | v0.1, threat model H8 |
| One settings register with an order per setting; looser changes need an Administrator, a fresh sign-in and a reason; site ranges and locks | [settings-and-rights.md](settings-and-rights.md), questions 1 to 6 |
| Every outbound connection goes through the one egress guard | [threat-model.md](threat-model.md), F6 |
| A copy off site is a reader by cursor; this note makes a scoped exception for log destinations and the journal copy (C1); the archive copy is the second ([histories.md](histories.md)) | [site-link.md](site-link.md), question 1, amended |
| Trust is added locally only; every chain reaches an anchor trusted for its purpose; outbound clients offer `prefer-hybrid` | [certificates-and-keys.md](certificates-and-keys.md), [certificate-tooling.md](certificate-tooling.md) |
| A clock step can shorten a lease, never extend one | [threat-model.md](threat-model.md), H5 |
| Logs share the daily write budget of each hardware class | [performance-budget.md](performance-budget.md) |
| The support bundle holds 7 days of logs, secrets removed, names replaced by ids; the person sends it | [node-lifecycle-security.md](node-lifecycle-security.md) |

## Every record the node keeps

Only the node log is tuned freely.

| Record | Answers | Kept where | How long | A person tunes | Leaves the node by |
| --- | --- | --- | --- | --- | --- |
| Journal | Who did what, under whose authority; why a value is what it is | Node store | Life of the node | Readers, export, the journal copy; never what is written | Signed export, event stream, journal copy |
| Node log | What the software did and why it failed | Log store; warn and worse also in the system journal | Age, size and daily-write limits | Levels, raises, triggers, destinations | Destinations, logs API, support bundle |
| Flight recorder | The detail just before a failure | Memory ring | Minutes; written only when a trigger fires | Triggers and minutes kept | As the node log, once written |
| Exchange log | Which request went to which device and what came back | Memory ring per network | Until overwritten | Ring size; a raise may copy one device's records into the node log | Toolbox views; copies leave as the node log |
| Frame captures | The raw frames | Capture files | 7 days | Started by the capture right | pcap export, support bundle |
| Start log | Every start and end | `/var/lib/kelva/lifecycle/starts.log` | 512 lines | Nothing | Support bundle |
| Health points | How the node is doing | Latest values and history | As history | Alarm limits | As any point |

## The log record

| Field | Meaning |
| --- | --- |
| Time, observed time | UTC with microseconds: when it happened (the source's time where there is one) and when the node saw it; a flag says whether the clock was trusted (AIO-83) |
| Epoch, sequence | The epoch goes up by one at every start of the log store; the sequence goes up within an epoch. The pair is the cursor of every reader and destination, so a number is never reused for other content |
| Severity | Trace, debug, info, warn, error, fatal, with the OpenTelemetry severity numbers 1, 5, 9, 13, 17 and 21 |
| Category | A dotted path from a closed list, at most 32 printable ASCII characters: `drivers.bacnet.cov`, `api.http`, `auth.signin`, `runtime.frames`, `store`, `updater` |
| Event name | A stable name from the register, at most 32 printable ASCII characters (`driver.device.lost`) |
| Template | The event's message text from a catalogue, with named holes for plain and site-detail fields only. Field text is never put into a message: it travels as a field |
| Subjects | The ids the record is about: part, network, device, point, equipment, place, deployment, principal, request |
| Fields | Typed values, each with a class from the register: plain; personal (a person's id, name or address); site detail (a device address, a network number); field text (from a device, untrusted); secret (never written) |
| Request id | The id of the API call or job that caused it, carried down the command path and into exchange records |
| Resource | Site id, node id, node version and build: written once per segment, added to each record on export |

### The log event register

Each event is declared once, beside the code that emits it: name, category, default severity, template,
fields with their class, one line of help for the guide. The gate fails a log call whose event is not in
the register and a field with no class, and a field of class secret cannot be written at all. The record,
the register and the segment reader live in `kelva-base`, so the offline `kelva logs` reads the store
without the node.

**Field types that redact themselves.** A class catches an unclassed field, not a misclassed one, so the
values most likely to carry a secret have types whose written form is already safe. Two wrapper types in
`kelva-base` come first (AIO-473): one for a secret and one for a personal value, which is a person's name,
email, telephone number or the network address they sign in from. Both print a fixed marker, and the raw
value needs a call that the gate allows only in a short list of places. A device's address and the node's own
are no personal value: an operator needs them to find a fault. AIO-798 adds the one road by which a classed
personal field is written, for somebody with Read audit; a secret never has one. It also builds these five, each with its first caller:

| Type | Written as |
| --- | --- |
| URL | Scheme, host, port and path; userinfo dropped; each query value replaced by `***` |
| HTTP request | The route template (`/api/points/{id}`), never the raw path or query; header names, never header values |
| Error chain | Each cause's typed kind and the register's text; the source error's own text only when its type is declared safe |
| Exchange record | The driver's record with its secrets removed before it reaches the record type: BACnet password parameters (DeviceCommunicationControl, ReinitializeDevice), SNMP community strings, and SNMP v3 authentication and privacy keys |
| Destination answer | Status code and a closed error kind, never the body |

Never logged in any form: an OpenID Connect `code` or token, a session cookie, a custom header value, the
first-boot setup code. The setup code is still printed on the console and in the system journal, where
only someone at the box or with operating-system rights over SSH can read it, as the lifecycle and
configuration notes say; it is written straight to those two places and never through the log, so it
never reaches the log store, a destination or the journal copy.

Protocol stacks stay out by default, as v0.1 decided. A driver may forward a stack's events for one
network at debug, during a raise, through a bridge that rate-limits them, strips the same secrets and
marks their text as field text.

**Cleaning.** Field text is cleaned with `kelva-base`'s field-text classes when it is written, and again
at every terminal that shows it: the workspace (a monospace box, never markup), `kelva logs` and the
console (escape and C1 controls and bidirectional overrides replaced by visible escapes).

## The log store

Decided (owner, 2026-12-20, question 1): the node keeps its own bounded log store, and warnings and worse
also go to the system journal.

| Aspect | Rule |
| --- | --- |
| Place | `/var/lib/kelva/logs/`, owner `kelva`, group `kelva`, mode `0750`, outside the node store. It opens before the node store |
| Format | Segment files of zstd frames holding JSON lines, one record a line, with zstd content checksums. A header per segment names the epoch, the format revision and the node version that wrote it. Beside each segment an index: time range, sequence range, counts per severity and category, a filter of subject ids. Revision 1, changed in place |
| Segments | A segment closes at 1 hour or 64 MB uncompressed, whichever is first |
| Writes | Batched and flushed every 5 s; synced at segment close, every 30 s and at once for error and fatal, so live tail and destinations do not lag an error. Readers and destinations see only synced records, so nothing sent off the box can be lost by a power cut and reissued under the same number |
| Cursors | Each destination's cursor, and the journal copy's cursor with the last exported entry's hash, the journal's id and the chain heads that it has sent, is kept in the log store directory, synced with the segments, never in the node store, so a node store restore or rollback does not rewind it. The journal copy goes on where the entry with its number still has the hash that it kept, whatever id the journal has now; “Journal copy” says what it does otherwise. A cursor ahead of the synced head resets to the head with a gap record |
| Daily share | Counted in uncompressed bytes handed to the writer, per UTC day: 100 MB on the edge class, 1 GB on the industrial PC, 5 GB on a server |
| Limits, oldest segments first | Age (default 30 days), applied only while the clock is trusted and not within 24 hours after a step of more than an hour; total size (default 1 GB on the edge class, 5 GB on the industrial PC, 20 GB on a server). The store deletes its own oldest segments: command authority sets no order for logs |
| Free-space floor | The store stops writing when free space on its file system falls under 5 % or 512 MB, whichever is larger, before history and the journal stop; it first deletes its oldest segments down to its own size limit |
| System journal | Warn and worse (a setting, default warn), rate-limited to 100 lines in 10 s with a count of what was held back; everything before the log store opens; anything the store refused |
| Reading | Every segment and index is hostile input: opened without following links; a line is at most 64 KiB, a frame decompresses to at most 8 MiB with a window of at most 8 MiB, an index is at most 1 MiB and is checked against its segment's ranges; a torn tail or bad checksum is skipped with a gap record, never a panic |
| A format change | The format stays at revision 1 and changes in place, so a segment written by another node version is read as hostile input: every bound and check above holds, and a segment that fails them is skipped with a gap record. The log store is outside rule 10's store conversions: logs are not carried across a format change |

### The queue and floods

The node never waits on the log. In front of the store:

- **Per event and subject, where it is emitted.** One event for one subject passes at most 10 times a
  minute; past that, one "repeated N times" record a minute summarises it, with the first and last time.
  The limit runs in the emitting thread, before any lane, so one device's flood never takes a lane's
  room.
- **Three lanes.** The bounded, lossy queue v0.1 built keeps 1,024 entries for trace to info. A reserved
  lane of 256 entries carries warn, and a separate lane of 64 entries carries error and fatal, so a warn
  flood across many devices cannot push out a command-path error. Each lane counts what it drops.
- **Over the daily share** the store drops debug, then info. Warn and worse go on until 150 % of the
  share, a hard ceiling; past it warn is dropped too, error and fatal stay under the per-event limit,
  every drop is counted, and a Medium node alarm is raised. Under the share, an hour of dropping raises a
  Low node alarm.

### The writer and the exporters

The log writer is a service part in the supervision note's terms, named in its table with its own
field values: restart rule always, restart limit none, back-off doubling to a cap of 60 s, and no person
may park or stop it. If it stops, the node restarts it in place and never restarts the process for it,
and while it is down records go to the system journal only, counted. A stall or an abandoned worker of
the writer restarts it like any end; after three abandoned writer threads that hang at one time it is wedged: journal only, a High
node alarm, no new thread until a person restarts it or the node restarts. It is never parked. Each destination's exporter is a service part
with the service defaults: at its restart limit (3 in 10 minutes) it is parked with its destination
shown failing, a person may park, stop or unpark it, and parking it never touches the store. Export events never go to their own destination. The flight recorder's ring is
written per runtime thread without a lock; its cost on the scan threads is measured on the bench
(AIO-802).

## Tuning: what, where and when

Decided (owner, 2026-12-20, question 2): scoped levels, timed raises and flight-recorder triggers.

| Layer | Answers | Built on | Example |
| --- | --- | --- | --- |
| Levels | What is kept | Operated site settings in the Diagnostics group, scoped by site, network or device, and equipment | BACnet at info; debug for network 2 |
| Destinations | Where it goes | Site configuration, an authority change; credentials in the secrets table | Warn and worse to the site's syslog server |
| Timed raises | When, for a while | An operated record `lr_`, journaled | Debug for one device for 2 hours, local only |
| Triggers | When something happens | An operated record `lt_` on the flight recorder and the event register | On a device lost on network 2, keep the 10 minutes before it |

### Levels

- A record's effective level is the most specific that applies: equipment, then device, then network,
  then site, then the register default. The settings page shows where each comes from.
- Levels are operated site settings, so they change live, are journaled, and stay out of published
  revisions. The node settings file keeps one start-up level, used only until the store opens.
- **Order.** Each level key declares its safer direction as less detail. For a category without personal
  fields, any level from debug to error is neutral (the Diagnostics group right); trace is looser. For
  `auth`, `api` and every category with personal fields, anything more detailed than info is looser:
  Administrator, a fresh sign-in and a reason, whether set as a level, a raise or a trigger.
- **A floor for security feeds.** `auth` and `api` have a fixed floor of warn: they cannot be set to
  error. For any other category, setting a level above warn while a destination carries that category
  at warn or below is a looser change, so lowering a level cannot quietly blind a security feed that an
  Engineer could not pause.
- An Administrator may set a range and a lock on a level key.

### Destinations

Each destination has its own minimum level, a category filter, a redaction profile and a daily byte
budget. It filters only within the effective level: it never receives a record the level did not keep.
The local store keeps everything the effective levels keep; one copy on disk, one cursor per destination.

### Timed raises

A raise names a scope (a category, network, device, equipment or one deployment), a level, a duration and
the destinations it reaches. Default 2 hours, longest 7 days. A raise scoped to a person's requests, a
looser level as above, or a raise over 24 hours is a looser change. A raise ends by itself and the end is
journaled. It survives a restart. Its end follows the lease rule: it is kept on the monotonic clock as well
as the wall clock, a clock step can shorten it and never extend it, and at a start with an untrusted clock
every running raise ends. Every running raise shows in a banner on the logging pages and as a health
value. Before it starts, the dialog shows the estimated volume from the last hour's rate in that scope
against today's share.

### Triggers and the flight recorder

The flight recorder keeps debug records in a memory ring and never writes it: 8 MB on the edge class,
16 MB on the industrial PC, 64 MB on a server. A trigger writes the ring's last minutes for the scope that
tripped it (default 10) into the log store, once, with a record naming the trigger, at most once per scope
per 15 minutes. A trigger's slice holds only categories an Engineer may set without an Administrator;
including `auth`, `api` or a personal category is a looser change. Any declared event may be a trigger.
The shipped set: part restart, part parked, device lost, network down, a command refused by the device, a
failed release, a Critical alarm on the equipment. After a restart the ring is empty and says so.

## Settings

Each joins the settings register ([settings-and-rights.md](settings-and-rights.md), amended), group
Diagnostics unless named, except a destination's own settings, which live with the destination in site
configuration and are not register keys.

| Key | Default | Bounds | Safer direction | Scope | Home |
| --- | --- | --- | --- | --- | --- |
| `log.level.<category>` | Register default (info for most) | trace to error; trace to warn for `auth` and `api` | Less detail; neutral from debug, looser below info for personal categories and above warn for a category a destination carries | Site, network or device, equipment | Operated site setting |
| `log.store.max_age` | 30 days | 1 to 365 days | Higher: a shorter age deletes evidence sooner | Box | Box setting (Supervision and resources) |
| `log.store.max_size` | 1 GB edge, 5 GB industrial PC, 20 GB server | 256 MB to 4 times the default, always under the free-space floor | Higher: a smaller store deletes evidence sooner | Box | Box setting (Supervision and resources) |
| `log.store.daily_share` | 100 MB edge, 1 GB industrial PC, 5 GB server | 10 MB to twice the default; above the default it spends the class's write reserve, and the budget view shows it | Lower | Box | Box setting (Supervision and resources) |
| `log.journal.threshold` | warn | info to error | Higher | Box | Box setting (Supervision and resources) |
| `log.recorder.size` | 8 MB edge, 16 MB industrial PC, 64 MB server | 0 to 4 times the default | Lower | Box | Box setting (Supervision and resources) |
| `log.raise.max_duration` | 7 days | 15 minutes to 7 days | Shorter | Site | Operated site setting |
| `log.trigger.minutes` | 10 | 1 to 30 | Fewer | Trigger | Operated site setting |
| `log.destination.failing_alarm_after` | 15 minutes | 1 to 120 minutes | Shorter | Destination | Site configuration |

## Export to outside services

Decided (owner, 2026-12-20, question 3): push destinations plus pull. This is a scoped exception to the
site link's rule that a copy off site is a reader by cursor (site link question 1, amended): log
destinations and the journal copy push, and so does the copy of sealed history files to the site's own
archive target, a second exception the owner named the same day ([histories.md](histories.md)); every
other copy still pulls. The owner confirmed the exception
the same day as the industry's practice for logs. Nothing is sent until an Administrator adds a
destination, and nothing ever goes to the project's makers.

| Kind | Protocol | First release |
| --- | --- | --- |
| OpenTelemetry | OTLP over HTTPS only (no plain HTTP) to `/v1/logs` (default port 4318), protobuf, gzip; custom headers for a bearer token or tenant key, stored as secrets | Yes |
| Syslog over TLS | RFC 5424 messages over RFC 5425 TLS with RFC 6587 octet counting only | Yes |
| Syslog, plain | RFC 5424 over RFC 6587 TCP with octet counting only, or RFC 5426 UDP; each message capped at 2,048 octets; a looser change, shown on the security posture view; never the Full profile or the journal copy | Yes, off unless chosen |
| Pull | `logs.read` by cursor and `logs.tail` on the event stream, directly or through the site link | Yes |
| Files | The support bundle; a filtered download as JSON lines, at most 100 MB a request | Yes |

**The message.** The OTLP body is the event's template text; every field, field text included, is an
attribute with its class. In syslog, MSG is the template text without field text; the fields go in
structured data under an SD-ID of the form `kelva@<number>`, which needs a private enterprise number from
IANA before AIO-806 ships (an open step for the owner, recorded on that issue). SD names, MSGID and
categories fit RFC 5424's 32-character limit.

**Crates.** OTLP messages are built with `opentelemetry-proto` and `prost` (both Apache-2.0) and sent
through the node's own HTTP client, not an OpenTelemetry SDK exporter, because the egress guard must
resolve and pin each address at connect. Segment compression uses a zstd crate; whether it is the C
binding (`zstd`, MIT or Apache-2.0, which builds libzstd with the C compiler in the arm64 cross build) or
the pure Rust `ruzstd` is AIO-799's choice, recorded with `cargo deny`.

### Delivery

- **From the store, by cursor.** A destination reads synced records forward from its cursor. While it is
  down nothing is lost that the store still holds; when it returns it catches up oldest first under its
  budget. A cursor that falls behind the oldest segment records a gap and carries on.
- **Over the budget.** A destination's daily byte budget (default 200 MB, per UTC day) holds debug and
  info back without holding warn and worse: the exporter keeps a second cursor for warn and worse, which
  runs ahead while the first waits for the next day. A clock step does not start a new day: the day also
  ends by the monotonic clock.
- **At least once.** Batches of up to 512 records or 1 MB, every 5 s. Retried on 429, 502, 503, 504 and
  connection errors, honouring `Retry-After` and otherwise with doubling back-off from 1 s to 5 minutes; an
  OTLP partial success is counted and not retried, as the OTLP specification requires; any other refusal
  marks the destination failing. Syslog over TCP has no acknowledgement: the cursor advances when the
  batch is written to the socket and the next write succeeds, so a reset resends the last batch. A
  syslog message over TLS is capped at 64 KiB, and a write that stalls for 30 s drops the connection and
  marks the destination failing.
- **The journal copy and its stubs** ride the warn cursor: counted in the destination's bytes, never
  held back by its budget.
- **Bounds.** Connect 10 s, TLS handshake 10 s, a whole request 30 s; an OTLP response body past 64 KiB
  is refused; `Retry-After` is clamped to between 1 s and 300 s, and its HTTP-date form is used only with a
  trusted clock, otherwise read as 60 s. A collector that trickles fails the whole-request bound and the
  destination shows failing.
- **Old records.** A destination may set the oldest age it sends; older records are counted as skipped.
- **Health.** Per destination: state (sending, catching up, failing, paused), lag in records and minutes,
  bytes today, last error as a status code and closed kind. Failing past its alarm setting raises a Low
  node alarm.

### Redaction profiles

| Profile | Personal fields | Site detail | Field text | For |
| --- | --- | --- | --- | --- |
| Full | As stored | As stored | Kept, cleaned, marked untrusted | A collector on the site's own network, over TLS only |
| Standard (default) | Names replaced by ids | Kept | Kept, cleaned, capped at 1 KB, marked | The owner's own service |
| Strict | Ids hashed with a per-destination key | Addresses truncated, network numbers kept | Dropped | A third party |

No profile can carry a secret, because none reaches a record.

### Journal copy

Decided (owner, 2026-12-20, question 4). A destination may carry a copy of chosen journal kinds: sign-in
and sessions, grants and roles, settings changes, commands and releases, stop switches, updates.

- **By its own cursor**, the journal's sequence number, never changing or delaying the journal.
- **Stubs for the rest.** For every entry of a kind not chosen it sends a stub: sequence, kind and chain
  hash, nothing else. Every 5 minutes it sends the chain head. A copy with no kinds chosen sends stubs and heads only, which is how a site sends the chain head off the box ([threat-model.md](threat-model.md), F10). The receiver can verify the chain's links
  and tell a filtered entry from a missing one; under a redaction profile the entries' own hashes cannot
  be recomputed from what was sent, so it verifies links, not content.
- **Fork markers.** A return, a restore or a rollback reuses sequence numbers with new hashes, so the
  copy first sends a fork marker naming the last entry it exported, that entry's hash, and the new chain's
  start. To find that start, the copy keeps the number and the hash of the chain heads that it has sent: all of the
  last day, and one for each day before. Where the entry at its cursor has another hash or is not there, it goes back
  to the newest of these that still fits, sends the marker with that number and goes on after it. Where none fits, it
  begins at the first entry. When the journal's id is unchanged, the marker says that an entry was altered. So it is
  right after two restores in a row, and after a rollback that did not hold.
- **Redaction.** Each journal kind declares the class of its fields for the copy: actor ids and names
  personal, addresses site detail, reasons and notes field text. The destination's profile applies:
  Strict hashes actor ids, truncates addresses and drops reasons and notes.
- **Never** on plain syslog or UDP.

### Pausing

Pausing a destination that carries only debug and info is narrowing: an Engineer may. Pausing one that
carries warn and worse or the journal copy is a looser change: Administrator, a fresh sign-in and a reason.
Every pause first sends a last record to that destination naming who paused it and why, and a paused
security destination raises a Low node alarm until it resumes, so a stolen account cannot quietly cut a
security feed (threat model H8).

### Trust and egress

- Every destination goes through the egress guard and leaves by the management interface only. While it
  exists it is an outbound row of the exposure statement; adding, changing or removing one regenerates
  the host firewall profile in the same change (lifecycle note, amended).
- A destination may allow exact private addresses of its own: never loopback, link-local, the node's own
  addresses or a field subnet. On a box with one interface in the both role, the field subnets are taken
  from the configured networks and refused the same way.
- Two key register purposes join the certificates note: **log destination**, the trust anchors and trusted key digests
  for destination servers, and **log client**, the client key for mutual TLS. A server chain must reach an
  anchor trusted for log destination, or match a trusted key digest: a `kd_` row of purpose log
  destination holding the server key's SHA-256 digest ([certificates-and-keys.md](certificates-and-keys.md),
  “Two words, two senses”). Adding an anchor or a digest is local only (settings case 66), so a remote Administrator can add a destination only
  against trust already on the box. The operating system's public roots count as trusted for log
  destination by default only for a destination at a public address, which is how hosted collectors are
  reached; a site may turn that off, and turning it on again is local only. A private address always
  needs a site anchor or a trusted key digest.
- The log client certificate has one source: the site authority's listener issuing CA issues it by signing
  batch, with client-authentication usage only (never server use, so it cannot serve as a listener; the listener issuing CA's profile permits that use), a subject that names the node's id, which a collector matches, a one-year life, renewal at the register's lead time and the usual expiry alarm. No ACME source
  and no imported reply serves this purpose. The signing batch comes at v0.17 Integrate (AIO-1025) and destinations at v0.9
  Notify, so before v0.17 a destination that asks for a client certificate cannot be used: the node says so by name when the
  connection is tried, and sends no record.
- Destinations offer `prefer-hybrid`. X25519MLKEM768 is TLS 1.3 only, so a receiver on TLS 1.2 gets
  classical key exchange, and such receivers are listed on the security posture view. RFC 9662 updated RFC 5425's mandatory suite; the node's floor is stricter than both. A receiver that
  offers only suites below the node's floor (AEAD with ECDHE) is refused at the handshake, with that
  reason on the destination; the floor is not lowered for it.

### Left out

- **Traces.** The request id gives most of the value; a later OTLP option.
- **Metrics.** Health values are points and leave as points; an OTLP metrics option is later.

## Rights

Decided (owner, 2026-12-20, question 5), with the lead's ruling C2.

| Act | Who by default |
| --- | --- |
| Read the node log | New right Read logs: Technician, Engineer, Administrator, Security administrator. It covers records without personal fields; `auth` records and personal fields need Read audit as well, and otherwise come back as ids, as under the Standard profile. "Show related" shows only what the reader's rights allow |
| Set levels, start a timed raise, edit triggers | Engineer, Diagnostics group, within the order above |
| A looser level, raise or trigger | Administrator: a fresh sign-in and a reason |
| Add, change or remove a destination; its profile or journal copy | Administrator: an authority change, so an agent's additive publish can never add one |
| Pause a debug-and-info destination | Engineer: the Diagnostics group's Change settings right |
| Pause a security destination | Administrator, as a looser change |
| Agents | May hold Read logs under a grant, records as untrusted text; never change logging |
| Applications | May hold Read logs under a grant, for a collector that pulls; never Read audit by default |

**Search.** `logs.read` with text search spends at most 256 MB of decompressed segments and 5 s a call and
returns a partial result with a cursor; one search runs at a time per principal and four per node.

## Ids

Three prefixes join the `kelva-base` register and the prefix register in
[configuration-identity.md](configuration-identity.md): `lo_` a log destination, `lr_` a timed raise,
`lt_` a trigger.

## Screens

| Screen | Where | What it does |
| --- | --- | --- |
| Logs | Diagnostics, under Site node in Engineering, beside the exchange log and captures; a Logs tab on device and network pages, and the Logs view of equipment in Engineering, with the subject preset | Live tail and search by time, severity, category, subject chips and text. A row opens a panel with every field the reader may see, device text boxed as untrusted, and Show related: the same request, or the same device within 5 minutes, with exchange records and journal entries the reader may read. Download as JSON lines |
| Logging | Settings, Diagnostics, under Site node in Engineering | The category tree with effective level and its source; the running-raise banner; the store gauge: size, days covered, today's writes against the share, drops today |
| Destinations | Same page, second tab | State, lag, bytes against budget, last error; an add flow with a test send and a redaction profile |
| Triggers | Same page, third tab | The shipped triggers, minutes kept, scope, when each last fired and what it wrote |
| Timed raise | A dialog from Logging and from any device, network or equipment page | Scope, level, 15 minutes to 7 days, destinations, an optional note (a reason when looser), estimated volume; the banner with time left and Stop, wide and narrow |
| `kelva logs` | The command line tool and a page of `kelva console` | Tail and search through the API; offline reading of segments at the box; control characters shown escaped |

Boards on the design canvas: "Logs: live tail, search and related lines", "Logging: levels and the log
store", "Logging: destinations and triggers", "Detailed logging for a while: timed raise".

## Cases

The logging cases are LG1 to LG24 (the threat model's L cases are another list). Settings acceptance
cases 78 to 81 join the settings register.

| Case | Scenario | The node must | Issue |
| --- | --- | --- | --- |
| LG1 | A device floods a network and the driver logs thousands of events a second | Never block a writer; repeated events summarised; warn and worse kept through the reserved lane | AIO-798 |
| LG2 | A device name holds a line break, an RFC 5424 bracket, an escape, a C1 control or a bidirectional override | Keep it as a field, never in a message; cleaned at write and at every terminal; escaped in syslog; never a second record | AIO-798, AIO-806 |
| LG3 | A secret reaches a log call, classed or misclassed: a URL with userinfo, a token in a query, a DeviceCommunicationControl password or, once the SNMP driver ships, a community string or v3 key in an exchange record, an OpenID Connect code, a header value, a destination's error body | Fail the build for class secret; the self-redacting types write none of them | AIO-798 |
| LG4 | A 7-day raise is forgotten | End by itself; banner and health until then | AIO-800 |
| LG5 | The disk fills | Stop the log store at its own floor, before history and the journal; warnings reach the system journal | AIO-799 |
| LG6 | A power cut mid-segment | Keep every synced record; skip the torn tail with a gap record; a new epoch | AIO-799 |
| LG7 | A segment or index is altered or truncated | Read within the stated bounds; never panic (fuzz targets in S2) | AIO-799 |
| LG8 | A destination is down for 3 days | Lose nothing the store holds; catch up oldest first; a gap record if it fell past the oldest segment | AIO-805 |
| LG9 | A destination resolves to a field network, loopback or the node's own address | Refuse at connect through the egress guard (S6) | AIO-805 |
| LG10 | A destination answers 429 with `Retry-After` as an HTTP date or a huge value | Wait within 1 s to 300 s; other destinations not delayed | AIO-805 |
| LG11 | A caller without Read logs, or without Read audit for `auth`, reads | Refuse, or return ids only; the S1 matrix covers every log operation | AIO-801 |
| LG12 | An agent reads a record whose device text tells it to act | The text arrives in the untrusted envelope | AIO-801 |
| LG13 | The clock steps forward a year, or back an hour | No segment deleted by age; raises not extended; order by epoch and sequence | AIO-799, AIO-800 |
| LG14 | Restart | Levels, raises and destinations return; cursors resume; the recorder says it is empty | AIO-799, AIO-802 |
| LG15 | A looser logging change from a remote session | Only under the settings note's rules, journaled; an anchor or trusted key digest add refused remotely | AIO-800, AIO-805 |
| LG16 | A warn flood past the daily share | Hard ceiling at 150 %; warn then dropped, counted, Medium alarm; the system-journal copy rate-limited | AIO-799 |
| LG17 | An Engineer sets `log.level.auth` to debug | Refused without an Administrator, a fresh sign-in and a reason | AIO-800 |
| LG18 | A wide trigger fires every 15 minutes | Its slice holds no personal category unless an Administrator allowed it | AIO-802 |
| LG19 | An Engineer pauses a security destination | Refused as a looser change; an Administrator's pause sends a last record and raises an alarm | AIO-805 |
| LG20 | The journal copy filters kinds, then the node is restored | Stubs and chain heads let the receiver verify; a fork marker precedes the new chain | AIO-807 |
| LG21 | A collector accepts the connection and trickles a byte a second | Fails the whole-request bound; destination failing | AIO-805 |
| LG22 | A receiver offers only TLS 1.2 with CBC suites | Refused at the handshake with the reason; floor not lowered | AIO-806 |
| LG23 | Text search over the whole store | Stops at the budget with a partial result and a cursor; one per principal | AIO-801 |
| LG24 | A destination's cursor is ahead of the store after a lost tail | Reset to the head with a gap record | AIO-805 |

## Budget lines

Logs stay within each class's daily share, counted by the log store's own meter (AIO-394). The flight
recorder and the queues add 16 MB of memory on the edge class; each destination adds one task and up to
2 MB of buffers. The log store's size limit counts in each class's disk row (performance budget, amended).

## Owner questions

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | Where are logs kept on the box? | The node's own bounded log store, warn and worse also in the system journal | Decided 2026-12-20, as recommended |
| 2 | How fine is tuning? | Levels per category and scope as settings, timed raises, flight-recorder triggers | Decided 2026-12-20, as recommended |
| 3 | How do logs reach outside services? | Push destinations (OTLP over HTTPS, syslog over TLS) through the egress guard, reading the store by cursor, plus pull | Decided 2026-12-20, as recommended; the scoped exception to site link question 1 confirmed by the owner the same day (C1) |
| 4 | May a destination carry a copy of the journal's security entries? | Yes, chosen kinds, by cursor, with sequence and chain hash | Decided 2026-12-20, as recommended |
| 5 | Who reads and tunes logs? | Read logs for Technician and up; Engineer tunes; Administrator for destinations and personal-data raises; agents read only | Decided 2026-12-20, as recommended; personal fields need Read audit (C2). Security administrator joins the readers (owner, 2026-12-21) |
| 6 | When is it built? | Spread across the milestones | Decided 2026-12-20, as recommended |

## Build issues

| Issue | Milestone | What it builds |
| --- | --- | --- |
| AIO-798 | v0.3 Collect | The log event register, the record, templates, field classes and the five types of “Field types that redact themselves”, the two-lane queue and flood limits, the gate check |
| AIO-799 | v0.3 Collect | The log store, epochs, cursors, limits, the daily share and ceiling, the system-journal threshold, the offline reader, the segment and index fuzz targets |
| AIO-800 | v0.4 Serve | Levels as operated site settings with their order, and timed raises |
| AIO-801 | v0.4 Serve | `logs.read` with its search budget, `logs.tail`, the Read logs right, `kelva logs` |
| AIO-802 | v0.6 Command | The flight recorder and triggers |
| AIO-803 | v0.7 Diagnose | The Logs viewer and the Logs tab on device and network pages, and the Logs view of equipment |
| AIO-804 | v0.8.1 Operate | The Logging, Destinations and Triggers pages; the raise dialog and banner |
| AIO-805 | v0.9 Notify | The export engine, the OpenTelemetry destination, delivery, bounds, pausing, trust purposes |
| AIO-806 | v0.9 Notify | Syslog destinations |
| AIO-807 | v0.11.2 Harden | The journal copy |

The support bundle (AIO-275) reads its logs from the log store, and the resource meter (AIO-394) counts
the store as a writer.

## Read on 2026-12-20

The kelva repository's `docs/design/` at `development` after the certificate tooling, releases and SC hub
notes landed, and `crates/kelva-node/src/log.rs`; the OpenTelemetry Rust status page (logs stable); the
OTLP specification in the `opentelemetry-proto` repository (retryable 429, 502, 503 and 504; `Retry-After`
as seconds or an HTTP date; no retry on a populated partial success; port 4318; `/v1/logs`); RFC 5424,
RFC 5425, RFC 5426, RFC 6587 and RFC 9662.
