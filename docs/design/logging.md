# Design note: logging across the node (AIO-796)

Status: accepted by the owner on 2026-12-20, with all six owner questions answered as recommended.
Design only: nothing here is built or measured, and every
size and timing is a starting value for the bench and the performance budget to confirm. It builds on
the [node lifecycle note](node-lifecycle-security.md) (AIO-177), the
[settings and rights note](settings-and-rights.md) (AIO-548), the
[driver model](driver-model.md) and [troubleshooting toolbox](troubleshooting-toolbox.md) notes, the
[supervision note](supervision-recovery.md) (AIO-537), the [site link note](site-link.md) (AIO-51),
the [performance budget](performance-budget.md) (AIO-393) and the [threat model](threat-model.md)
(AIO-409). It amends the lifecycle note's "Logs" line (question 1) and reopens nothing else.

## Summary

The node keeps one **node log**: structured records about what the software did and why it failed.
It has its own bounded store on the box, which the workspace can search, and it still sends warnings
and worse to the system journal. A person tunes it in four layers and may send it to outside services
over two open protocols. The journal stays the record of truth and is never tuned down.

| Topic | Rule |
| --- | --- |
| What is a log | Diagnosis only. A fact that must last is a journal entry, never only a log line, so the node may delete logs by its own limits |
| The record | Laid out on the OpenTelemetry log data model: times, sequence, severity, category, event name, subjects, classed fields, request id |
| The register | Every log event is declared once in code with its category, default severity and the class of each field; the gate refuses an undeclared event or an unclassed field |
| Local store | `/var/lib/kelva/logs/`: compressed segments of JSON lines, limited by age, size and the daily write share the performance budget gives logs (question 1) |
| System journal | Warn and worse, everything before the log store opens, and anything the store refused (question 1) |
| What | Levels per category as settings, scoped by site, network, device and equipment (question 2) |
| When | Timed raises that end by themselves; a flight recorder in memory that writes detail only when a trigger fires (question 2) |
| Where | Destinations: OpenTelemetry over HTTP and syslog over TLS, through the egress guard, reading the store by cursor; pull through the API and the site link (question 3) |
| Who | A new Read logs right; Engineer tunes, Administrator sends data off site (question 5) |

## Decisions this note respects

| Decision | Where |
| --- | --- |
| One journal, hash-chained, written in the change's transaction, kept for the life of the node | [command-authority.md](command-authority.md), [configuration-identity.md](configuration-identity.md) |
| Secrets live in types whose printed form is redacted; field text is marked untrusted in logs | [node-lifecycle-security.md](node-lifecycle-security.md), "Logs" |
| No telemetry of any kind; the update check is opt-in | [node-lifecycle-security.md](node-lifecycle-security.md) |
| A bounded, lossy log queue that counts what it drops; protocol stacks left out | v0.1, threat model H8 |
| One settings register; box settings live in the store; looser changes need an Administrator, a fresh sign-in and a reason; site ranges and locks | [settings-and-rights.md](settings-and-rights.md), questions 1 to 6 |
| Every outbound connection goes through the one egress guard | [threat-model.md](threat-model.md), F6 |
| A copy off site is a reader by cursor through the site link | [site-link.md](site-link.md), question 1 |
| Logs share 100 MB of writes a day on the edge class | [performance-budget.md](performance-budget.md) |
| The support bundle holds 7 days of logs, secrets removed, names replaced by ids; the person sends it | [node-lifecycle-security.md](node-lifecycle-security.md) |

## Every record the node keeps

Only the node log is tuned freely. The table is the line this note draws, so nobody tunes the audit
trail or keeps a fact only in a log.

| Record | Answers | Kept where | How long | A person tunes | Leaves the node by |
| --- | --- | --- | --- | --- | --- |
| Journal | Who did what, under whose authority; why a value is what it is | Node store | Life of the node | Readers, export and a security copy to a destination (question 4); never what is written | Signed export, event stream, security copy |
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
| Sequence | Per log store, only goes up; the cursor of every reader and destination |
| Severity | Trace, debug, info, warn, error, fatal, with the OpenTelemetry severity numbers 1, 5, 9, 13, 17 and 21 |
| Category | A dotted path from a closed list: `drivers.bacnet.cov`, `api.http`, `auth.signin`, `runtime.frames`, `store`, `updater`. A level or a filter may name a prefix |
| Event name | A stable name from the register (`driver.device.lost`); its message text comes from a catalogue, so it can be searched and translated |
| Subjects | The ids the record is about: part, network, device, point, equipment, place, deployment, principal, request. The same ids as every other surface |
| Fields | Typed values, each with a class from the register: plain; personal (a person's id, name or address); site detail (a device address, a network number); field text (from a device, untrusted); secret (never written) |
| Request id | The id of the API call or job that caused it, carried down the command path and into exchange records, so a viewer can show everything one request did |
| Resource | Site id, node id, node version and build: written once per segment, added to each record only on export |

### The log event register

Each event is declared once, beside the code that emits it: name, category, default severity, fields
with their class, and one line of help for the guide. The gate fails a log call whose event is not in
the register and a field with no class, and a field of class secret cannot be written at all. It is the
pattern of the settings register and the operation catalog, and it is what lets a person tune one event
and lets a destination redact by class instead of by matching text.

Protocol stacks stay out by default, as v0.1 decided. A driver may forward a stack's own events for one
network at debug, during a raise, through a bridge that rate-limits them and marks their text as field
text.

## The log store

Decided (owner, 2026-12-20, question 1): the node keeps its own bounded log store, and warnings and
worse also go to the system journal.

| Aspect | Rule |
| --- | --- |
| Place | `/var/lib/kelva/logs/`, owned by `kelva`, mode `0750`, outside the node store, so a flood of log lines never contends with the journal's transactions. It opens before the node store, so start-up problems are kept |
| Format | Segment files of zstd frames holding JSON lines, one record a line, readable with standard tools. Beside each segment a small index: time range, sequence range, counts per severity and category, and a filter of subject ids. Revision 1, changed in place |
| Segments | A segment closes at 1 hour or 64 MB uncompressed, whichever is first |
| Writes | Batched and flushed every 5 s, at once for error and fatal; synced at segment close and every 30 s. A crash loses at most the last seconds; the panic hook flushes before the process ends |
| Limits, oldest segments first | Age (default 30 days), total size (default 1 GB on the edge class, 5 GB on the industrial PC, 20 GB on a server) and the daily write share (100 MB on the edge class) |
| Over the daily share | Drops debug, then info; never warn and worse. Counts every drop, raises a health point, and after an hour of dropping a Low node alarm |
| System journal | Warn and worse (a setting, default warn), everything before the log store opens, and anything the store refused, so `journalctl` stays useful at the box |
| Disk full | The log store stops first, before history and long before the journal, in the order the command authority note sets |
| Reading | Every segment and index is hostile input: opened without following links, bounded, a torn tail skipped, never a panic |

The bounded, lossy queue v0.1 built stays in front of the store, so no writer ever waits on the log.
`kelva logs` reads segments directly, offline, when the node will not start.

## Tuning: what, where and when

Decided (owner, 2026-12-20, question 2): scoped levels, timed raises and flight-recorder triggers.

| Layer | Answers | Built on | Example |
| --- | --- | --- | --- |
| Levels | What is kept | The settings register: a key per category (`log.level.drivers.bacnet`), scopes site, then network or device, then equipment | BACnet at info; debug for network 2 |
| Destinations | Where it goes | Site configuration; credentials in the secrets table | Warn and worse to the site's syslog server |
| Timed raises | When, for a while | An operated record with an end, journaled | Debug for one device for 2 hours, local only |
| Triggers | When something happens | The flight recorder and the event register | On a device lost on network 2, keep the 10 minutes before it |

### Levels

- A record's effective level is the most specific that applies: equipment, then device, then network,
  then site, then the register default. The settings page shows where each effective level comes from.
- The node settings file keeps one start-up level, used only until the store opens. Every other level
  is a box setting, live (settings question 2).
- An Administrator may set a range and a lock on a level key (settings question 6), such as "never
  above debug for `auth`".

### Destinations

Each destination has its own minimum level, a category filter, a redaction profile and a daily byte
budget. The local store is one destination among them: it keeps the union of what any destination
selects, and the viewer filters by the local level. One copy on disk, one cursor per destination.

### Timed raises

A raise names a scope (a category, network, device, equipment, a person's requests or one deployment),
a level, a duration and the destinations it reaches. Default 2 hours, longest 7 days. It ends by itself
and the end is journaled; it survives a restart. Every running raise shows in a banner on the logging
pages and as a health value, so a forgotten debug level cannot quietly wear the flash. Before it starts,
the dialog shows the estimated volume from the last hour's rate in that scope against today's share.

### Triggers and the flight recorder

The flight recorder keeps debug records for the whole node in a memory ring (default 8 MB on the edge
class, 64 MB on a server) and never writes it. A trigger writes the ring's last minutes for the scope
that tripped it (default 10) into the log store, once, with a record naming the trigger, at most once
per scope per 15 minutes. Any declared event may be a trigger. The shipped set: part restart, part
parked, device lost, network down, a command refused by the device, a failed release, a Critical alarm
on the equipment. After a restart the ring is empty and says so.

## Export to outside services

Decided (owner, 2026-12-20, question 3): push destinations plus pull. Nothing is sent until an Administrator
adds a destination, and nothing ever goes to the project's makers; the no-telemetry rule is unchanged.

| Kind | Protocol | First release |
| --- | --- | --- |
| OpenTelemetry | OTLP over HTTP to `/v1/logs`, protobuf, gzip, custom headers for a bearer token or tenant key | Yes |
| Syslog over TLS | RFC 5424 messages over RFC 5425 TLS with RFC 6587 octet counting; structured data carries the record's fields | Yes |
| Syslog, plain | RFC 5424 over RFC 6587 TCP or RFC 5426 UDP; a looser change, shown on the security posture view | Yes, off unless chosen |
| Pull | `logs.read` by cursor and `logs.tail` on the event stream; through the site link | Yes |
| Files | The support bundle; a filtered download as JSON lines | Yes |

The node builds OTLP messages from its record with the generated protobuf types and sends them through
its own HTTP client, not through an OpenTelemetry SDK exporter, because the egress guard must resolve
and pin each address at connect.

### Delivery

- **From the store, by cursor.** A destination reads forward from its cursor. While it is down nothing
  is lost that the store still holds; when it returns it catches up oldest first under its budget. If
  its cursor falls behind the oldest segment, the node records the gap and carries on.
- **At least once.** Batches of up to 512 records or 1 MB, every 5 s. Retried with doubling back-off
  from 1 s to 5 minutes, honouring `Retry-After`, on 429, 502, 503, 504 and connection errors. Any
  other refusal marks the destination failing; an OTLP partial success is counted, not retried.
- **Budgets.** A daily byte budget per destination (default 200 MB), for metered links. Over it, debug
  and info wait for the next day; warn and worse still go.
- **Old records.** A destination may set the oldest age it sends; older records are counted as skipped.
- **Health.** Per destination: state (sending, catching up, failing, paused), lag in records and
  minutes, bytes today, last error. Failing for 15 minutes (a setting) raises a Low node alarm.

### Redaction profiles

| Profile | Personal fields | Site detail | Field text | For |
| --- | --- | --- | --- | --- |
| Full | As stored | As stored | Kept, marked untrusted | A collector on the site's own network |
| Standard (default) | Names replaced by ids | Kept | Kept, length-capped, marked | The owner's own service |
| Strict | Ids hashed with a per-destination key | Addresses truncated, network numbers kept | Dropped | A third party |

No profile can carry a secret, because none reaches a record. In syslog, field text is escaped as an
RFC 5424 parameter value and capped at 1 KB, so a device name cannot forge a second message.

### Security copy of the journal

Decided (owner, 2026-12-20, question 4): yes. A destination may carry a copy of chosen journal kinds: sign-in
and sessions, grants and roles, settings changes, commands and releases, stop switches, updates. It
reads the journal by its own sequence cursor and sends each entry with its sequence number and chain
hash, so the receiver sees order and gaps. The journal and its signed export stay the record; the copy
is for the owner's security information and event management (SIEM) system to alert on.

### Egress

Every destination goes through the egress guard, leaves by the management interface only, and is a row
of the exposure statement and the host firewall profile while it exists. A destination may allow its
own private address, since a site's syslog server is usually on its own network; that allowance is part
of the looser change that adds it. TLS uses the node's trust store or a pinned certificate; mutual TLS
uses a client certificate from the site authority ([certificates-and-keys.md](certificates-and-keys.md)).

### Left out

- **Traces.** Useful to a developer more than to an operator, and every span costs memory on the edge
  class; the request id gives most of the value. A later OTLP option.
- **Metrics.** Health values are points and leave as points. An OTLP metrics option for health points
  is later and not part of logging.

## Rights

Decided (owner, 2026-12-20, question 5), as below.

| Act | Who by default |
| --- | --- |
| Read the node log | New right Read logs: Technician, Engineer, Administrator |
| Set levels, start a timed raise, edit triggers | Engineer, settings group Diagnostics |
| Raise `auth`, `api` or a category with personal fields above info; a raise over 24 hours | Administrator: a looser change, fresh sign-in and a reason |
| Add, change or remove a destination; change its redaction profile or journal copy | Administrator: a looser change |
| Pause a destination | Engineer: narrowing |
| Agents | May hold Read logs under a grant and read records as untrusted text; never change logging |

## Screens

| Screen | Where | What it does |
| --- | --- | --- |
| Logs | Engineering, Diagnostics, beside the exchange log and captures; a Logs tab on device, network and equipment pages with the subject preset | Live tail and search by time, severity, category, subject chips and text. A row opens a panel with every field, device text boxed as untrusted, and Show related: the same request, or the same device within 5 minutes, with its exchange records and journal entries. Download as JSON lines |
| Logging | Administration, Settings, Diagnostics | The category tree with effective level and its source; the running-raise banner; the store gauge: size, days covered, today's writes against the share, drops today |
| Destinations | Same page, second tab | State, lag, bytes against budget, last error; an add flow with a test send and a redaction profile |
| Triggers | Same page, third tab | The shipped triggers, minutes kept, scope, when each last fired and what it wrote |
| Timed raise | A dialog from Logging and from any device, network or equipment page | Scope, level, 15 minutes to 7 days, destinations, estimated volume; the banner with time left and Stop, wide and narrow |
| `kelva logs` | The command line tool and a page of `kelva console` | Tail and search through the API; offline reading of segments at the box |

Severity uses the theme's status tokens and is always written as well as coloured. Field text from a
device is shown in a monospace box marked as from a device, never rendered as markup.

## Cases

| Case | Scenario | The node must |
| --- | --- | --- |
| L1 | A device floods a network and the driver logs thousands of events a second | Never block a writer; drop at the queue and count; keep warn and worse; stay inside the daily share |
| L2 | A device name holds a line break, a bracket or a terminal escape | Keep it as field text; escape it in syslog; box it in the viewer; never start a second record |
| L3 | A secret reaches a log call | Fail the build: class secret cannot be written; the redacted type prints a mask |
| L4 | A 7-day raise is forgotten | End by itself; show in the banner and health; drop debug before warn |
| L5 | The disk fills | Stop the log store before history and the journal; warnings still reach the system journal |
| L6 | A crash mid-segment | Keep every complete record, skip the torn tail, carry on in a new segment |
| L7 | A segment is altered or truncated | Read it as hostile input within bounds; never panic (a fuzz target in the threat model's S2) |
| L8 | A destination is down for 3 days | Lose nothing the store holds; catch up oldest first; record a gap if it fell past the oldest segment |
| L9 | A destination resolves to a field network or a private range not allowed | Refuse at connect through the egress guard (S6) |
| L10 | A destination answers 429 with `Retry-After` | Wait as told within the back-off ceiling; other destinations are not delayed |
| L11 | A caller without Read logs calls `logs.read` | Refuse; the authorization matrix (S1) covers every log operation |
| L12 | An agent reads a record whose device text tells it to act | The text arrives in the untrusted envelope |
| L13 | The clock steps back an hour | Records keep sequence order; times carry the untrusted flag; segment indexes allow overlap |
| L14 | Restart | Levels, raises and destinations come back; each destination resumes from its cursor; the recorder says it is empty |
| L15 | A looser logging change from a remote session | Only under the settings note's rules for looser changes, journaled |

## Budget lines

Logs stay at 100 MB of writes a day on the edge class, counted by the log store's own meter (AIO-394).
The flight recorder adds 8 MB of memory on the edge class and 64 MB on a server. Each destination adds
one task and up to 2 MB of buffers.

## Owner questions

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | Where are logs kept on the box? | The node's own bounded log store, warn and worse also in the system journal | Decided 2026-12-20, as recommended |
| 2 | How fine is tuning? | Levels per category and scope as settings, timed raises, flight-recorder triggers | Decided 2026-12-20, as recommended |
| 3 | How do logs reach outside services? | Push destinations (OTLP over HTTP, syslog over TLS) through the egress guard, reading the store by cursor, plus pull | Decided 2026-12-20, as recommended |
| 4 | May a destination carry a copy of the journal's security entries? | Yes, chosen kinds, by cursor, with sequence and chain hash | Decided 2026-12-20, as recommended |
| 5 | Who reads and tunes logs? | Read logs for Technician and up; Engineer tunes; Administrator for destinations and personal-data raises; agents read only | Decided 2026-12-20, as recommended |
| 6 | When is it built? | Register and store v0.3 Collect; levels, raises and logs API v0.4 Serve; recorder v0.6 Command; viewer v0.7 Commission; settings pages v0.8 Operate; export v0.9 Notify; journal copy v0.12 First release | Decided 2026-12-20, as recommended |

## Build issues

Decided (owner, 2026-12-20, question 6): spread across the milestones.

| Issue | Milestone | What it builds |
| --- | --- | --- |
| AIO-798 | v0.3 Collect | The log event register, the record and field classes, the gate check |
| AIO-799 | v0.3 Collect | The log store, its limits and daily share, the system-journal threshold, the offline reader |
| AIO-800 | v0.4 Serve | Levels as scoped settings and timed raises |
| AIO-801 | v0.4 Serve | `logs.read`, `logs.tail`, the Read logs right, `kelva logs` |
| AIO-802 | v0.6 Command | The flight recorder and triggers |
| AIO-803 | v0.7 Commission | The Logs viewer and the Logs tab on device, network and equipment pages |
| AIO-804 | v0.8 Operate | The Logging, Destinations and Triggers pages; the raise dialog and banner |
| AIO-805 | v0.9 Notify | The export engine and the OpenTelemetry destination |
| AIO-806 | v0.9 Notify | Syslog destinations |
| AIO-807 | v0.12 First release | The security copy of the journal |

The support bundle (AIO-275) reads its logs from the log store, and the resource meter (AIO-394)
counts the store as a writer.

## Read on 2026-12-20

The kelva repository's `docs/design/` at `development` commit `18af804` and
`crates/kelva-node/src/log.rs`; the OpenTelemetry Rust status page (logs stable) and the
`opentelemetry-otlp` 0.32 feature list; the OTLP specification (stable for logs); RFC 5424, RFC 5425,
RFC 5426 and RFC 6587.
