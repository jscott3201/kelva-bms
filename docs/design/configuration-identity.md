# Kelva configuration and identity design note (AIO-17)

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Status: accepted by the owner on 2026-12-19 as the baseline for configuration and identity, with all nine owner questions answered (see Owner decisions). Design only: nothing here is built or measured. Tracked on AIO-17. Amended on 2026-12-19 with the corrections of the cross-feature reviews; the section “Amendments after the cross-feature reviews” lists each change and its source.

**Amended by [remote-administration.md](remote-administration.md) (AIO-560, owner, 2026-12-20).** Origin gains remote, with its road (a remote interface role, declared remote address ranges, and later the site link); local means console or site network only. Grants carry a remote flag; outside parties work remotely only inside an access window, unless the site allows standing remote access and an owner administrator flags their grant (owner, 2026-12-21); a remote idle limit applies. A node may trust up to four OpenID Connect issuers, each marked owner or outside party, and offers passkeys when reached by a DNS name. Where this note says “site link” for an origin, read “remote”.

## Summary and recommendation

A Kelva site is described by one revisioned site configuration held in the node’s own store, with every entity named by an id that never changes. Text files, the backup bundle and the running node are three views of that one thing, and each can be checked against the others by digest.

Some building management systems (BMS) keep a whole site in one opaque file, use a point’s path as its identity, and can break a site on upgrade. The recommendation answers each of those:

1. **Ids, not names.** Every entity carries a type prefix and a ULID, minted once and never reused. Names and paths are labels. This extends the site model’s rule to devices, bindings, deployments, people, agents, grants and tokens.
2. **Four kinds of data, kept apart.** Node settings (one small file per box), site configuration (revisioned, portable), secrets (encrypted, never exported as text) and operating state (claims, history, audit). Only the second is “configuration” in the sense of this note.
3. **One revision stream for the whole site.** The site model’s drafts and published revisions become the pattern for all site configuration. A revision has a number, a digest per section and one digest overall.
4. **The store is the authority; text is a lossless projection.** `export` writes a site directory of schema-checked JSON files that diff cleanly in version control. `plan` and `apply` bring edited files back as a draft. A site never needs a git server to run or to roll back.
5. **Every change is validated, planned, published and then applied at safe boundaries.** The plan lists what the change touches before it takes effect. Changes that can cut off access revert on their own unless a person confirms them.
6. **Drift is reported, never repaired silently.** The node compares what it was told with what the devices and its own subsystems show, and lists the differences for a person.
7. **One encrypted bundle restores a site to a clean box.** It is encrypted to a recovery key the building owner holds. A restored node starts with automation stopped until a person confirms.
8. **People sign in through the company identity provider or a local account.** Agents, services and applications each have their own identity, and an agent never holds more than its sponsor.
9. **One audit trail for everything that changes authority or configuration,** chained by hash and written in the same transaction as the change.
10. **Formats stay at revision 1 until 1.0 and carry the node version that wrote them.** The store is converted forward at update, from the first candidate of v0.12 on. Engine artefacts are never carried across an engine version: they are requalified.

The nine owner questions are listed near the end. Each is brought as one decision card with a recommendation.

*Diagram: The store is the authority; text and bundle are views of it (where configuration lives · one store, two views, the running node)*

The site directory carries site configuration only. The bundle carries all three parts of the store. The running subsystems follow the published revision, and the field is compared with it, never overwritten.

## Decisions this note respects, and its scope

The owner has settled these, and they are not reopened here.

| Decision | What it means for this note |
| --- | --- |
| Site model: typed tables in SQLite; drafts and published revisions; ids of a type prefix and a ULID ([AIO-9](site-model.md)) | The pattern is taken as given and extended to all site configuration |
| Only people accept a proposed class or relation; only people promote a deployment | Agents prepare configuration; this note asks whether they may ever publish it |
| A publish never reaches into a running engine instance; an undercut binding is flagged and the publisher chooses hold or run | The apply step of this note keeps that rule for every subsystem |
| Tuning a sequence is a new revision warmed in shadow; no live parameter edits ([AIO-31](sequence-deployment.md)) | Configuration never edits a running program |
| Changes to grants, limits and the level table need the administrator right and a fresh sign-in; no writer approves its own proposal ([AIO-15](command-authority.md)) | Sessions carry sign-in freshness; authority changes are their own change class |
| The Emergency level works only for a signed-in person on the site network or at the console | Every session records how it reached the node |
| A reboot never re-enables writes; stop switches survive a restart | A restore is treated like the hardest restart |
| A node update stops and lists deployed revisions that fail requalification | Update and restore share one preflight |
| The permission engine is Cedar, chosen after a trial (AIO-59, decided 2026-12-20) | This note states the identity model, its cases and how the node uses Cedar |
| The platform works fully with AI off; agents reach the node only through the API | No configuration or sign-in path depends on an agent |
| Everything for one site is open; fleet rollout and organisation-wide audit are reserved | Nothing here assumes a hub. Digests and ids are shaped so a portfolio service could collect them later |
| Regulated compliance is designed for and certified later | The audit chain and signing leave room; no claim is made |
| There is no rush to 1.0; surfaces stay flexible | Compatibility promises start small and are stated per format |

**In scope:** entity identity, what counts as configuration, configuration as text, how a change is applied, drift, the backup bundle and restore, principals and sign-in, roles and grants as data, the audit trail as a whole, and the version policy for formats, the store and the API.

**Out of scope, with the owning note:** the API and agent tool shapes (AIO-18); the write path and its bounds (AIO-15, accepted); what the site model contains (AIO-9, accepted); the requalification pass itself (AIO-64); signed updates, certificates and hardening (FS-24, no note yet); install, update mechanics and health (FS-28, no note yet); schedules (AIO-56), alarms (AIO-10) and histories (AIO-55), which each say which of their data is configuration.

## Entity identity

Every entity has one id for life, and nothing but the id is ever stored as a reference. The site model note set this for buildings, spaces, equipment and points. This note makes it the rule for everything the node knows.

### Three kinds of identity

| Kind | Form | Used for | Why |
| --- | --- | --- | --- |
| Minted id | A type prefix and a ULID in lower-case base 32, such as `eq_01jx…` | Things that exist in the world or that a person creates | It survives every rename, move and re-address |
| Content digest | SHA-256 of canonical bytes | Things that never change once made: a site revision, a program revision’s source, a bundle, the vocabulary pack | Two nodes with the same digest hold the same thing |
| Sequence number | A number that only goes up | Site revisions and audit records | Order matters and gaps must show |

### The prefix register

One table in the code lists every prefix. A new entity kind adds a row; a prefix is never reused for another kind.

| Prefix | Entity | Set by |
| --- | --- | --- |
| `st_` `bd_` `sp_` `eq_` `gr_` `pt_` | Site, building, space, equipment, equipment group, point | Site model (AIO-9) |
| `ty_` `tg_` | Site type, declared site tag | Site model (AIO-1185, AIO-1186) |
| `pf_` | A fact of the site model: one row that says a class, a meaning, an owner or a relation. It keeps its id from the proposal on, whatever is decided | Site model (AIO-9) |
| `nd_` | A node: one installed box | This note |
| `nw_` `dv_` | Driver network, field device | This note, for the driver binding tables (AIO-8) |
| `bn_` `dp_` | Binding, deployment | This note, for sequence deployment (AIO-31) |
| `us_` `ag_` `sv_` `ap_` | Person, agent, node service, outside application | This note |
| `gt_` `tk_` `se_` | Grant, token, secret | This note |
| `rl_` | Site-defined role. A built-in role has none: it is named by its code | This note (AIO-559) |
| `dr_` | Draft | This note |
| `jn_` | Journal: which one a cursor belongs to. An older copy of the store that is put in place (a restore, the return or rollback of an update) gets a new id | Data and service patterns (AIO-617) |
| `pg_` | Program record | Sequence deployment (AIO-31) |
| `sc_` `ca_` | Schedule, calendar | Schedules and calendars (AIO-56) |
| `cl_` | Claim | Command authority (AIO-15) |
| `al_` `ar_` `ac_` | Alarm, alarm rule, alarm class | Alarms and events (AIO-10) |
| `fc_` `wi_` | Fault case, work item | Fault detection (AIO-16) |
| `pr_` | Proposal: a validated plan that expires and is approved by someone other than its author | API and agents (AIO-18) |
| `de_` | Demand event | Demand response (AIO-58) |
| `ky_` `ce_` | Key, certificate: rows of the key register | Certificates and keys (AIO-576) |
| `pe_` | Peer enrolment on a hosted BACnet/SC network: a key register row of purpose `sc hub peer` | [The BACnet/SC integration hub](sc-integration-hub.md) (AIO-786) |
| `kd_` | Trusted key digest: a server key digest accepted in place of an anchor, of purpose log destination, archive target or Haystack server | [Certificates and keys](certificates-and-keys.md) (AIO-838) |
| `at_` | Attachment: a photo, a document or another file on a record | [Photos, documents and other attached files](file-store.md) (AIO-979) |
| `lo_` `lr_` `lt_` | Log destination, timed log raise, log trigger | [Logging across the node](logging.md) (AIO-796) |

A later entity takes a prefix from its own note and registers it here. Two things take none: a program revision is named by the SHA-256 of its CXF source, which is how every record cites it, and a history series is the point id plus its epoch number. A pt\_ id is minted when a point is imported, before it is enabled; enable is a flag on the point, so proposed facts and matched BMS records always point at an id.

### Rules

- **Never derived.** An id comes from no name, address, path, file name or position in a file.
- **Never reused.** A retired entity keeps its id and its history. Nothing is deleted.
- **Minted anywhere.** A ULID needs no central counter, so the node, the command line tool or an engineer’s laptop can mint one offline. The node checks the form and refuses a collision.
- **Names are labels.** A name can change at any time in one action. Two siblings with the same name are allowed and flagged, never refused.
- **Addresses are attributes.** A BACnet object identifier, a device instance or a Modbus register belongs to the point’s address row. Re-addressing changes no id.
- **One id in every surface.** The API, the event stream, the text files, the history store and the audit trail all use the same id. A URL may accept a name for convenience, and the node resolves it to the id before anything is stored.
- **Which records get an id.** Immutable content is named by its SHA-256. Anything another crate, the API, a URL, an export or the journal names gets a prefix, registered by the issue that builds it. A row reached only through its parent is keyed by the parent id and an ordinal, and a surrogate integer key never leaves its crate. The rule, and the prefixes it proposes for records the notes name without one, are in [Data schema and service patterns](data-and-service-patterns.md#identity) (accepted 2026-12-19).

### Cases a name-based system gets wrong

| Event | What happens |
| --- | --- |
| An air handler is renamed | One label changes. History, bindings, grants and saved views are untouched |
| A point moves to another controller | Its address row changes. The point id and its history stay |
| A controller is replaced | Its points keep their ids once a person confirms the replacement (AIO-8) |
| Two records turn out to be one thing | One id is kept. The other is retired with a “merged into” pointer that history and audit queries follow |
| One record turns out to be two things | The continuing thing keeps the id. The other gets a new id and a “split from” pointer |
| A person’s email or name changes | The `us_` id is unchanged. The identity provider’s subject, not the email, links the account |
| The node hardware is replaced | The site keeps its `st_` id. The new box gets a new `nd_` id, also when only the disk moves (“A store that starts in another box”) |

### Site, node and program identity

The site id names the building’s configuration and history. The node id names one installed box and its keys. They are separate so a replaced box, a bench copy and a later standby pair can each be told apart.

A program revision is named on the node by the SHA-256 of its CXF source bytes. The engine’s canonical content id is stored beside it, together with the engine version that computed it. The engine states that its content id tag stays at `canon1` until 1.0 and that the engine version is what separates one meaning from another. So the node never uses a bare content id as a key across an engine pin advance.

## What counts as configuration

The node holds four kinds of data, and each has its own home, its own change path and its own place in a backup. Mixing them is how a site’s file becomes opaque.

| Kind | What it is | Where it lives | How it changes | In the text export | In the bundle |
| --- | --- | --- | --- | --- | --- |
| Node settings | What one box needs to start: data directory, listen addresses, network interfaces, certificate paths, and the log level, which is needed before the store opens | One JSON file on the box, checked at start | Edited on the box by its administrator; takes effect at restart | No | Yes, as a reference copy |
| Site configuration | What the building is and what the node should do with it | Typed tables in the store, under revisions | Draft, plan, publish, apply | Yes | Yes |
| Secrets | Device passwords, certificate keys, the identity provider’s client secret, token and password hashes | A separate encrypted table; configuration refers to a secret by its id | Written through the API by an administrator; never read back | Never. Only the reference | Yes, encrypted |
| Operating state | Claims and the ledger, latest values, history, alarm and case state, the override register, engine snapshots, the audit trail | The store and the history files | By the node as it runs, and by operators acting within their rights | No | Yes, except engine snapshots |

### The node settings file is kept small

The file is JSON, `/etc/kelva/node.json` (owner, 2026-12-23; [data-and-service-patterns.md](data-and-service-patterns.md), “File formats”). It is TOML until AIO-1126, the first piece of v0.3 Collect. After that there is no reader for the old form.

The file holds only what the node needs before its store and its API are up. A bad file stops the start and names the line, as the thin slice issue (AIO-73) already requires. `kelva-node --check <file>` runs the same check without starting (in `v0.1`, AIO-450). A person runs it before a restart, and the updater before a switch. **The service unit does not run it** (design lead, 2026-12-25, AIO-1264): the start makes the same check itself, and a check in front of it would keep the node from starting at all, so nobody would be there to release what the node still holds on equipment.

**From `v0.2` the check also says what a start would change** (design lead, 2026-12-25, AIO-1029). It opens the store to read, without the store's lock, so it answers beside a node that runs, and it never publishes. It looks into the store only as the user who owns the store's file or as root, because anybody else could leave files beside it that the node may not write to. It ends with 1 when it knows that a start would be refused, also by the head or by the store. When it could not look into the store, it says so and ends with 0 if the file itself is right.

Everything else moves into the store: site settings into site configuration, so they are revisioned, exported and restored with the site, and per-box tuning such as the supervision figures into box settings, which change while the node runs under the Change settings right of their group: Administer node for Supervision and resources, the Platform group's own right for update, channel, backup and retention (owner, 2026-12-20; [settings-and-rights.md](settings-and-rights.md), Three homes). Both are safety groups, so each change also needs Administer access, a fresh sign-in and a reason. The thin slice’s one file may name devices, points and bindings for now. From `v0.2` the node publishes its network, devices, points, bindings and rule into the store as a site revision at each start where they changed (AIO-1029). From AIO-1030 a point of the file can be switched off with `"enabled": false`, which disables it where taking it out retires it ([device-onboarding.md](device-onboarding.md), “Before the pages”). Only the tables the file still holds are compared, so a table that has left the file never reads as “all removed”, and a file that still has a table which left it is refused with the reason.

The file's time zone is published only while the site has none, or while the one it has came from the file. Once a person has set the zone, the key is ignored, and the start says so in the log when the two differ, because a change of the zone is an authority change that needs a sign-in and a reason. A file without the key never clears the site's zone. Before v0.4 Serve nobody can sign in, so until then the file is the one way to set the zone and to correct it.

Devices, points, bindings and the rule leave the file at v0.5.1 Faults, when the operations that draft and publish them arrive ([device-onboarding.md](device-onboarding.md), “Before the pages”). The network's row leaves it at v0.7 Diagnose, when a network can be added and changed in the workspace; its interface and local port never do. The allow list, the level table and the API's limit of commands per minute are never published from the file: a change of any of them is an authority change, and nobody can sign in for it yet. So the node reads them from the file, the first two until v0.6 Command and the third until it is a setting that a person can publish. When one of them changed, it journals the file's digest (`node.file_authority.changed`, with the digest of the list and of the table before and now, and the number before and now). The digest of the list or the table is that of its content put into one order, not of the bytes, so a comment or another order changes nothing. The table's content is its priorities and its confirmation, by whom and when: an unconfirmed table refuses every write, so the entry also tells when writes were switched on. The number is the one in force, the default where the file names none. The first start writes an entry with nothing before. A publish the pipeline refuses stops the start with the reason, and the head revision stays as it was (design lead, 2026-12-22).

**How a start takes the file** (design lead, 2026-12-25, AIO-1029):

- **Every refusal that can be known comes before the start is counted.** The start checks the rows as a whole and the zone data before it writes anything, so a refused file leaves no start, no draft and no journal entry. From v0.6 a refused start that finds open claims releases them first. It then has a start number and journal entries like any other start; one without open claims still leaves nothing ([supervision-recovery.md](supervision-recovery.md), “Loops that never reach the sweep”). Later come only refusals that nobody can know before: the store fails, somebody else changes the site while the node starts, or somebody has altered the store (too many open drafts of the node file, a head that would be too large with the file's rows). When somebody else publishes just before the file is published, the site of the file is published on top of it if the two did not change the same row and the result is valid; otherwise nothing of the file is published. The start refuses in both cases, because nobody has looked at what the site is now, and the next start reads it anew.
- **Until v0.5.1 the file has the whole tables** `network`, `device`, `point`, `fault_rule` and `rule_input`. A row of these that is not in the file is taken away, whoever made it. Rows of the head in them that do not fit together are put right by the file, because no other edit could start such a site again.
- **Any other head that is not right refuses the start by name:** a setting that is wrong, but for a time zone that the file itself has set and for which it names one now, which it replaces; a record that this build does not know, in whichever section, and a section that cannot be read whole or has another digest. A plan checks the whole site, so beside such a row no change of the file could be published.
- **No subsystem is asked, because none runs yet.** That check takes the place of prepare, and every part is then built from the head. `model_applied` stays empty until subsystems take a revision while the node runs, from v0.4.
- **The difference goes into the log,** one line for each row with its record, its key and each changed field before and after. Of a point's name and of the reason of a pass it says only that they changed, because either can name a person. The strongest class comes first, and after 100 lines the rest is a count for each record. `--check` prints the same, because what a service prints is in the system journal too.
- **A zone counts as set by a person when nobody can read who set it,** or when finding out takes longer than a limit of its own. The start leaves the zone as it is, and says why and that the file's zone was not taken. It is refused for that only when the node cannot use the zone that stays: a zone that a person may have set is never replaced by a guess.
- **What a refused start tells a person is what the next start would find.** Starting again comes first where that is enough, then what is in the way. A copy of the store comes last, and with what is lost by it: where no start gets out, where another start has said the same again and the cause is not sure, and where the files of the store are gone for good. Before the copy is put back, the values that the node has on the equipment are looked for and released at the device, because the copy does not know of them. A restore and an update give a person their advice by the same rule. It says nothing about what the updater does by itself: that goes back to its copy without a person ([node-lifecycle-security.md](node-lifecycle-security.md)).

### Sections of the site configuration

| Section | Contents | Owning note |
| --- | --- | --- |
| `model` | Buildings, spaces, equipment, groups, point meanings, relations, device places, site types, declared site tags, own words for a class, and the naming rules and equipment templates in use ([device-onboarding.md](device-onboarding.md)) | AIO-9 |
| `drivers` | Networks, devices, points and their addresses, poll classes, device profiles, enable flags | AIO-8 |
| `command` | The allow list, limits, behaviour on loss, the level table, qualification records | AIO-15 |
| `control` | Program revisions admitted, binding revisions, deployments and their mode; from v0.10.1 the patterns of blocks ([engineering-workflows.md](engineering-workflows.md)) | AIO-31, AIO-7 |
| `services` | Configured: alarm classes and the fault rule gate. Operated, kept here but never moving a revision: alarm rules and routes, recording policy, schedule and calendar content, snoozes and exclusions. Fault rule tuning belongs to the control section, through its deployment | AIO-10, AIO-55, AIO-16, AIO-56 |
| `commissioning` | Commissioning jobs with their scope and test plan, waivers, sign-offs and test scripts. A change also needs Commissioning records, which no agent holds | [engineering-commissioning.md](engineering-commissioning.md) |
| `access` | People and their identity links, agents, applications, site-defined roles, grants, policies, sign-in settings | This note |
| `settings` | Every setting from the settings register at site and narrower scopes, among them the site-wide ones: site name, time zone, units of display, locale, first day of the week, fiscal year start, currency ([units-locale-time.md](units-locale-time.md)); personal preferences, site ranges and locks. Site settings only: box settings are box state in the store, outside site revisions | [settings-and-rights.md](settings-and-rights.md) |

**The rows that the node file fills** (design lead, 2026-12-24, AIO-1029). One row for each thing, so that a plan names the point that changed, and its class follows from the field.

| Section, record | Found by | Fields, with the class of an edit |
| --- | --- | --- |
| `drivers`, `network` | its id | `broadcast`: read behaviour |
| `drivers`, `device` | its id | `address`: read behaviour. `network`, `instance`: binding basis |
| `drivers`, `point` | its id | `name`: label. `unit`, `scale`, `lowest`, `highest`, `stale_after_seconds`: read behaviour. From v0.3 on also `stated_unit`, which stands in place of `unit`, and `stale_after_reason`: read behaviour, never a label (AIO-633, AIO-713). `device`, `object_type`, `object_instance`, `property`, `kind`: binding basis |
| `control`, `fault_rule` | the library id of the rule | `program_key`, `equipment`: control |
| `control`, `rule_input` | the library id, `/` and the input | `rule`, `input`, `point`, `device_fault`, `device_fault_reason`, `out_of_service`: control |
| `settings`, `setting` | its key in the settings register | `value`: authority, until the register gives each setting its own class (AIO-552) |

- A new network, device or point is additive, and one that goes away is binding basis. A `stated_unit` or a `stale_after_reason` is read behaviour on a new point too, so a person publishes it and never an agent alone (AIO-633, AIO-713). A rule or an input is control both ways, a setting authority.
- **A new address is no other device, on BACnet.** The driver holds a device to its instance, so a device with another instance at the new address gives no reading and takes no write. A second device with the same instance is not told apart. Another instance, object or property is another thing under the same id: its bindings stay, and somebody has to look at them again. A driver whose protocol has nothing to hold a device to classes its address as binding basis.
- **A rule names its program by the key of the library's program,** not by the `pg_` id or the binding (AIO-282): the start works those out from the rows, and the same file gives the same rows on every box.
- **The row of a pass has the reason and not who approved it.** The approver is whoever published the row. The digest of the file in it would make a revision of every changed comment. Where the binding names the file that approved a pass or chose an input, that is the `node_file` of the revision that changed the row last, because that file said it, and not the one of this start.
- A number without a unit has the word `none` in `unit`, as in the file. A field that does not fit the kind of the point is absent. A field of an input that the file leaves out (`device_fault`, `out_of_service`) stands in the row with its default. So writing the default into the file is no change, and a later build with another default changes nothing in silence.
- **A number of a point is at most 9,007,199,254,740,991 either way,** the largest that a row can hold. The file refuses a larger one as a finding. Some controllers report such limits when they have none, and a range that wide checks nothing.
- The site's time zone has the key `site.time_zone`. Its row has site scope; narrower scopes come with AIO-552.
- A row has one spelling for each value. An address is written as the node prints it, and another spelling is a finding.
- Every subsystem is built from the rows of the head, read back and checked as a whole, and never from the file’s copy of them. The file adds the node settings, and until each has its place in a revision the allow list, the level table and the limit of commands per minute.
- An issue that adds a key for a network, device, point, rule, input or setting to the file adds its field and class to this table, as AIO-1321 does for `enabled`.

**The rows of the model section** (design lead, 2026-12-27, AIO-708 and AIO-712). They are declared like the rows above and go through the same drafts, plans, publishes and rollbacks. Four things that v0.2 does not have come with them: a value that is a list of ids, a kind of id (`pf_`) that several records use, checks that look at the status of a row and not only whether it is there, and a publish that fills typed tables. Beside each record stands such a table, filled in the transaction of the publish. It says nothing that the section does not. Every start compares its rows with the head and writes the difference. A row that the head does not have is deleted from it, unlike a point, whose row stays and is marked as retired.

| Record | Found by | What it says |
| --- | --- | --- |
| `site` | its id | That this is the site. There is one row at most. Its name and its time zone are settings |
| `building`, `space` | its id | The name and, for a space, its kind and parent |
| `equipment` | its id | The name, the parent and the space it stands in |
| `equip_group` | its id | The name, the kind (loop, system or set) and, for a loop or a system, the class |
| `point_meaning` | its `pf_` id | A point, its quantity, whether that is a difference, and a note on its role |
| `entity_class`, `point_owner` | its `pf_` id | An entity and one class; a point and its owner |
| `feeds` | its `pf_` id | From, to and the medium |
| `group_member`, `meters` | its `pf_` id | A group and one member; a meter and what it measures |
| `device_place` | its `pf_` id | A device, the space and a label for where it is mounted. It is declared by the issue that first writes one |
| `pairing` | its `pf_` id | The kind, the scope and up to 8 points in their order |
| `population` | its `pf_` id | The scope, what it is of, and up to 500 members |
| `derivation` | its `pf_` id | The output point, the function, the population, one source for each member in the same order, and the fallback |

- **Every one but `site` is a fact** and has the same fields for it: `status`, `source`, `basis`, `decided_by`, `decided_at` and `reason` ([site-model.md](site-model.md), “Proposed and accepted”).
- **Who makes the `site` row.** From v0.4 the setup page does, with a new `st_` id, or it takes the one that is there. Before v0.4 a start does: the first one that publishes a node file, or that finds a head without the row, in a revision of the node’s own, and it says so in the log. A store that was opened only for setup has none, and a store “has no site” when it has no such row. No draft, rollback or apply changes the id or takes the row away, because a site keeps its id for life.
- **The class of a change:** a name is a label. A new site, building, space, unit or group is additive. Every other change is binding basis, a new class, owner or relation and a new status among them, also where the fact is only proposed: a record has one class for a new row, whatever the row says. So the class of a new unit that says `accepted` at once does not hold an agent back. The rule on who decides does ([site-model.md](site-model.md), “What becomes of a fact”).
- **Nothing takes such a row away but a rollback or an apply.** A thing that is gone is retired.
- **A fact may name a point or a device that is not there any more.** The node file or a draft takes a point away, and its facts stay, because only a person decides them. That is no finding, so it refuses no start and no publish. The plan and the log of the start name each such fact, and it counts for nothing while its point is gone ([site-model.md](site-model.md), “A fact whose point is gone”). A point that the node publishes itself is in no revision, so whether a point is there is asked of the point tables and not of the head alone.
- **The node file still names equipment that is not in the model.** Its rule has an equipment id, and the file cannot state equipment. So the check that every id leads somewhere leaves out that one field, `equipment` of `fault_rule`, and a plan lists it as not checked. Without this no node with a rule could start once `equipment` is declared. From v0.5.1, when rules come from drafts, a draft that adds a rule or changes its equipment has to name a unit that is there. A rule that the file left behind goes on as it is and is listed until its unit is in the model. Whoever adds that unit can give it the id that the rule has.

### Configured or operated

Some values are set by an engineer once, and others are changed by an operator in daily work. A schedule’s weekly events and a node-held setpoint are examples of the second kind.

Each field is declared **configured** or **operated** in its schema. A configured field changes only through a published revision. An operated field changes directly, by a person with the right, with an audit record and its own value history. Both are in the export and the bundle. An `apply` from text never overwrites an operated field unless asked to by name, so restoring a file from last month cannot undo this week’s schedule edits.

The assignment across the notes: alarm rules and routes (AIO-10), recording policy (AIO-55), schedule and calendar content (AIO-56), snoozes and exclusions (AIO-16), override registers, and node-held values and their defaults (AIO-15) are operated. Alarm classes and the fault rule gate stay configured. Rule tuning is a control change through its deployment. An operated edit never moves a site revision.

## Configuration as text

The store is the authority, and text is a lossless view of it that goes both ways. An engineer can keep a whole site in version control, review a change as a diff and roll it back, and the node still runs with no repository in reach.

### Site revisions

All site configuration shares one revision stream. The site model note’s draft and revision become the general mechanism, and the model is one section of it.

- A **draft** is an open set of changes with an author and a title. One draft may touch several sections, for example a new device, its points, their meanings and their allow list entries.
- A **site revision** is a published draft: a number that only goes up, the publisher, a summary, the node version and pin set it was checked against, and digests.
- Each section has its own digest, over the list of its parts (below). The revision digest is the SHA-256 of the list of section digests. A binding can then cite the `model` digest it was decided against, and a schedule change does not move it.
- A revision is immutable. Undo is a new draft that reverses one. There are no branches in the first release.

**How a section is stored** (design lead, 2026-12-22, AIO-1035 and, for the publish in two steps, AIO-1314; v0.3). One document for each section, as AIO-110 first builds it, is full at about 28,000 points, stores the whole section again for one changed name, and grows the time a publish holds the store's write lock with the size of the site. So a section is stored in parts:

- **A part** holds the records whose id ends in the same two characters, and those two characters, in the id's alphabet, are its name. A record belongs to the part named by the last two characters of the first id in its key: its own, or that of the record it hangs on, as an allow list entry hangs on its point. Only a record with no id in its key, such as a setting, goes into the part `_`, which is not in the id's alphabet. So a section has at most 1,025 parts. An empty part does not exist.
- **The bytes of a part** are the section document as `kelva-model` writes it, `{"<record>":{"<id>":{fields}}}`, with only the records of that part. The canonical form sorts the keys, so nothing else decides the order. The part's digest is the SHA-256 of exactly that text.
- **The section's digest** is that of the list of its parts: the canonical object with each part's digest, as 64 lower-case hex digits, under its name. It is the SHA-256 of exactly that text, and of `{}` for a section without parts. The same records always give the same digest, whatever the order they were entered in.
- **A revision stores only the parts that changed.** It also names each part that it emptied, with no digest, and a reader takes that as the end of the part and does not look further back. For each part the newest row at or below the revision counts, found through an index, so a section costs at most one look-up for each of its 1,025 names, however old the site is. The difference between two revisions reads only the parts that differ.
- **A section can be read** whole, by part, and one record by its id. The list is held against the section's digest before any part is used, and each part against its own digest. A part that is missing or altered is reported by section and name, and is never read as a shorter section.
- **The digest of a revision's own row** (`record_digest`, not the revision digest, which depends on the content alone) also covers the names and digests of the parts that it changed or emptied, so the check names the revision that was altered. A later revision that takes a part from it cannot be read then, and the way out is a restore.
- **A publish has two steps.** The first runs outside the last transaction. It checks everything that can refuse the publish before it writes anything. It reads every part that the new revision takes from the old one, without the write lock, and holds it against its digest. A part that is missing or altered refuses the publish and is named with its section, unless the publish brings another one for it. Then it writes the new parts. One that is there already is compared with the text (table below). A transaction takes parts up to 1 MiB of their text together, and always at least one. Each is a turn of its own in the store's queue ([data-and-service-patterns.md](data-and-service-patterns.md), “One writer per crate, short transactions”), and the publish goes to the back of its lane after each, so it needs no pause.
- **The second step is one short transaction.** It checks that the head is still the one that the parts were made against, and that every new part is there. Then it writes the revision, the names of its changed and emptied parts, the journal entry and the new head. That one is atomic: a stop before it leaves the old revision in force. When the outcome of a transaction of the first step is not known, the revision is certainly not stored, and the publisher may try again.
- **A part that no revision names** is not a record. The next publish that needs it uses it. The rest are removed at a start, before the first publish of that start can begin, in the same small transactions. The daily check counts them and does not report them as damage.
- **The daily check** of the node store walks every revision, list and part (AIO-1270; [node-lifecycle-security.md](node-lifecycle-security.md), “Health, logs and the support bundle”).
- **Bounds:** a record has at most 64 KiB, a part 1 MiB, and a section 250,000 records and 128 MiB. A section is read and checked part by part, so its size is never one allocation. More is refused with a typed error: it names the record, or the section, or for a full part the section, the part, its size and its largest records, because nobody can move a record to another part.
- **The typed tables** that a publish fills for its readers ([driver-binding.md](driver-binding.md), “The tables follow the head”) are written in the second step. In a trial on a cloud machine 5,000 changed points took 18 ms, and a first publish of 100,000 took 240 ms. An edge processor may take five times as long, so by estimate 5,000 are about 90 ms there and past the 50 ms; AIO-706 measures it. The first publish of 100,000 does not fit on any box and is settled before a site of that size is promised (AIO-1315).

What a publish does with what it finds (design lead, 2026-12-27). It was tried on a real SQLite, with 41,185 publishes and an end of the process between any two transactions: every read gave the right section or an error.

| What a publish finds | What it does |
| --- | --- |
| A new part, and nothing under its digest | Writes it |
| The part is there, from a publish that did not finish or from an older revision | Uses it |
| Another text is under its digest | Refuses, and names the part. Nothing is written over it, so the way out is a restore or other content |
| A part that it takes over is missing or altered | Refuses, and names it, unless the publish brings another one for it |
| It brings the same content for a part that is missing | Writes it again. To pass over it because nothing has changed there would publish a head that nobody can read |
| It brings the same content for a part that is altered | Refuses, and names it, as for any other text under a digest |
| The list of the head cannot be read | Refuses, and names the section. The way out is a restore |
| The head has moved after the first step | Does the work once more, and uses the parts that are written |
| A part of the first step is gone at the second | Refuses. The old head stays |

The 1 MiB of a transaction is a first value, and AIO-1314 sets it by measurement. By the figures of AIO-110 a megabyte takes about 13 ms on a laptop, and an edge processor may take five times as long, so by estimate 1 MiB passes the 50 ms there and the value goes down, for example to 256 KiB.

A trial with made-up points on a cloud machine, not on the edge class: at 100,000 points a section is 31 MB and its largest part 41 KB. No transaction of the first step took more than 16 ms, and the second about 10 ms. A changed name stores about 29 KB there and about 2 KB at 5,000 points.

The alternative is a stream per section. It keeps each note’s history separate, and it makes a change that spans sections impossible to publish or undo as one act. That is why one stream is recommended; it is owner question 2.

### The site directory

`kelva site export <dir>` writes one revision as a directory of JSON files. `kelva site plan <dir>` compares a directory with the node and prints the plan. `kelva site apply <dir>` turns the difference into a draft, or more than one where reachability is a part of it (“The confirm window”), and publishes it through the normal path.

| Property | Rule |
| --- | --- |
| Deterministic | The same revision always exports the same bytes: keys in a fixed order, entries sorted by id, one fixed number form, one field per line |
| Round trip | Export then apply changes nothing. The gate tests this on every schema |
| Schema-checked | Each file kind has a published JSON Schema generated from the node’s own types, so an editor can check a file before the node sees it |
| Ids inside | A file’s name is a readable slug with a short id suffix, such as `ahu-3.eq_01jx2k.json`. The name carries no meaning; the id is read from the content |
| Grouped for review | One file per equipment with its point meanings, one per device with its points, one per deployment, one per pattern of blocks ([engineering-workflows.md](engineering-workflows.md), “Palette and patterns”), one each for the level table, roles, grants, site types, declared site tags and own words for a class |
| No secrets | A secret appears only as its `se_` id. The directory is safe to push to a shared repository |
| Self-describing | A manifest names the format, the node version, the pin set, the base revision and every section digest |

A new entity in a hand-written file needs an id. `kelva id new eq` prints one, and `kelva site fmt` fills any entry marked `"id": "new"` and rewrites the file in canonical form.

The site directory is JSON, like every file that Kelva defines ([data-and-service-patterns.md](data-and-service-patterns.md), “File formats”). It is the syntax of the canonical document, it has no scalar that reads two ways, and its schema tooling is the most mature. A file of the directory has no `note`: every field in it is a part of the revision, and the reason for a change is the summary of its draft. The one exception is `$schema` at the top, which an editor may need: it is accepted, is no part of the revision and is not written by an export.

Bulk point work is often done in a spreadsheet. Tabular kinds can also be exported and brought back as CSV into a draft, through the file import proposer the site model already defines.

### Why the store and not the files is the authority

| Option | For | Against |
| --- | --- | --- |
| The store is the authority, text is a view (recommended) | The workspace, the command line, an agent and a text edit all go through one draft and publish path. The node needs no repository. Operated fields and gated acts stay safe | Two places can differ until someone exports. The diff command makes that visible |
| Files in a repository are the authority and the node follows them | Familiar to software teams. One history | Every edit in the workspace becomes drift to be reverted. A site depends on a repository being reachable. Operators’ daily edits fight the files. Promotion and qualification gates do not fit a file |

This is owner question 1. A site that wants the repository to lead can still work that way by convention: export after every publish, or publish only through `apply`. A switch that forbids workspace edits belongs with fleet rollout, which is reserved.

### What a file cannot do

A text file states intent. It never carries an authority the node did not grant on site.

- A deployment written as `active` is taken as active only where this node holds the promotion record for it. Anywhere else it arrives in shadow, and the plan says so.
- A point on the allow list still needs its on-site test write before automation may command it.
- The level table still needs its confirmation on site before any write.
- A point is never opened to agents by a file. The plan names each opening that the file holds and the node does not, and leaves it out ([command-authority.md](command-authority.md), “Points that agents keep off”).
- A grant in a file is an authority change. It needs the administrator right and a fresh sign-in, as in the workspace.

### Three kinds of drift

| Drift | Example | How it is found | What the node does |
| --- | --- | --- | --- |
| Text behind the store | A technician enabled points in the workspace after the last export | `kelva site diff <dir>` compares section digests, then rows | Reports. A person exports or applies |
| Field behind the configuration | A controller was replaced, an object’s units changed, an object list lost a point, a priority slot holds another writer’s value | A periodic reconcile compares each device with its recorded facts, at a pace set in AIO-8 | Raises a drift finding with both values. Never rewrites configuration and never writes configuration to a controller |
| Running state behind the revision | A driver network has not yet taken a new poll class; a deployment runs on an older binding revision | Each subsystem reports the revision it is running | Shows “in effect” beside “published” per subsystem, and alarms if they stay apart |

Desired state in this design is the published revision. The node converges its own subsystems to it. It does not converge the building: a difference in the field is a finding for a person, in line with every earlier decision that the node never fights another system.

## How a running node takes a change

A change is checked as a whole, shown as a plan, put in force by one transaction and then taken up by each subsystem at a boundary that is safe for it. The building keeps running throughout.

### The steps

1. **Draft.** Changes collect in a draft, from the workspace, the command line, a text apply or an agent. Nothing running is affected. A draft (`dr_`) is a ledger record with a title and an author: open, published with the number of its revision, or discarded, and never deleted. Its changes are rows of their own, each with who, when, the value before and after, the source and a reason; one that is taken back is marked and stays. Opening and discarding a draft each have a journal entry, and the entry of the publication names the draft. The draft has a revision number of its own, so that two people who edit it notice each other. Whoever adds a change also names the head they read. When somebody else has published, removed or created that row since, the change is refused and the author reads the row again; otherwise a change made from an older copy would undo theirs with nobody told. A row that the draft has changed already keeps the head of its first change (AIO-723). The number of changes in one call and in one draft is bounded, and more is refused with a typed error (AIO-723).

   **An edit never builds a section** (design lead, 2026-12-22, AIO-1096, v0.4). An edit here is a call that adds changes; opening, discarding and taking a change back read little and need no place.

   - It takes its place before its request is read into values, and holds it until the change is stored. Two edits run at a time in a node, beside the one plan or publish. The next one waits 8 s at most and is then refused as busy.
   - It reads only the parts that hold the named rows (“How a section is stored”), each part once and held against its digest. Where the head it was read from and the present head have the same part, that part is read once for both. Stored rows are compared as canonical text, found with one pass over the part, and are never built. Rows that the draft has changed already are read one at a time as well.
   - What the call brings has a limit on what it takes in memory, counted as for a plan before it is built, so that the whole edit stays inside 8 MB, whatever the size of the site.
   - It reads the parts in the order of their names. For each named row it keeps whether the row has moved and how long it is, and its text only while the sum is inside the limit of a call. The answer is worked out afterwards, in the order of the call, so the refusals come in the same order as before. Only a damaged part goes before them: the first one found is named.
   - The worst call that the limits allow should end within 2 s on the edge class. AIO-1096 measures it, and lowers the number of rows in a call where it does not.
   - **An act that only takes authority away waits for neither place, and a damaged part does not refuse it** (“Acts that only take authority away”). These acts have one place of their own, also of 8 MB. A draft of a person that removes a grant takes nothing away until it is published, so its edits wait like any other.
2. **Validate.** Three passes: each row against its schema, in which every field declares its type, its class and whether it must be there, so a record in which a field that it needs is missing or null is a finding (a grant needs its principal, its scope and who gave it, a role its rights, an allow list entry its point); every reference against an existing, unretired id, with the two exceptions in “The rows of the model section”, and a building, a space, a unit or a group that a grant names has to be accepted too; then whole-site rules. A reference to a kind of record that no revision holds yet is checked for its form and kind only, and the plan lists it as “not checked”. Whole-site rules include the level table order rule, an accepted owner for every classified point (one with an accepted class; a point with neither class nor owner never blocks), and no grant wider than the rights of whoever gives it (for Shadow own draft, which no person holds, that is Fault work and Publish at every place of the grant). The last one is judged for the grants that a draft adds or widens, against the person who publishes them, and never again for a grant that is there. A grant is widened when it gives anything that it did not give before: another principal, role, right, place or level, a later end, the remote flag, or a role it names that holds more. So a right that is added to a role is judged at the place of every grant that names it. The rule stops there, because otherwise the end of one administrator’s access would make a finding of every grant that they gave, and nobody could publish any more (design lead, 2026-12-23, AIO-1091).
3. **Prepare.** Each subsystem is asked whether it can take the new revision: the driver layer, the point table, command authority, the runtime, each service. A subsystem that cannot says why, and the publish is blocked. All are asked at the same time, and a plan or a publish waits 5 s for them in all. One that has not answered by then counts as a refusal that says so, and a late answer counts for nothing. A plan asks, and a publish asks again with its own documents, after its read of the store has ended and before its turn to write. The question names the head that the revision would follow, and an answer holds for that head alone: a subsystem that counts rows over several sections may say yes on one head and no on the next. So a publish that has to work a second time, because the head has moved, asks again, inside the same 5 s (design lead, 2026-12-22, AIO-725).
4. **Plan.** The node lists what will happen, by change class (next table), with the impact the site model note defines: bindings undercut, derived points changed, applicability gained or lost. It names the draft with its number and a digest of its changes, the number and digest of the head it was made on, and the class of each of its rows. The last is there because an update of the node may give a field another class between the plan and the publish: the publish works the classes out again and is refused when they differ. From v0.3.1 it also carries a digest of the bindings that the publish undercuts, for the same reason (AIO-730; [site-model.md](site-model.md), “Impact”). A row that has changed since it was drafted is named there with three values: the one the author read, the one of the present head and the one the draft would set. A row that another open draft touches as well is named too. Neither blocks anything, with one exception: **an older draft gives nobody authority back.** A change holds the whole row, so a draft from before somebody took a remote flag or an allowed point away would set it again, although it only moves a date or a limit. When a draft would set a row or a field that was there in the revision that the change was made from and is gone from the head, and whose absence only takes authority away, the plan has a finding that names it. The same holds for a field of the class authority that the change itself leaves as it read it, and that is another one in the head: an owner who moved the end of a grant forward does not get the old end back from a draft that only changes its place. The finding goes when the change is taken back, and stays away when it is then made again, because it starts from the present head. An apply and a file import are judged in the same way, by the base revision that the manifest names: what was there in it and is gone from the head is a finding, until somebody exports anew and adds it. Where no revision of this site is named, as in a CSV file, or the node no longer has that revision, the plan lists everything that gives such authority back, before the rest, and the call has to say that this was read. Otherwise a script that applies the site's files would put back at night what somebody took away in the evening (design lead, 2026-12-23, AIO-1091). The plan has a token.
5. **Publish.** A person with the right presents the token, or an agent does for a draft of the label and additive classes, or for a shadow run of its own draft, and for nothing else. A draft that was edited after its plan is refused, because the plan names the draft’s number: nobody publishes what another person added and they never saw. So is one whose changes have another digest than the plan has, which a restore can bring about, since the older store gives the draft's number a second time (design lead, 2026-12-22, AIO-725). If the head revision moved since the plan and the two touch the same rows, the publish is refused and planned again. If the head touched other rows, the change is put on the new head and validated again as a whole, and it is refused and planned again when a finding, its class or its impact now differs from what the person approved. The revision, its digests and its audit record are one transaction.

   The publish works the plan, the documents and the digest out from one read of the store **before** it takes its turn to write, because that takes far longer than the 50 ms for which a write may hold the lock ([data-and-service-patterns.md](data-and-service-patterns.md)). The transaction compares the head's number and digest, the draft's number and state and, from v0.3.1, the number of the newest binding revision (AIO-730) with those that were read, and writes. When one differs, nothing is written and the work is done once more. A draft that has another number or state by then is refused in that second round, before any subsystem is asked. When the head has moved, the subsystems are asked again (step 3), and when it or the bindings move a second time, the publish is refused as busy. What is published is always what was read. The digest in the plan and the one in the journal entry are the same one, worked out from that read, so a change altered in the file before it refuses the publish. The transaction does not see one that is altered after it: the check of a published draft against its entry finds that later.

   From AIO-1314 (v0.3) on this read is no longer one read transaction. A plan and a publish read in steps of at most 50 ms, because a longer read can take the store's log past its bound ([data-and-service-patterns.md](data-and-service-patterns.md), “One writer per crate, short transactions”). A stored revision never changes, so at the end they compare the numbers of head and draft, and the draft's state, with those from the beginning. When one differs, a plan does its work once more, and is refused as busy when one differs again. A publish compares them in its transaction as well, as above. Until then one plan or publish of a large site can take the log past its bound.

   Until a publish has two steps (AIO-1314, v0.3), the transaction also writes each changed section whole, or from AIO-1035 on its changed parts, so by the figures of AIO-110 the 50 ms hold only up to about 3 MB of them. After it, the parts that a lost try wrote stay, and the next try uses them.

   **One plan or publish runs at a time in a node,** since each takes much memory ([performance-budget.md](performance-budget.md)). Publishes go before plans, and otherwise the order is that of arrival. The next one waits for its place, 8 s at most, and is then refused as busy, with the advice to try again. One publish can hold the place for longer than that: its work twice, 5 s for the subsystems, and its waits for the store. The place is free when the work has ended, not when the caller has gone. Which caller goes first is for the API ([api-agent-interface.md](api-agent-interface.md)).
6. **Apply.** Each subsystem is given the newest revision, takes it at its own boundary and reports the revision it now runs, or why it could not take it. It may skip those between. One that has said nothing 60 s after the publish counts as a gap (“When apply fails part way”); its late answer still counts, other than in prepare.
7. **Confirm,** for changes that can cut off access only. See below.

A dry run stops after step 4. It is the same call an agent uses to explain what a draft would do.

### Change classes

The publish step works out the class of each change from the rows it touches, not from the screen it came from.

| Class | Examples | Takes effect | Extra bar |
| --- | --- | --- | --- |
| Label | Name, description, a declared site tag, an own word, and an accepted site type, where the change moves nothing ([site-model.md](site-model.md), “What a label may move”), floor plan position; a pattern of blocks; a commissioning job, its test plan, a waiver, a sign-off, a test script | At once. Draft and publish are one action | None; a row of the `commissioning` section needs Commissioning records |
| Additive | A new network, device or point; enabling a point. Any grant, role or allow list entry is Authority, never Additive. An accepted multiplier, a `stated_unit` or a `stale_after_reason` on a new point is Read behaviour | A point: live, at the network task's next cycle. A network or a device: only with a start of the node until AIO-1318 (v0.5.1). A running node refuses a publish that adds, moves or takes one away ([driver-binding.md](driver-binding.md), “How a changed set of points is taken live”) | None |
| Read behaviour | Poll class, unit conversion, range, stale-after; the decoding of a register, its accepted multiplier included, also on a new point ([driver-binding.md](driver-binding.md), “Modbus”; design lead, 2026-12-23); a unit value, whether or not a program reads it ([engineering-workflows.md](engineering-workflows.md)) | At the network task’s next cycle. The point’s history marks a configuration epoch. A unit value: at a frame boundary | The plan names every binding that reads the point or the value. An assumed value for an active deployment needs Promote on the unit |
| Binding basis | A point’s class or owner, a relation, a population; the parent of a site type; a site type or tag change that moves something into or out of an alarm rule’s scope or a schedule target | Published at once; bindings are flagged “needs rebinding”. A change of a type or tag alone flags none | The publisher chooses hold or run for each active sequence whose binding is flagged (decided in AIO-9) |
| Control | A new binding or program revision, a deployment’s mode | Through shadow and promotion (AIO-31). Never by editing a running instance | The promotion gate |
| Authority | Grants, roles, policies, a tag change that moves something into or out of a grant’s scope, limits, the allow list, the level table, sign-in settings, company records and whose company is whose; adding and removing an identity provider, a provider’s mark, the remote address ranges, removing an ACME server, pairing and unpairing the site link | At once | Administrator right and a fresh sign-in |
| Reachability | The settings of an identity provider that is there, a served certificate and its source, the listener’s TLS versions and key exchange, the node’s own BACnet instance | At once, then a confirm window | Administrator right and a fresh sign-in. Reverts on its own if not confirmed |

Two rules hold across the classes. Inside a revision, each subsystem applies what narrows authority before anything else of it. And an act that does nothing but take authority away does not wait for a publish at all (“Acts that only take authority away”, below). A point that leaves the allow list has its claims released, paced like any release. When the node restarts between the publish and the release, the start does it ([command-authority.md](command-authority.md), “Leases across a restart”). The end of a grant moves no equipment by itself ([command-authority.md](command-authority.md), “By failure”). An occupant request’s claim belongs to the request service, not to the app’s grant, so it stays when that grant is removed; a point that leaves the allow list ends it there like any claim ([after-hours-requests.md](after-hours-requests.md)).

### Acts that only take authority away

Somebody who ends a grant wants it to stop now. A publish can be refused or held up: a subsystem hangs, another plan has the place, the head moves, a part of the store is damaged, the disk is full. So these acts count first and are published afterwards. They come with the first publish through the API, at v0.4 (design lead, 2026-12-23, AIO-1091 and AIO-1131). Before that nobody publishes while the node runs.

**Which acts.** The list is closed, and each act is an operation of its own:

| Act | What it takes out of the document | From |
| --- | --- | --- |
| End a grant | Its row | v0.4 |
| Take the remote flag off a grant | That field, with the end that the flag has of its own | v0.6 |
| Take points off the allow list | Their rows | v0.6 |
| Close points to agents ([command-authority.md](command-authority.md), “Points that agents keep off”) | That field of their allow list entries | v0.11 |
| End a provider’s group row | Its row | v0.17 |
| Remove an identity provider | Its row, with its group rows | v0.17 |

- **Such an act only ever takes something out:** whole rows, the remote flag, or the opening of a point to agents; a flag or an opening is absent where it is off. So the document gets smaller, no limit on size can refuse the act, and what waits can be put on top of any head. To end a grant is to take its row out, and not to write a time into it, because a clock that is set back would make it live again.
- **What was ended does not come back under its old id.** Whoever gets the access back gets a new grant with a new id. The id of a grant or a group row that was taken out, by an act or by any other publish, is never published again: a rollback leaves such a row out and names it, and an older draft or an apply that brings it is refused and names it. What has no id of its own, or keeps it, such as a point on the allow list, its opening to agents, a remote flag or an identity provider, comes back only when somebody asks for exactly that (“The steps”, the plan; “Rollback”).
- **The node decides, never the caller.** Each kind of record declares whether taking a row out only takes authority away, and each field the same for its absence. There is no default, so whoever adds a record has to say it. The act goes this way only when every row that it touches says yes.
- **These are not on the list,** because they can give as well, or because another act does the same at once. They are published like any change, and whoever cannot wait takes the quick way beside them:
  - a remote address range, since those who use it become local: disable the person, or close the remote access switch at the console;
  - a limit or a range that is removed, and the level table: trip the stop switch, or take the point off the allow list;
  - a mark, and a role: end the grants;
  - an ACME server, and an end date that moves to a day still to come.
- **Operated acts need no publish:** disabling a person, an agent, an application or a service, ending a session or an access window, revoking a token, ending one person’s group role, turning off standing remote access for outside parties. They count, are stored and are answered in the same way, with their own row in place of the one that waits.
- An act has at most 1,000 rows, and all of them count or none. More is refused before anything counts. The group rows of a provider that has more go first, in acts of their own.

**The order:**

1. **The checks of the act.** They run on the core side when it takes the order, one act at a time, against what counts at that moment, and only they can refuse it: the right, the fresh sign-in, the second factor of a remote session, a reason, the 1,000 rows, and whether an Administrator is left ([settings-and-rights.md](settings-and-rights.md), “Ending access”). They read memory only. A fresh sign-in is judged for the time at which the person asked. That the person’s own access and session still stand is judged now. Somebody may end a grant of their own.
2. **It counts.** What was taken away is on a list in memory that every decision reads (below). So it counts from the next request, also when the part that decides rights hangs or still runs an older revision. An open connection makes no next request, so every open stream, stored selection and tail of the log of the principals concerned, and of the agents that they sponsor, is checked again at once. The release of the claims on a point that the act took off the allow list begins here too. The end of a grant moves no equipment ([command-authority.md](command-authority.md), “By failure”).
3. **It is stored** in one short transaction: a waiting row for each row that it takes out, with the journal entries. This reads no part of a section, so damage there does not matter. From here on a restart does not bring the authority back. When the store does not take it at the first try, that is a line in the log at WARN at once, with the ids. It is tried again after 10 s, then after twice as long each time, up to 60 s. A try after one whose outcome nobody knows looks first whether the rows are there.
4. **It is published.** The node makes a draft of its own with that act alone, in the name of the person who acted, and publishes it as one revision. The draft, its change and its publication are stored only in the transaction of the revision, so a try that fails leaves nothing behind. The same transaction writes the number of the revision into the waiting rows, which then wait no more. No subsystem is asked in prepare, because none could stop it, and no finding stops it. An act of the list never makes a new finding: a rule of the whole site that such an act could break is not written as a finding, and neither is a reference to a row that such an act took out.
   - It goes before every other publish and waits for the place of the acts without a limit, never refused as busy. When the head has moved, it is made again at once. When a damaged part or the disk is in the way, it gives the place back and is tried again at the same intervals as the store, so it holds up no other act.
   - It can move the head while another publish works. That one then works a second time, inside its 5 s of prepare for both rounds. When a subsystem has no time left to answer in the second, the refusal says that the head moved. Two acts, one after the other, can refuse it as busy. Its plan can simply be asked for again.
   - When the head has none of its rows any more, the waiting rows get the number of that head, without a revision of their own.

**The list in memory** is in `kelva-base`, because the permission check and command authority both read it. The permission check has it as a condition of each permit, for the principal and for the sponsor of an agent (“The permission engine: Cedar”).

- An entry names the record, the key of the row and, for the remote flag or an opening to agents, the field. There is one at most for each row.
- **Until its revision is stored an entry counts against every revision. From then on it counts against the older ones only.** Whoever decides asks with the number of the revision that it runs. So a part that hangs on an old revision lets nobody in again, and a point that somebody puts back on the allow list counts with the newer one.
- **An entry goes away** when its revision is stored and every part that decides rights by that record has reported that revision or a later one, or was built anew from it.
- **A request that is still under way** may have taken its policies from the revision before that. So when entries leave, the list keeps one number for each record, the highest that has left. Whoever asks with an older revision than that is told that every row of the record is taken away, and decides again, once, with the revision that its part runs now, the question about an agent’s sponsor included. When it is told so a second time, or its part was given up, it is refused.
- **What an ordinary publish takes away goes on the list in the same way,** when its revision is stored, and also while nobody knows whether it is stored. A row that it changes counts as taken out for a part that has not taken the revision within a second. Where the absence of a row could give something, as with a limit, that part then gives nothing on what the row belongs to. One entry stands for all rows of a record when a publish takes out or changes more than 1,000 of them, or when the list has more than 10,000 entries with a number. Rows that a publish adds are not counted. The allow list has no such entry, and its rows count toward neither limit: it gets one for each row that a publish takes out or changes, however many, because a site has no more of them than points. The one entry has the highest number of those that it replaces and leaves by the same rule; what is taken away later has entries of its own. An entry that still waits is never merged.
- **Only an entry for a point that was itself taken out releases claims.** A changed row, the one entry for a record and the number that is kept refuse what is new: a new claim, another value, a stronger level, and access. They never stop a renewal, because a refused one ends a short lease within seconds, and then the point follows its behaviour on loss. A claim that is there is renewed with the value that it has until command authority has taken the revision. A frame that brings another value renews it with the old one, and this is no refusal that parks the instance. The price is a value that stands still for as long as the gap lasts, and the gap is reported. So neither a large import nor a move in the level table lets go of a building ([command-authority.md](command-authority.md), “Behaviour on loss, set per point”). An entry for a grant that was itself ended stops the renewals of its holder, as “By failure” there says.

**For as long as an act waits,** every subsystem is given each new head with the act on top, and so is every part that a start builds. A change by somebody else to one of its rows does not bring it back, and is refused with `access_end_waiting`. The undoing of a reachability change is not refused for it: it leaves such a row out. A bundle carries the waiting rows, and a step that carries ended access over counts them as ends, also when the section itself is damaged ([node-updater.md](node-updater.md)).

**A start reads the waiting rows** before it builds anything that decides rights.

- The journal has an entry for each row that an act took out. When a waiting row cannot be read, the start takes the rows of every act from there that has no entry of its revision yet.
- When an entry cannot be read either, every part that decides rights by a record of the list stays without a revision and gives nobody anything: access, and from v0.6 command authority too (“When apply fails part way”). That is a line in the log at WARN and a value that can be read, and from v0.5 a High node alarm. The way back is a restore, or a list at the console of every live grant and every allowed point, which a person confirms or ends one by one. That list is built with the review after a return, at v0.12 (AIO-1065). No site has a node before that, so until then such a store is made anew.

**A change by somebody whose access ends.** Every change that gives access, a publish among them, looks at the list and at its author’s access and session once more when it has its turn to write, and before it writes anything: also one that enables a person, sets a password, makes a token, opens a window or gives a group role back. When the author’s access or session is gone, it is refused and nothing is written. Otherwise a grant that waits for its place could still make an Administrator after its publisher has been put out.

**The last Administrator.** The check and the store cannot be one transaction here, because the act counts before the store has it. So the core side keeps in memory who counts as an Administrator. A start builds that from the head with the waiting acts on top and from the accounts: enabled, with a local password that works, no link to a provider, and the mark. The end date of a grant is judged by the clock at each check.

- **Who is taken away** counts as gone before the store is asked. When a publish or a link is not stored, they count again. Whom an act took away stays gone, stored or not, because the act counts already. While nobody knows whether it was stored, they stay gone, and the core side reads the head again every 10 s until it knows. So two people who end each other’s access at the same moment never both succeed.
- **Whom a change makes an Administrator** counts only once it is known to be stored: a grant, enabling, a password and unlinking alike.
- **Every publish of the `access` section** and every link to a provider takes part, and is judged by what it leaves as a whole. A publish says whom it takes away when it has its turn to write and not earlier, so nobody shields themselves with a draft that waits.
- **An act that meets such a change** waits for its outcome inside its 2 s, and other acts go on meanwhile. Then it is refused with `access_last_administrator`, and the text says that a change is still under way.

**Who ended it is kept for good.** The table of the waiting rows (`model_taken_away`) keeps the row of a grant and of a group row also when its revision is stored: its id, the principal, who ended it, whether that was the owner’s side, and when. An ordinary publish that takes such a row out writes one too. It outlives the row of the grant and any pruning of the journal, because it decides who may give the access back ([settings-and-rights.md](settings-and-rights.md), “Ending access”) and which ids are used up. The row of a point or of a remote flag is deleted once it is published. When a row that is kept cannot be read, its id counts as used and its end as made by the owner’s side; when the id cannot be read either, no grant and no group row is given back under an id that an older revision had.

**The journal** has one entry of the kind `model.authority.ended` for each row that an act takes out, with the row as its subject, and one of the kind `model.authority.act` for the act, with the reason and the counts. The id of the act joins them. A pruning keeps the entries of an act that still waits, because a start may need them. So neither kind holds a list ([data-and-service-patterns.md](data-and-service-patterns.md), “A cap never keeps equipment held”). AIO-1131 measures the transaction with 1,000 rows on the edge class, and lowers that number when it holds the lock for longer than 50 ms.

**What the person is told.** The answer comes when the revision is stored, and after 2 s at the latest. It says one of three things, and lists show the access as ended from step 2 on:

- `published`: it is done, with the number of the revision.
- `waiting`: it counts, and it is kept. The revision follows, and what is in the way is named. A field of the answer says where it is kept. `store` outlives everything. `run_directory`, from v0.6, outlives a restart of the node but not one of the box.
- `until_restart`: it counts now, but nobody knows that it is kept anywhere: the store has not taken it, or has not said so. A restart before that can bring the access back. The node goes on trying, and tries once more when it is stopped.

An act that waits for more than 60 s is a line in the log at WARN and a value that can be read, and from v0.5 an alarm. Before v0.6 nobody commands equipment through the API. From then on what the store has not taken is also kept in a small file in the run directory, as for a stop that the store did not take ([command-authority.md](command-authority.md), “The stop switches”; AIO-1130). That directory is empty after every restart of the box, a loss of power or not.

**The key of a request** is kept with the act in memory and then in the waiting row, and holds nothing up: the rule that the record with the key is written before the work starts does not hold here ([api-agent-interface.md](api-agent-interface.md)). So a second try is the same act. After a restart that lost an act (`until_restart`), the same key is a new act.

**A late act counts.** An act of the list, and an operated one from above, passes through the handle of an API that has ended, like a release and the trip of a stop switch ([supervision-recovery.md](supervision-recovery.md), “Fencing a given-up commander”). It can only take away.

- A grant and a group row are named by their id, so access that was given anew has another id and stays.
- An allowed point and a remote flag have no id of their own. Their act names the revision that the person saw. When the row was set again since, the late act counts all the same, and its entry has that revision, the time of the request and the time it came.
- A late disable can hit a person who was enabled again since: it counts too, with both times in its entry, and an Administrator turns them on again.

### The confirm window

A reachability change can lock out the person who made it. After such a change is applied, the node waits for a confirmation from a new session that reaches it through the changed path. With no confirmation inside the window, 10 minutes until AIO-470 makes it a setting, the node publishes the reverse change itself and records why.

**It is built at v0.7 Diagnose** (design lead, 2026-12-23): the window, the confirmation and the reverse change with AIO-1112, a start that finds a change waiting with AIO-1113, and last who may confirm and from where with AIO-470. Until all three are there, no such change is published while the node runs. From v0.4 the settings of this class are shown and cannot be changed (`setting_needs_confirm_window`), and the plan of a draft with such a change has the finding `reachability_needs_confirm_window` (AIO-552). The revision of the node file is the exception, as below. AIO-470 takes both out. The node’s own BACnet instance is a value of the network row, so until v0.7 it is set in the node file and changes at a start. A certificate that the node issues to its own listener anew, for a new address or before the old one ends, is no change of this class and is never held back: no row changes, and it comes from the authority that the browsers trust already.

This is the only automatic rollback in the design, but for a pairing of the site link without a handshake ([site-link.md](site-link.md)). It undoes a change to how people reach the node, never a change to what the node commands. The rules (design lead, 2026-12-23, AIO-1112 and AIO-1113):

- **Such a draft holds nothing else.** A plan with a reachability change beside any other has a finding that says so. So the reverse change is always the whole revision, the other way round. A rollback over several revisions, one of them of reachability, makes two drafts, and so does `kelva site apply`: everything else is published first and the reachability part last. What refers to a row that this part adds, and what removes a row that this part stops using, is published after its confirmation, with another call. A crypto profile that changes the listener makes two drafts as well ([certificate-tooling.md](certificate-tooling.md)).
- **These do not wait for a confirmation:** adding and removing an identity provider, with its group rows in the same publish; its mark; every change of the remote address ranges; removing an ACME server ([certificate-tooling.md](certificate-tooling.md)); pairing and unpairing the site link, which have rules of their own ([site-link.md](site-link.md)). They are of the class authority and count at once, and neither the end of a window nor a restart undoes them, but for a pairing without a handshake, which the link itself undoes. So what somebody has ended does not come back, and a new provider can have the group rows and linked accounts that somebody needs to sign in through it. Not all of these only take away; which acts go before every publish is a closed list (“Acts that only take authority away”). Somebody who can sign in without the provider always stays (“Removing a provider”), and what a range may hold is in [remote-administration.md](remote-administration.md). A renewal that the node makes itself from the source in force, for the same names and the same anchor, does not wait either: nobody would confirm it at night.
- **One is unconfirmed at a time.** Another is refused until it is confirmed or undone, with the time that is left. Every other publish is checked twice meanwhile: as it is, and with the reverse change on top of it. The two checks run one after the other inside the same 250 MB, and the plan shows both. The publish is refused in the same way when it changes a row of the unconfirmed one, or when the second check has a finding, or passes a limit, that the reverse change does not have without this publish. So one old finding does not stop every publish, the repair among them, and the same build can always publish the reverse change.
- **What has been taken away since stays away.** To remove a row of the unconfirmed change by a change of the class authority is not refused, such as a provider whose settings wait. The reverse change leaves that row out, with what refers to it, and is never refused for it. When nothing is left to reverse, the change waits no more, in the same transaction. An edit of such a row is refused, also one of the class authority: whoever cannot wait undoes the change first, which counts at once.
- **No update while a change waits.** The preflight, a switch and a rollback that a person asks for are refused until the change is confirmed or undone, with the time that is left ([node-updater.md](node-updater.md)). Otherwise a new build could refuse a row that the undo brings back. The one exception is an undo that damage of the store keeps out, since the repair can come with an update.
- **The window** runs on the boot clock, from when the last subsystem has reported the new revision or has a gap, so from 60 s after the publish at the latest.
- **Only what is in force is confirmed.** A subsystem names, when it is declared, the records it takes that carry how people reach the node. A confirmation is refused for as long as one that takes the changed rows has not reported this revision or a later one: the session then came in on the old path, and the change would take effect later with nothing left to undo it. A gap of any other subsystem does not matter. When it takes the revision late, the window begins anew, unless the reverse change is being tried already. A replacement of a service that had reported the revision before does not begin it anew, or an API that keeps failing would renew the window without an end.
- **That a change waits is stored in the transaction of its revision,** so a crash right after the publish does not lose it. A confirmation names the revision, and counts for as long as the reverse change is not stored, also after the window has ended: the transaction of either looks whether the change still waits.
- **Who confirms and who undoes.** Whoever sees that the change was wrong can have it undone at once, since a draft of their own on those rows is refused. Confirming and undoing each need what publishing that change needs: the same right, a fresh sign-in, the same rule on the origin, and an owner administrator where the publish needed one. No agent does either.
- **The reverse change** goes through the same door as every publish, by the service `node` or the person who asked, and needs no confirmation of its own. A subsystem that says no in prepare, or nothing, does not stop it, because nobody may stay locked out for the sake of one part; when that one cannot take it then, it is a gap. No finding and no limit of the site stops it either, because the rows that it puts back were in force before: it is stored, the finding stays on the head and is shown, and a person repairs it with a later draft (“A head that has a finding already” below). When it is refused as busy, or the store does not take it, it is tried again every 10 s without an end, and the change counts as undone only when it is stored. While a damaged part of the store refuses it, the console at the box is the way in.
- **A start that finds an unconfirmed change undoes it.** The boot clock has begun anew, the wall clock may not be trusted yet, and a new window at each start would never end while the node keeps restarting. So a person who is locked out gets in again by switching the box off and on. The price is that a power cut or a restart inside the window undoes a good change as well, and the journal says so.
  - In memory first: the start works the undo out when it reads the head, and every subsystem is built from the head with the undo on top. So the changed path is not taken again, whatever the store does.
  - When that does not work, the start goes on with the head as it is, for every subsystem, says so, and a new window begins. That is so when the rows from before cannot be read, and when a subsystem that takes the changed rows cannot take the old ones any more, such as a certificate that has ended. The console is the way in. When that window ends without a confirmation, nothing is undone, because there is nothing to go back to. The change stays, the journal says that nobody confirmed it and why it could not be undone (`model.revision.kept`), and nothing waits any more. So the next draft can put the rows right. Whoever asks for the undo in that window is refused with the same reason. The same holds when the rows from before turn out missing or altered while the node runs. An error of the disk is no such case and is tried again.
  - Then stored: after command authority has taken up the claims from before ([supervision-recovery.md](supervision-recovery.md)) and before the listener opens. When the store is busy, the start waits. When the disk is full or fails, the start fails, as for the number of the start.
  - Only damage of the store leaves the undo unstored. The start goes on with what it has built, reports a gap with the reason `undo_not_stored`, and tries again every 10 s. Until then every subsystem is given each new head with the undo on top, and nobody can confirm the change, since no subsystem runs it.
  - The node file is compared with the head after the undo is stored. For as long as a change still waits, it is not compared: the start goes on and says that the file waits for the next start.
- **A revision that the node file makes at a start** waits for no confirmation and may hold everything at once (AIO-1029): whoever edits that file is at the box.

**A head that has a finding already** (design lead, 2026-12-23, AIO-1112). Until v0.7 any finding on the whole site refuses a publish. From then on the head can have one, after a reverse change that was stored with it, and one single draft would have to repair them all. So a publish goes through when each of its findings is an old one. The reverse change puts back rows of the class reachability alone, so the rule goes no further than they do:

- **A finding is old** only when the head has it too, it is on a row of a record that carries how people reach the node and, where that record holds other fields too, as the network row and a provider do, it names a field of the class reachability, and the draft leaves that row as it is. When the draft changes the row, the finding is old only if it names a field and the draft leaves the value of that field as it is. So a row with two wrong fields can be repaired one after the other, and nobody replaces one wrong value with another. A finding that rests on more than one field names none. A rule that cannot be checked because of such a row is a finding on the row it was to check, so nothing new that depends on it goes through unchecked.
- **Any finding on a grant, a role, an owner, a point or a budget refuses the publish as before,** whether or not the head has it: a role that is given more rights would otherwise hide behind the finding that its grant has already.
- **Two findings are the same** when their full names are: the code, the record, the key, the field and what the text names. They are counted, so two at one place are two.
- **The plan shows the old findings apart from the new ones,** and its token names a digest of them. When the old findings differ at the publish, fewer of them too, it is refused and planned again: an update can add a rule between the two, and nobody would have seen what it finds.

The comparison uses all of the findings, not only those that a list shows, and costs one more check, of the head, only when there is a finding.

**A start and the facts of the model** (design lead, 2026-12-27, AIO-729). A new build can have a rule that the facts on the head break. The node file states no fact, so nobody at the box could put that right in it. A start therefore names in the log each finding on a row of the `model` section that the head has too, by the full name above, and is not refused for it, whether or not it publishes a changed file. The publish of a person stays as strict as it is: the draft has to put these findings right.

Node settings on the box are outside this, since they need a restart. The command line edits that file through a check, keeps the previous copy beside it, and tells the person how to put it back.

### When apply fails part way

Prepare exists so that apply rarely fails. When a subsystem still cannot take a revision, it stays on the one before, less everything that the new one takes away from somebody: that counts at once, whether or not the rest can be taken. It reports the gap and raises an alarm (from v0.5; until then a line in the log at WARN and a value that can be read). Other subsystems proceed.

It is offered the head again with the next publish, at the next start, and when a person asks for it. The node does not try by itself in a loop. One table of the operating state, `model_applied`, has a row for each subsystem with the revision that it runs, since when, and the revision that it could not take with the reason. From v0.7 a row for the change that waits for its confirmation stands beside them (AIO-1112). That row names its revision and the one before it, and both are kept for as long as it waits. Until an undo is stored, the row of a subsystem names the head and says that the undo is on top. A kill between publish and apply is finished by the next start, because every subsystem is built from the head. Only a change that waits for its confirmation is undone instead, by AIO-1113 (design lead, 2026-12-23, AIO-733).

A subsystem that hangs keeps the head that it was given, and no limit holds a new head back because of that, since the others have to go on. Two heads share the sections that did not change between them. What the older heads take has a row of its own in [performance-budget.md](performance-budget.md).

**From v0.4 it stops nobody from publishing either** (design lead, 2026-12-23, AIO-1116). Prepare counts a subsystem that is still taking the revision before as one that has not answered, so without this rule one hanging service would block every publish of the site.

- For the first 60 s after its publish nothing changes: the next plan or publish waits for it inside the 5 s of prepare, and is refused with its name when it does not come back.
- From then on it has a gap for its silence (`no_answer`). It is not asked, not waited for and no refusal any more. The plan and the answer of the publish name it and say that it was not asked. When it answers in the end, it is given the newest head.
- **A subsystem that hangs in prepare is treated the same.** For it the 60 s run from the question that it has not answered, of a plan or of a publish. From then on the next plan or publish goes on without it and names it, and once a publish has done so, it has the same gap. Its late answer to the old question counts for nothing.
- **A subsystem that decides who may do what is the exception to the points above.** Each subsystem declares the records that it decides rights by. In the first 60 s a change of them waits for it like any other. From then on such a change is still refused, at once, until it answers, so nobody believes that something was taken away while the part that enforces it still runs the old revision. An act that only takes authority away goes past this as past any refusal, because every decision reads the list of these acts itself (AIO-1091), and so does the reverse change of the confirm window.
- A service that was given up and built anew takes the place of the old one: it is asked and is offered the head, as at a start. A late answer of the old one counts for nothing.

At a start each subsystem is offered the head first. One that cannot take it goes back to the revision that it ran before, and the gap is reported again. So that revision and its sections are kept for as long as a row names it. **A subsystem that decides who may do what never goes back:** an older revision of the grants, the allow list or the level table could give back what somebody has taken away. It stays without one and gives nobody anything:

- **Access without one:** the node refuses every request except recovery at the console, as when validation fails at a start (“Validation”). The control that runs and the release of its writes go on.
- **The allow list or the level table without one:** the claims from before are taken up, but none is made or renewed. A lease runs out, and then the point does what the site has set for a loss of its source: release, hold or safe value. The ledger keeps that setting with each claim for this case ([command-authority.md](command-authority.md), “Behaviour on loss, set per point”). A claim without an end stays until somebody releases it, and releases go through. So nothing new is commanded that nobody could check, and the start itself moves no equipment.

For as long as the head is a revision that the node file made, a start is refused instead when a subsystem cannot take it, the first start and every later one (AIO-1029).

The node does not roll the revision back on its own. A person fixes the cause or publishes the reverse draft. This matches the earlier decisions that rolling back control is a person’s act.

### Rollback

Rolling back is publishing a draft that reverses one or more revisions (more than one draft where reachability is a part of them), and it goes through the same seven steps. It restores configuration. It does not restore operating state, and it does not bypass a gate: a deployment that returns to an earlier program revision is promoted again by a person.

The node works the draft out for the person who asks (design lead, 2026-12-23, AIO-734):

- **What it reverses** is one revision or several in a row, which need not end at the head. The revision before the first is compared with the last, so a row that was changed twice, or added and removed again, comes out right. The first revision of a site can be rolled back too.
- **A rollback gives nobody authority back** (design lead, 2026-12-23, AIO-1091). A row or a field whose absence only takes authority away, such as a grant, a group row, an identity provider, a point on the allow list, its opening to agents or a remote flag, is left out when the rollback would put it back, whatever had taken it out. So are an agent run that ended, and the end date of one that a person took over, made live or promoted ([agent-tools.md](agent-tools.md), “Shadow runs of its own drafts”; AIO-157). Where only the field is concerned, the rest of the row is rolled back without it. The rollback names each of them. Whoever wants a provider, a point or a flag back adds it to the draft by an edit, with the right and the checks that this needs. A grant or a group row is given anew, with a new id. A limit or a level that a rollback widens again, and the end, the place or the role of a grant that is there, are ordinary changes of the class authority, and the plan shows them.
- **A row that was changed since stays as it is.** Where the head no longer has a row as the last of these revisions left it, changed or gone, the rollback leaves it out and names it, with the revision that changed it last. Otherwise it would undo a later change with nobody told, which no other draft can do either. Whoever wants that row back as well rolls back up to that revision, or edits it. When a row that was left out makes the rest invalid, the plan has the finding, and nothing else is added or dropped for it.
- **It opens a draft of the person who asked and does not publish it.** When nothing is left to reverse, it opens none and says so.
- **The journal says that it was a rollback.** The entry that opens the draft (`model.draft.opened`) has the first and the last revision that it reverses; an ordinary draft has no such field. The entry of the publish names the draft, so a reader finds from there why many rows changed at once. It says how the draft began: the person may have edited it since.
- **A draft that is still being filled cannot be published.** A large rollback takes many calls, and a crash between two of them leaves a part of it. So the draft is opened with a mark that says what fills it and how many changes that takes, and the last call takes the mark away. While the mark stands, the plan has a finding that says how much is missing, no other call adds to the draft, and it can be discarded. When a call is refused or fails, whoever fills the draft discards it. Nobody goes on with such a draft after a crash. `kelva site apply` uses the same mark (AIO-468). Working a rollback out takes the one place of plans and publishes, and stays inside its 250 MB.

### Who may publish

Publishing is a right separate from editing a draft, as the site model note sets out. Decided 2026-12-19 (owner question 3): an agent that holds the Publish right may publish a draft on its own only when every change in it is of the label or additive class. A draft that holds any read behaviour, binding basis, control, authority or reachability change is published by a person; the agent opens it, fills it, runs the plan and asks. There are two exceptions. The node file is one, whose revisions the node publishes at a start (“The node settings file is kept small”). The other is a shadow run of a rule or routine that the agent wrote, under a grant (owner, 2026-12-24, AIO-157; [agent-tools.md](agent-tools.md), “Shadow runs of its own drafts”). The class is worked out by the publish step from the rows touched, so an agent cannot pick it. The earlier decisions stand: only people accept a class or a site type or set an own word for a class, and only people promote a deployment. The agent acts at autonomy level 4, and only on a draft in which it wrote every change (design lead, 2026-12-21, [agent-tools.md](agent-tools.md), “Publishing”).

Limits on an agent’s publish, accepted with the note: the agent stays inside its sponsor’s rights and scope, and a standalone agent (AIO-18), which has no sponsor, stays inside its own grants and still publishes only label and additive changes, and shadow runs of its own drafts; the agent stop switch blocks it; the revision records the agent and its sponsor; and a site may switch agent publishing off, which also keeps an agent from starting a shadow run. An additive publish can start field traffic, since enabling a point is additive; the network’s read budget bounds it, and a site that does not want it switches agent publishing off. The owner confirmed on 2026-12-21 that additive is whole for an agent with the right: it may add a device and enable a point (AIO-894; [agent-tools.md](agent-tools.md), “Publishing”).

A site may also require that the publisher is not the draft’s author, for chosen sections. The setting is off by default, because many sites have one engineer.

## The backup bundle and restore

One encrypted file holds everything needed to bring a site back on a clean box, and the building owner holds the key that opens it. No vendor, and no integrator who has left the project, is needed to recover a site.

### What a bundle holds

| Part | Configuration bundle | Full bundle |
| --- | --- | --- |
| Manifest: format name, site id, node version, pin set, revision number and digests, creation time, a SHA-256 per part, the audit chain head | Yes | Yes |
| Site configuration: the head revision as the records of each section, from which the parts and the section digests are worked out again, and the change lists of earlier revisions | Yes | Yes |
| Operated fields and their value history | Yes | Yes |
| Secrets | Yes | Yes |
| The private site-link key ([site-link.md](site-link.md), “Restoring a box”) | No | No |
| The ledger: claims, grants in use, stop switch state, the override register | Yes | Yes |
| The audit trail | Yes | Yes |
| Alarm and case state, discovery records, qualification records, closed months of the site summary | Yes | Yes |
| Issued findings reports ([fault-detection.md](fault-detection.md)) | Rows and digests | Yes |
| Attached files: photos, documents, controller files ([file-store.md](file-store.md), “Backup and handover”) | The rows, with each digest | Yes; a scheduled one carries the files added since the last whole one and names it |
| Floor plan images | Yes | Yes |
| The history manifest, with the record of the copies at the archive target ([histories.md](histories.md)) | Yes | Yes |
| History samples that the box holds | No | Yes |
| Node settings file | Reference copy | Reference copy |
| Engine snapshots | No | No |

Engine snapshots are left out on purpose. They are bound to one engine version and go stale in minutes, and the runtime host already starts an instance fresh when its snapshot is too old.

The configuration bundle is small enough to take before every publish of the authority or control class and before every update. The full bundle is scheduled, and its size is set by history.

### Form

A bundle is one archive, encrypted as a whole with the age format to one or more recipients, every one of them age's hybrid post-quantum recipient (ML-KEM-768 with X25519; amended 2026-12-20, [certificates-and-keys.md](certificates-and-keys.md)). The candidate implementation is the `age` crate (0.13.0, checked on crates.io, not yet tried), taken with `default-features = false` so its `legacy` feature, on by default, stays off and no classical recipient can be written. A short plain header in front names the format, the site id, the node version, the creation time, the layout number and the SHA-256 of the encrypted part. Inside, the manifest is first, so `kelva bundle verify` with the key can check every part and report what the bundle is without restoring it.

The store is copied through SQLite’s own online backup, so a bundle is a consistent point in time and taking one does not stop the node. The store is the node store: one SQLite file holding every crate’s configured and operated tables, the claim ledger and the journal. kelva-node opens it and hands each crate a writer. History samples keep their own hot store and sealed files (AIO-55).

Rules of the node store, from the review of the claim ledger (2026-12-20). All but the last are built in v0.1 under AIO-71:

- **One store per file and process.** Whoever starts the node opens it once and gives each crate a writer. A crate changes its own tables only through that writer.
- **A change has three outcomes:** stored, not stored, and not known. Not known means the commit failed, or a file of the store was gone after it. Nothing is sent to equipment on a change whose outcome is not known, and whoever tries again first checks, inside a new change, whether the old one is there.
- **A start is refused** when the file is a database of another program (SQLite's application id in the header says that a file is a Kelva node store; it is the same in every store, so it does not tell one node's file from another's), when its log may not be written, when a file was replaced while it was being opened, when another process still holds a deleted log of it open, or when a restore has not finished its moves (“The last step of a restore on a stopped node”). So every process lets go of the old files before a restored node starts.
- **A backup copies the database, never its SQL text.** A copy made as SQL text loses the application id and is refused at start. The online backup above keeps it.
- **A start counter** of the node is kept in the store and stamped on journal entries, so a reader can tell the first entry of each start. Still to build (AIO-457).

### Who can open a bundle

At first setup the node makes a **site recovery key** and shows it once, as a printable recovery sheet. The node keeps only the public half. Every bundle is encrypted to it.

| Question | Answer |
| --- | --- |
| Who holds the recovery sheet | The building owner. Recommended as the default, and it is owner question 5 |
| Can the integrator open bundles | Only if added as a further recipient. The list of recipients is site configuration, so it is visible and audited |
| Can the node open its own old bundles | No. It holds no private half. A restore asks for the key |
| What if the sheet is lost while the node runs | An administrator makes a new key. Later bundles use it. Earlier bundles stay sealed to the old key |
| What if the sheet and the node are both lost | The bundles cannot be opened. The setup page says this plainly, and the health page shows when the sheet was last confirmed to exist |

This is the opposite of a passphrase known only to whoever commissioned the site.

### Losing the way in

A site can lose every administrator: people leave, and an identity provider can be misconfigured. Recovery needs presence at the box.

`kelva-node recover`, run with operating system rights on the box, prints a single-use code that is valid for 60 minutes. With it a person at the local page creates one new administrator and says whether they are the site's own or an outside party. The act is in the audit trail, raises an alarm, and from v0.9 is a security notice that also goes to every Administrator ([notifications-escalation.md](notifications-escalation.md), “Security notices”). It changes no claim and trips no stop switch: the building keeps running.

The same code has a second use that makes no account and gives no role. An owner administrator who is signed in types it, with a fresh sign-in, to be vouched for (“Outside parties and handover”). A third use is for the only administrator of a node that went back to an older store and could not compare the two: with a code they pass their own line in the list of live access ([node-updater.md](node-updater.md), “Ended access stays ended”). The code is spent either way, and each act has the same audit record, alarm and notice.

There is no hidden account, no default password and no vendor back door. Whoever controls the box controls the node, which is already true of any system without sealed hardware.

### Restore

A restore is treated as the hardest kind of restart. The risk is two nodes commanding one building, or a node resuming writes against a building that moved on while it was away.

1. Install the node on a clean box and choose “restore” at the setup page or with `kelva-node restore <bundle>`.
2. Give the recovery key. The node verifies every digest before it writes anything.
3. Preflight, the same one an update runs: the bundle’s node version is this one or an earlier one this build can convert; the store converts on a copy; deployed revisions requalify on this engine.
4. Choose the kind of restore (table below).
5. The node updater stops the node for a restore (a planned shutdown that releases its claims, since the restored ledger replaces them), keeps the displaced store, and has a `kelva` step move the prepared store into place. A restore opens a 15-minute window like an update: a failure in it returns to the displaced store ([`node-updater.md`](node-updater.md), decided 2026-12-20). The node starts with the all-automation stop switch tripped and driver writes off, whatever the bundle says, and with Stop agents tripped where it was tripped in the bundle or in the displaced store. Standing remote access for outside parties is off and no outside grant carries the remote flag, whatever the bundle says ([remote-administration.md](remote-administration.md)). The remote access switch is closed on a clean box, and otherwise stays as the displaced store had it. Reads start.
6. The boot sweep of the command authority note compares every claim in the ledger with the devices and lists orphans. Deployments start fresh, since snapshots are not restored.
7. An administrator reviews the sweep and resets the stop switch, with a fresh sign-in.

**A restore never opens remote access that was closed.** The remote access switch is box state that no bundle carries. Every store made from a bundle is made with the switch closed. Where the bundle is of the site the box already has, the state of the displaced store is written into the restored one before it is moved into place, and the return to the displaced store within the window takes over the state in the same way. A **clean box** is one whose store has no site, or another site than the bundle; the store a node opens for its own setup has no site. A copy counts as one everywhere. There the switch stays closed until somebody at the console opens it, as the stop switch stays tripped until somebody resets it ([remote-administration.md](remote-administration.md), “Site settings”; design lead, 2026-12-22, AIO-915).

**A restore never gives back access that was ended.** Where the node replaces a store it already has, it carries two things over from the displaced one: that the site is owner-held, and what has been ended since the bundle, whoever ended it (design lead, 2026-12-22, AIO-1065): people, agents, applications, services, tokens, windows, grants, remote flags, group rows, group roles, points on the allow list and points that were closed to agents. Access on that list stays ended after the restore, whoever runs it and whatever the bundle says. A return and a rollback of an update do the same. What is on the list, and what happens when the displaced store cannot be read (remote access is closed and everything live is listed), is in [node-updater.md](node-updater.md), “Ended access stays ended”. On a clean box there is no newer store to read, so the review in step 7 also lists every live person, grant, token and window that the bundle brought back, those of outside parties first, for the owner to end. Otherwise the access of somebody who left after the bundle was made would come back with nobody told. One restore over an existing store does not carry the ends over: the move from v0.5.2 to v0.12 with a bundle that is older than the old store. The same list and an alarm stand in for it there (“When store conversions begin”).

**Nor does it hide who changed what.** The same step compares who holds the access roles, the marks, the mail relay, the security contact and the trust entries in the two stores, tells the people concerned in both, and carries over security notices that had not gone out ([notifications-escalation.md](notifications-escalation.md), “Security notices”; AIO-971, v0.9).

**Nor does it bring back a file a person removed.** The same step carries over which attachments were removed, so their rows stay removed and their bytes are not written ([file-store.md](file-store.md), “Backup and handover”). On a clean box the restore screen says that files removed after the bundle was made are back.

| Kind | For | Site id | Node id | Networks | Writes |
| --- | --- | --- | --- | --- | --- |
| Replace | The original box is gone | Kept | New | Enabled | Off until an administrator resets the stop |
| Copy | A bench, a test, a training box | New | New | Disabled, and the node’s own BACnet instance cleared | Off; each network is enabled by hand |

Neither kind opens a listener. Listeners, ports and interface roles are in the node settings file, which the bundle holds only as a reference copy, so a restored box listens where its own file says (AIO-896).

A copy gets a new site id so that two sites never share one, and so its history and audit trail can never be mistaken for the original’s. Its archive target is off until an Administrator sets it up again. What a restore does with history files that the bundle did not bring is in [histories.md](histories.md), “Copies at the archive target”. Step 5 is owner question 6.

A bundle written by a newer node is refused with a typed error. The first release’s exit criteria already ask for one backup restored to a clean box. Between such tests the node re-checks each stored bundle against the digest in its header, so a damaged file is found before it is needed.

**The restore of v0.5.2 is a smaller one** (design lead, 2026-12-24, AIO-1159). There is no updater, no return window and no stop switch yet, and nothing writes to equipment. So of the steps above it has these:

1. `kelva-node restore <bundle>` runs with the node stopped, on a box whose store has no site. It never replaces a site, so there is no displaced store to keep or to return to. A box whose store is damaged still has one: the person moves `store/` and `history/` out of the way first, each directory as a whole, by the steps of the guide (AIO-1161), and deletes nothing before the restore is through. It is a “replace” in the table above; a copy with a new site id comes at v0.12.
2. It asks for the recovery key and checks the head and every digest before it writes. It takes a bundle of its own version or of an earlier patch of it, which have one layout. A bundle of a newer version is refused, and so is one of any other layout, with both versions named.
3. It builds the node store, the history and the keys beside their places, with all that points 4 and 5 write into them, and moves them there in the last step (below). A restore that fails or loses its power before that leaves a box without a site, and the next one removes what was half built and begins again.
4. The journal gets its new id and the record that names the bundle, and the next start says that nobody knows how the run before it ended.
5. **Access that somebody ended after the bundle was made is back,** because there is no newer store to read. The restore ends every session and voids every open invite code. It prints every live person, grant and token that the bundle brought, those of outside parties first, and says from what time the bundle is. The node then has a High node alarm until an Administrator, on an owner-held site an owner administrator, has gone through that list at the box with `kelva` and ended what should not be there. The guide tells whoever restores to do that before the box goes back on the network.

**The last step of a restore on a stopped node** is the same here and in the move to v0.12 (design lead, 2026-12-24, AIO-1159, AIO-1167). It is several moves, and the power can fail between any two:

- **Whole directories move:** `store/`, `history/` and `keys/` of `/var/lib/kelva/`. So no database parts from its `-wal`, the history's neither. After an unclean stop the last changes are in that file only. Left behind they are missing, and beside a new store of the same name SQLite takes them for its own: tried with SQLite 3.55.0, the new store then showed the rows of the old one, and the integrity check found nothing wrong.
- **What is in those places goes aside first,** and nothing deletes it but a person. In the move to v0.12 that is the site of v0.5.2, which goes to `layout-1/`. On a box without a site it is what a node made that was started and never set up, or a history that was left there. That goes to a new directory `before-restore-<number>/`, which the restore names.
- **The record.** The restore builds in `/var/lib/kelva/restore/built/`. When all of that is safely on the disk, it writes the list of moves to `restore/record.json`, whole or not at all: to a second file first, which then takes the name. It makes the directories for what goes aside only after that, so a `layout-1/` with no record is always from an earlier move. `restore/` belongs to root, so a node that was taken over cannot write a record. The restore is root for the moves and the record only, and works on the data as `kelva`.
- **Each move is a rename,** made in the order of the list and safely on the disk before the next. A box on which the directories are not on one file system is refused before anything is written. What went aside is known to have moved when it is at its new place, and what was built when it is gone from `built/`. Only the restore writes to those two, so a call that goes on after a power cut skips the moves that were made. It never goes by whether `store/` is there, because the start of the box may make an empty one. An empty directory in the way is replaced. One with files in it stops the restore, which names it.
- **A restore looks for the record before anything else.** While it is there, the restore only finishes those moves, whatever bundle is named, and none of its other checks apply: not the one for a site, not the one for `layout-1/`, and it asks for no key. It removes the record last, and says which bundle is in place now and that it did not load the one of this call.
- **While the record is there, nothing else opens the store.** The node does not start, `kelva-node --check` reports it, and the updater and every other `kelva-node` command that needs the store refuse. All of them name the restore. So the node never begins as a new, empty one.
- **Only a build of the same layout finishes a record.** Another one refuses and names the version that wrote it. Whoever wants to go back to v0.5.2 in the middle finishes the moves first.

### A store that starts in another box

A restore knows that the box is new. A disk that was moved, a folder that was copied by hand and a cloned virtual machine do not go through a restore: the node starts as after a reboot, takes the claims in the store for its own, and releases each one that has run out or whose end no trusted clock can tell. If the first node still runs, those are its values. The BACnet instance check does not stop this: the first node may not answer at that moment, and the copy may have been given another number (build lead, 2026-12-26).

So from v0.6, where the node first commands real equipment, the store remembers the box it belongs to, and a start compares (design lead, 2026-12-26, AIO-1275).

**What marks a box.** Two things, both read anew at each start:

- **The machine's number:** the product UUID that the firmware of a PC or a hypervisor gives, or the serial number in the device tree of an Arm board. Only root can read the product UUID, and the node does not run as root. So a small step of the service unit reads it as root before each start and leaves it where the node can read it and not change it ([node-lifecycle-security.md](node-lifecycle-security.md), “File layout”). The step checks nothing and refuses nothing. When it fails, the start goes on, the number counts as not read, and a health condition says so.
- **The addresses of its network adapters:** each adapter that belongs to a device and says that its address is the one it was made with. Bridges, tunnels, adapters in a bond and addresses made up at random do not count.

The id that the operating system gives itself (`/etc/machine-id`) is no mark. It lies on the disk and goes along with every copy, and a system that is installed anew on the same box gets another. The names of the adapters are none either. The store holds the marks as digests with a salt of its own. No bundle, export or log holds them.

**It is another box when either mark says so:**

1. both machine numbers are known and differ; or
2. there are adapter addresses on both sides and not one of the old ones is still there.

An adapter can be late after a boot. So the start looks again for up to 10 seconds before it says “another box” by rule 2, and also when the store knows addresses and the box shows none. An adapter that comes later still is compared before a link opens over it or an end is decided.

Otherwise it is the same box. The store takes today's marks when the node has run in its own box for 10 minutes. While a node waits, only the confirmation changes the marks, so a waiting copy waits again after every restart. A mark that cannot be read decides nothing, and the store keeps the one it has. When neither can be read, the node goes on as in the same box and has a health condition that says so: a building must not stop after a power cut because a file could not be read.

| What happened | Machine number | Adapter addresses | The marks say |
| --- | --- | --- | --- |
| A restart, a power cut, an update of the operating system | Same | Same | Same box |
| The operating system installed anew, with the node's folder kept or put back | Same | Same | Same box. With an older copy of the folder, an older store |
| The disk, or a copy of the folder, in another box | Differs | All differ | Another box |
| The same between two boxes whose maker gave every board one number | Same | All differ | Another box |
| A new mainboard | Differs | Mostly all differ | Another box |
| A network adapter added, or one of several replaced | Same | One is left | Same box |
| The only network adapter replaced | Same | All differ | Another box |
| A virtual machine moved to another host | Kept | Kept, if the address is a fixed one | Same box |
| A virtual machine put back to a snapshot in its own place | Same | Same | Same box, with an older store |
| A virtual machine that was cloned | New with some hypervisors | New with others | Another box |
| A copy of a virtual machine that keeps both, such as a replica at a second host | Same | Same | Same box: **not noticed** |
| The disk and an old adapter together, in a box with the same maker's number | Same | One is left | Same box: **not noticed** |

One hypervisor gives a clone a new machine number. For another a user reports that a copy kept the number and got a new address (Sources). That is why either mark is enough. The guide asks for a fixed adapter address on a virtual machine: a hypervisor that makes up the address may give a new one on another host, and the node would then wait after a harmless move.

**What a node does while it waits.** It reads, records and shows the building, and it commands nothing until a person confirms (owner, 2026-12-26, AIO-1275). Whoever moves a disk stands at the new box and can confirm on the same visit. A restart in the same box waits in one case only: another node of the same site already answers (“A second node of the site”, below; owner, 2026-12-26). In detail:

- No claim is written, ended or released, and no end is decided, whatever the clock says. That also holds for a stop signal, a start that is refused, the sweep of a restricted start, a stop switch and the end of a grant: the claims in the store may be those of a node that runs.
- A claim that runs out meanwhile stays in its slot. The alarm and the console list the claims whose end has passed. After the confirmation all are judged as after a reboot, and a value is released only where the slot still holds it.
- Automation does not start. A person's command is refused with a reason that names the cause.
- The workspace, the console and the health report say why the node waits, since when, and what to do. There is a High node alarm.
- It is silent on BACnet: it serves no Device object and answers no Who-Is, and neither does a restored node before its stop is reset. Otherwise the first node would find the waiting copy at its own next restart and wait as well, and nobody would run the building.
- The window of an update stands still ([node-updater.md](node-updater.md), “The health window”).

**One act ends the wait.** An administrator confirms, at the console or in the workspace, that no other node runs the site and that the first box stays off. It works at the console when the API cannot open, because a moved disk can meet other adapter names and then has no listener. The act follows the rules for resetting a stop switch, the fresh sign-in and the rule for remote sessions included, and is in the audit trail.

- **It asks the network anew and shows who answers:** address, maker, model and since when. The last two names are the device's own text. While somebody answers, the act takes a second statement with a reason for each of them. If another device has answered since, it is shown once more, and then the statement counts, whoever answers. Anybody on a BACnet network can give such an answer, so it never binds an administrator.
- **After a move** the node gets a new `nd_` id, the journal a new id, and the store the marks of this box. A store that was copied a month ago is not the current one: access that has ended since is live again in it, and a stop that was tripped since is not known. So the confirmation says when this store last ran, and lists every live person, grant and token, as after a restore on a clean box. There is no second review of the claims.
- **After a wait in the own box** the ids and the marks stay as they are.
- **In one change of the store:** a move first empties the list of devices that were set aside. Then the devices of this act go in, and the node goes on. A wait in the own box empties nothing.
- A confirmation while the first node does run releases slots that still hold the values of the store, and they can be live values of the first node. The act says so.

Whoever meant to make a copy for a bench does not confirm; a copy with a site id of its own comes with the restore of v0.12.

A restore writes the marks of its own box and gives the new `nd_` id itself, so nobody confirms a move after it. The reset of its stop asks the network first and shows who answers, as the confirmation does: the first box may have come back meanwhile. A store without marks, from a build before v0.6, takes those of the box it starts in, since no such build has written to real equipment. For the same reason v0.5.2 records nothing.

**A second node of the site** is found on the network. That covers a copy that keeps both marks, and a first box that comes back after its site moved to another one. From v0.6 the node's Device object names its site and gives a number that is drawn at each start.

- **Who counts.** A device with a node's own maker id that names the site of the node, whatever its number, because the replacement of a first box can have been given another one; and one with that maker id that answers for the node's own number and whose site cannot be read. An answer with the node's own drawn number is its own, come back through a router or a BBMD: it causes no wait, no alarm and no entry. Any other device with the number stops the serving only, never the reading or the commands.
- **What a start asks.** It asks for its own instance number and for every number that this store has had, so a copy that was given a new number still finds the first node. A device of another kind that has one of the earlier numbers means nothing. It asks and listens for 5 seconds, then announces itself, answers from then on, asks again and listens for 5 seconds more. Each question goes out twice, one second apart. If a device that counts is heard at any time in these 10 seconds, the whole node waits and falls silent.
- **A question for an earlier number is answered too.** A node that is not silent and hears a question for a number that its own store once had announces itself, with the number it has now, once a second at most. So a first box that comes back and asks for its old number finds the replacement, also when that one was given another.
- **When the 10 seconds begin:** when the network is up, the node is registered with its BBMD where it needs one, and a device on that network has answered. Before that there is nobody to command. When they have passed and nobody who counts was heard, the network can open. The node writes to a network and ends a claim there only once it is open, and it stays open for as long as the node runs. A network task that starts again then, or a link that comes back, asks too and stops nothing.
- **The first network opens** when each has passed its 10 seconds, or 30 seconds after the start. The questions run on all networks at the same time, so a network where nothing answers costs 30 seconds once. A network without BACnet has nobody to ask and opens with the first. `READY=1` waits for none of this. The sweep of a restricted start, and of one that is refused, has the same limit: it then lists the claims on networks that are not open as not released, and goes on.
- **Until a network is open** a stop releases nothing there, and a person's release is kept and sent afterwards. The start-up grace of the claims on a network begins when it opens; otherwise it could end before, and the claim would be released and written again at once.
- **A network that comes up late.** When the first network is open already, someone who counts and is heard in these 10 seconds holds only the late one: nothing is written, ended or released there, not even by a stop, and the node is silent there, until an administrator confirms. The other networks go on, because a node that runs is never stopped by an answer. There is a High node alarm, and the store keeps the hold. The confirmation is the same act: it asks there anew first, and then opens the network.
- **A start with a held network** asks there too, but does not announce itself there. If someone who counts answers on any network before the first one opens, the whole node waits. If nobody answers, only the held network stays held, and the others open: after a power cut from which one box comes back, the building does not wait for a person because of an answer of the day before. The alarm for a held network says that at the next start the whole node waits if the other node answers again.
- **Two that start at once.** The later one hears the first one announce itself, and falls silent. Two that announce at the same moment hear each other: both wait, and a person confirms one.
- **A wait that an answer caused is kept in the store.** Only the confirmation ends it. Otherwise a waiting copy that boots first after a power cut would command with nobody's word.
- **A node that runs asks again,** every 30 seconds in the first 10 minutes and every 10 minutes after that. When a device that counts answers, there is a High node alarm, and the node goes on: neither can tell which one is right, and what runs is never stopped by an answer.

**A device can be set aside,** by an administrator only: in the confirmation, or at the alarm while the node runs, so that a foreign device never holds up a restart. The node never does it by itself, because in the cases that matter the one that answers is the old box or the copy.

- The entry holds the network, the address, the maker and the model, and all must match. For a device that gives a drawn number it holds for that number only, so a real second node counts anew after its next start.
- Every answer is judged alone, so one that was set aside or forged never hides another. The node keeps at most 16. More than 16 make a start wait.
- An entry goes when a node that runs, with that network up, has asked for 7 days on the boot clock without an answer from the device. Time off and time spent waiting do not count.
- The High alarm stays while a device that names the site answers, set aside or not. If it was set aside by mistake, nothing else still says that two nodes command.
- No bundle holds the list.

**What stays open.** In these cases two nodes can command side by side until a person acts on the alarm, and without BACnet there is no alarm:

- a full copy that starts while the first node is off, cut off, or silent because another kind of device has its number;
- two that start when the network between them comes up only after both have asked, or when it loses four packets at the wrong moments;
- a first box that comes back while its confirmed replacement is off or cut off, or has another number and its site cannot be read during that start;
- two nodes on two networks, when one of the networks comes up more than 30 seconds after a start: each can command the network that the other one holds, until both have started again;
- a virtual machine that is resumed with its memory: it never starts, so it compares nothing;
- a full copy at a site without BACnet, which has only the marks;
- a flood of questions that keeps the first node from answering.

A device on the field network can also make a node wait at its start, or hold a network that comes up late. It never stops what runs, and an administrator can always end the wait. The guide says to take the old box out of service for good before the move is confirmed, never to start a replica while the first machine may run, and not to use snapshots as a backup of the node.

### Where bundles go

To a directory on the box, and by download through the API with the backup right. When the site sets an archive target, scheduled bundles are also copied there, under the same scoped push exception and exposure row as sealed history files ([histories.md](histories.md), AIO-135; decided by the owner on 2026-12-21, AIO-827). There is no other way out: no second push target, and the node copies bundles nowhere else.

**The backup schedule** is a box setting of the Platform group: every day, every second day or once a week, at a start time in the site time zone. The default is every day at 01:00, an hour before the default update window. More often is the safer direction; the start time has none. It cannot be turned off, and a week is the longest because the node alarms when no bundle was made in 7 days.

**Bundle retention** is two box settings beside it: at most a number of bundles (default 14, 2 to 400) and at most a size on disk (default 10 GiB, 1 GiB to 1 TiB), whichever comes first. Higher is the safer direction of both, since a lower cap removes bundles. `bundles/index.json` records each bundle's digest and when its archive copy was verified. When a cap is reached, the node removes first the oldest bundle that no other builds on and whose archive copy is verified; if none is, it removes the oldest unverified one that no other builds on, never the newest, and raises a Medium node alarm "bundle removed before its archive copy". A scheduled bundle is not written while the data disk is below the node's free-space floor, which raises its own node alarm. A whole bundle that later ones build on for their attached files therefore goes with the last of them, and the newest bundle always keeps the one it needs ([file-store.md](file-store.md)). Where those two alone pass the size cap, the node keeps both and raises a Medium node alarm that names the size. With no archive target the caps alone apply. Hosted off-site retention falls under the commercial line already drawn for history.

## People, agents and services

Everything that acts on the node is a principal with its own id, and every act is stamped by the node from the authenticated session, never from what the request claims.

### Principals

| Principal | Id | How it proves itself | Notes |
| --- | --- | --- | --- |
| Person | `us_` | The company identity provider, or a local account | Linked to the provider by issuer and subject, never by email |
| Agent | `ag_` | A token issued to it | Has a sponsor, an expiry and an autonomy level. Never holds more than its sponsor holds now |
| Application | `ap_` | A token | An integration, a script, a tenant app. Occupants act through one: the application is the principal and passes the occupant as an attribute |
| Node service | `sv_` | Minted inside the node; has no credential an outside caller could present | One row for each in `base_service` ([data-and-service-patterns.md](data-and-service-patterns.md), “Who acts when nobody asked”). The node's own process, the event recorder, the scheduler and demand response are such services |

### Signing in

| Path | Use | Release |
| --- | --- | --- |
| OpenID Connect to the company identity provider | The normal path where one exists (story S30) | v0.17 Integrate, after the first release (owner, 2026-12-22) |
| Local account on the node | Sites with no provider, isolated control networks, and the provider being unreachable | v0.4 Serve |
| SAML | Organisations whose provider offers nothing else | Recommended later; see below |

When this note was written (2026-12-19), the feature map listed both OpenID Connect and SAML for the first release. The note recommended SAML for a later one, and the owner moved OpenID Connect to v0.17 on 2026-12-22. Most providers that speak SAML also speak OpenID Connect, a broker covers the rest, and the Rust SAML libraries are immature and bring a C XML signature library with them (`samael` 0.0.22). This is owner question 4.

Local accounts are a product requirement here, not a fallback. Building control networks are often cut off from the company network on purpose, and the node must be operable when the provider cannot be reached.

- No default password and no shared account.
- Passwords are stored as Argon2id hashes. A second factor by one-time code is available and can be required by role.
- Nobody sets or sees another person's password (“Invite codes” below).
- Failed attempts slow down and then lock for a time. A lockout never touches a session that is signed in, so it never blocks a release or a stop switch there. Failed attempts over the network and at the console count apart, and a lockout made over the network does not hold at the console: a stranger who guesses passwords cannot keep a person from the box itself (amended 2026-12-22, AIO-1055).
- Passkeys come at v0.11.2 (AIO-566; [remote-administration.md](remote-administration.md), “Stronger sign-in”). The browser standard ties them to a domain name, and many nodes are reached by address on a private network, so the password and the one-time code stay for good.

### One account, several proofs

Decided 2026-12-24 (owner; AIO-1238), for v0.4, so that passkeys and company sign-in are added later without a change to accounts or sessions. The details from here to “Signing the `kelva` tool in” are design-lead calls.

**Each proof is a row of its own** on the account, with its kind, a number inside the account that is never used again, when it was made and when it was last used:

| Kind | What the node keeps | Counts as | Release |
| --- | --- | --- | --- |
| Password | An Argon2id hash | First proof | v0.4 |
| One-time code | The shared secret, encrypted under the data key, and the last time step used | Second factor | v0.4 |
| Recovery code | One salted hash for each code | Second factor, once | v0.4 |
| Passkey | The public key, and the name it was made for | Both at once, and resistant to phishing | v0.11.2 |
| Link to a provider | Issuer and subject | First proof, and a second factor when the provider reports one | v0.17 |

A reader that meets a kind it does not know refuses that proof and keeps the account.

**The node says what is still needed.** Sign-in is one exchange of steps. After each proof the node answers with the steps it accepts next, or with a session. No page, tool or client holds a rule on which role needs what. An unfinished exchange lives in memory only, for at most 5 minutes, bound to the browser or tool that began it, and it counts as a request before sign-in. A name with no account gets the same steps in the same time as one that has an account.

**Password rules** (after NIST SP 800-63B-4):

- At least 15 characters where the password alone signs in, and at least 8 where the account must always give a second factor. A role change or a relaxed setting that takes the second factor away asks for a longer password at the next sign-in, before it gives a session. At most 128 characters; every character is allowed, spaces too.
- Refused when it is on a list of common passwords that comes with the build, or holds the account name or the site's name. The refusal says which.
- No rule on kinds of characters, no change on a schedule, no hints and no security questions. Pasting is never blocked.

### Invite codes

An Administrator makes an account, and the node shows a one-use code for it once. The Administrator gives it to the person directly. The person who types it sees the site, the account's name and who invited them, and then sets a password, enrols a one-time code where their role needs one, and sees their recovery codes (AIO-1245, v0.4).

- **The code** is 16 letters and digits without look-alikes, 80 random bits. The node keeps only its SHA-256 hash and finds the account by it, so nobody types a name. It lasts 72 hours (proposed), counted as the provider sign-in limit is below, so a clock set back adds nothing. A new code voids the one before, and disabling the person ends it. A wrong code counts for the lockout of the address, since it names no account.
- **All or nothing.** The proofs are stored in one transaction, and only that spends the code. Who stops halfway can start again with the same code; of two people at the same moment, one gets in.
- **A code ends with its maker.** When the Administrator who made it is disabled or loses Administer access, their open codes are void, those of a reset too. The node checks the maker again when a code is used, because a grant can also end by its date. The act lists them, so that another Administrator can make new ones. Every store that comes from somewhere else (a restore, a return, a rollback) has its open codes voided as well, so a code that was used or withdrawn never opens an account again.
- **A reset is the same act on an account that exists.** It ends the person's password, one-time code, recovery codes, passkeys and open sessions at once and gives a new code. Who may reset whom is under “Outside parties and handover”, and for an outside party whose grant carries the remote flag in [remote-administration.md](remote-administration.md), “Standing remote access for outside parties”. An account that waits for its code cannot sign in, so it does not count as an Administrator who can, and the check on the last one refuses a reset that would leave none.
- **From outside** a code is refused, unless whoever made it marked it for that. The mark needs what the remote flag on a grant of that person needs, and the person then enrols a second factor whatever their role, before they get a session. From v0.11.2 that is a passkey beside the one-time code where the role needs a proof that resists phishing and the node was reached by a name, so the person can also sign in on site and after a change of the name ([remote-administration.md](remote-administration.md), “Stronger sign-in”).
- The setup code of a new node and the code of `kelva-node recover` lead into the same steps.

### One-time codes on a box with a wrong clock

One-time codes follow the time of day, in steps of 30 seconds. The ordinary check takes the code of the present step, of the one before and of the one after. A box with no clock battery and no time source would refuse every Administrator after a power cut, and a box that runs on its battery alone drifts by 2 to 3.5 s a day and leaves that room within a few weeks (AIO-857).

- **When the node searches.** While the clock is not synchronised now, also where it is trusted because it was kept or has a battery ([units-locale-time.md](units-locale-time.md), “When the clock is trusted”), a person at the console or on the site network whose code does not fit is asked for the next one too. This comes only after the right password.
- **Where it looks.** For a place where both codes fit, one right after the other, forward from the later of two times: the last step this account used and the newest synchronised time that the store knows. It looks at most 400 days ahead (proposed). A trusted time that was not synchronised is no starting place, because a fast clock chip can be ahead of the phone. An old starting place only makes the search longer. When nothing fits, the node looks once more from the last step used alone, because a wrong time server can have left a synchronised time that lies in the future.
- **At enrolment** no earlier step exists. The page sends the browser's own time, and the search starts a day before it. That time is only a place to start: the secret is new and shown to the same person.
- **When it finds one,** it keeps the difference for this account until the clock is synchronised or set, or the node restarts. Until then the ordinary check counts with that difference. The node never sets the clock from it.
- The last step used only moves forward, and a code at or before it is refused, in this case too.
- **The first code that does not fit counts as the try, at once.** The second adds none, and a pair that fits clears the count like any sign-in. So nobody gets free guesses by starting over after the first code. Over 400 days a guessed pair fits about once in a million for each search, no more often than a guess in the ordinary check. A pair that somebody saw on the phone and that was not used stays good beside the password until the person's next sign-in. That is accepted, since it helps nobody from outside.
- One search runs at a time, on a thread of its own, so it holds up nothing else.
- From outside, only the ordinary check holds, with no difference kept. A recovery code works in every case, and the box is the last way back.

### Signing the `kelva` tool in

- **On the same computer** the tool opens the browser and waits on a loopback address (`127.0.0.1` or `[::1]`, a port of its own, with PKCE). The person approves on the node's page and the tool gets a session of theirs (RFC 8252). The node sends the answer to a loopback address and to no other.
- **With no browser on that computer,** the tool shows a short code, and the person types it on a node page in a browser elsewhere. RFC 10027 advises against this way where the first one works, because someone can be talked into approving a stranger's code. So the tool uses it only when asked to or when it finds no browser.
- **The typed code** is 8 letters and digits of the same kind as an invite code, 40 random bits, good for 10 minutes and one use. Only a person who is signed in can type one, and a wrong one counts for the lockouts of that person and of their address.
- The page shows the address that asked, the tool's name and the time, and says to refuse what one did not start. An approval never comes from following a link alone, and the node refuses one that comes by another road than the request (console, site network or remote).
- **What the session holds.** Approving needs a fresh sign-in, and from outside a fresh second factor. The tool's session takes those proofs with their own times, never the time of the approval. A session let in by a typed code never counts as resistant to phishing, whatever proof the person gave in the browser. So where a remote role needs such a proof, the tool gets in from outside over a loopback address only.
- **On the box** `kelva login` uses the HTTPS listener, so its road is the site network. The console socket has a sign-in of its own and no code ([api-agent-interface.md](api-agent-interface.md), “The console socket”).

### Roles from a provider group

Decided 2026-12-21 (owner; AIO-469, built by AIO-953 at v0.17). A site may let its identity provider's groups give roles, so that an IT team manages access where it manages everything else. It is off until an Administrator adds a row, and roles given by hand work as before beside it.

- **A row** names a provider, one of its two claims (below), the id as the provider sends it, a node role and a scope. It is part of the `access` section: an authority change with a fresh sign-in, and nobody adds a row that gives more than they hold. A label a person types beside the id is for reading only. A row for an outside party's provider carries an end date like any outside grant. A row sets no outside-party mark and no company: an account takes the mark of its provider when it is made, and its company follows [alarm-handling.md](alarm-handling.md), “Companies”.
- **Never a right the Administrator alone holds** (owner, 2026-12-21). A row may name a role only if that role holds none of the rights the register gives to the Administrator alone ([settings-and-rights.md](settings-and-rights.md), “Rights a group never gives”): Administer access, Administer node, Manage certificates, Manage secrets, Restore and update, and the others marked the same way. Those come only through a grant to a named principal, never through a group. Rows and roles are checked together at every publish and import of the `access` section, so neither a new row nor an edit to a role a row already names gets past (`access_not_by_group`).
- **Never remote by itself.** A row carries no remote flag, because the flag is given to one named person. Someone whose role comes from a group works remotely only with a grant of their own that carries the flag, with that grant's rights, or, as an outside party, in an access window ([remote-administration.md](remote-administration.md)).
- **The owner's groups are the owner's.** On an owner-held site, only an owner administrator adds, changes or removes a row for a provider marked as the site's own, since such a row makes accounts in the owner's name (“Outside parties and handover”). A row that an outside party set on that provider earlier stands on the list there until it is confirmed.
- **What is read.** Each provider names at most one groups claim and one roles claim, for example `groups` and `roles`; neither is set by default. The node reads them from the ID token it has just validated, compares ids byte for byte within that provider, and never matches a label or a display name. It asks the provider's directory for nothing.
- **Bounds, before anything is matched.** An ID token over 64 KiB is refused before it is parsed. A claim holds at most 256 ids of at most 256 bytes each, all text, with no character outside the field-text class of `kelva-base` (no control characters, bidirectional marks or zero-width characters). These are fixed floors, not settings (figures proposed). A claim over a bound, of another shape, or sent as a distributed or aggregated claim, which is how a provider says that there were too many to list, counts as too many: that sign-in gives no group role at all, never part of the list.
- **What is kept.** Only which rows matched, and when. The audit record names those rows. Where nothing matched or there were too many, the record and the sign-in page say which of the two it was; neither shows an id that was sent or one that was expected, since that would show the site's mapping.
- **How long it lasts.** The rows a sign-in matches replace those the last one matched. They count until the next provider sign-in that no longer matches them, and at the longest until the provider sign-in limit below. Removing or narrowing a row, or its end date, takes effect on the next request of everyone it reaches, open sessions included. A row added later reaches a person at their next sign-in through the provider.
- **Ending it holds.** End access may end one group role of one person. The node keeps that by person, role and scope, not by row, so removing the row and adding it again, or another row that gives the same role over any part of that scope, does not bring it back. Where the owner's side ended it on an owner-held site, no row that somebody other than an owner administrator adds or widens afterwards counts for that person, and neither does a right that such an edit adds to a role a row names, whatever the role is called. The node reads this at each request, since a publish cannot know who is in a group. **Give back a group role** is its own act: Administer access with a fresh sign-in and a reason, and an owner administrator where the owner's side ended an outside party's. A restore keeps it ended.
- **A row is access that can be ended.** End access takes any row out, and End outside access does so for a row of an outside party's provider, as for a grant (“Acts that only take authority away”); the page lists a firm's rows beside its people. Once the owner's side has ended a row of an outside party's provider on an owner-held site, only an owner administrator adds or widens a row of that provider (`access_needs_owner_administrator`).
- **A new person** whose token matches a row gets an account at their first sign-in. On an owner-held site an account made through an outside party's provider is a security notice (AIO-971). A person who matches no row and has no account is refused. A disabled account stays disabled, and one that was removed is not made again: the node keeps a digest of its issuer and subject, also after the person's details are erased. Making it again is an act of Administer access, and an owner administrator's where the owner's side ended or removed an outside party's.

### Linking an account to a provider

An account made for a provider is linked from the start. An account that began with a local password is linked by its own person and by nobody else, because whoever chooses the subject can then sign in as that person:

- They are signed in locally with a fresh sign-in, and sign in through the provider in the same step. The node takes the issuer and subject from that token; nobody types them, and a subject belongs to one account. Anybody else is refused (`access_not_yours`).
- An account of the site's own is never linked to an outside party's provider, and a person from an outside provider is always an outside party (`access_provider_mark`). The same code refuses a change of a provider's mark, or of a person's, that would leave an account of the site's own linked to an outside party's provider.
- The rule runs one way. An owner's directory often holds contractors too, so an owner administrator may mark a person who signs in through the owner's provider as an outside party, and that mark stays at every later sign-in. They then need an end date like any outside party: a row with no end date gives them nothing, and a grant of theirs needs one. The rules for outside parties on remote work and companies follow the mark.
- It is refused where it would take the site's last unlinked administrator (below).
- **Unlinking** makes the password independent of the provider again. It needs Administer access and a fresh sign-in, nobody unlinks their own account, and it is kept for an owner administrator where resetting that person's password is.

### When a person is disabled at the provider

Such a person can start no new session through it. Three things on the node outlive that, and each has an end (AIO-269, v0.17):

- **A linked local password** works only while the person's last sign-in through the provider is inside the provider sign-in limit, 30 days by default (owner, 2026-12-21). After that it is refused with a reason that says to sign in through the provider. An account with no such sign-in on record counts as past the limit. The node stores no provider token for this, only the time.
- **A group role** ends at the same limit.
- **An open session** runs to its idle and absolute limits. The provider does not tell the node that a person was disabled, so whoever learns of it ends the session with End access.

**The setting** is `access.provider.sign_in_limit`: a duration at site scope, 1 to 90 days, operated, in the Access and sessions group. Shorter is safer. A longer one also lets a leaver's password work longer from outside, so it widens remote reach and is refused from a remote session.

**How the days are counted.** From the node's own time of that sign-in, never a time in the token. The node compares it with the newest time it has trusted (the clock gate, AIO-83) plus what the boot clock has counted since, so a clock set back never makes a password last longer, and a step forward counts only once the clock is trusted.

**A warning first.** From 7 days before (proposed), each sign-in with the password says how many days are left. An outage does not stop the count: it runs from the last sign-in through the provider, so someone who has used only the password for 29 days has one day left when the provider goes down. That is why the site keeps an administrator with no link.

**One administrator is never linked.** A local account with no link is not subject to the limit. No act may take the last one: before the site is owner-held that is any Administrator (`access_last_administrator`), and from then on an owner administrator (`access_last_owner_administrator`; “Outside parties and handover”).

**Removing a provider** removes its rows in the same publish, and the plan lists the accounts linked to it. They keep their link: nobody signs in through it any more, their passwords work until the limit, and an account that should stay is unlinked by whoever may do so. Adding the provider again with the same issuer brings the sign-in back. A person does that on purpose: a rollback leaves the provider out, and an older draft that still has it gets a finding (“How a running node takes a change”).

The limit does not suspend an agent; the Security page marks each agent whose sponsor is past it. Accounts made and disabled by the provider itself (SCIM) wait until after the first release, because the provider would have to reach the node.

### First boot

A new node has no accounts. It opens a setup window for 60 minutes, measured on the boot clock from the moment the HTTPS listener first opens on a management interface, not from boot: on a box with more than one interface the listener opens on none until the roles are set. When the window opens, the node prints a single-use setup code where only someone at the box can read it: the console and the system journal. The local page asks for the code, then creates the first administrator, the site id, the recovery key and the level table confirmation reminder. There is no trust on first use: without the code the page does nothing.

On a box with a screen or a serial line, `kelva setup` does the network part of first setup over the console socket: it sets the role of each network interface and shows the address of the setup page, the setup code, the fingerprint of the node’s authority and a QR code for a phone. Then it hands over. The first administrator, the site id and the recovery sheet stay on the web page. The operating system’s right to open the console socket is the proof of presence, the same proof as reading the journal (decided 2026-12-19, owner; AIO-390).

When the window closes unused, the node keeps running with no accounts, reads nothing and commands nothing. `kelva-node recover` opens a new window. A start with no administrator opens a new window with a new code, too, and the earlier code is void (decided 2026-12-19, design lead): a restart of the box needs the same presence as reading the code.

### Sessions

A session is a row in the store with an opaque cookie. It records the principal, how the request reached the node, and the proofs given, the newest of a kind only. Each has its kind, the number of its row on the account, its time, and what it counted as when it was given: first proof, second factor, resistant to phishing. A proof keeps what it counted as, so a kind that arrives later changes no stored session.

- **Fresh sign-in.** Authority changes and stop switch resets need proof inside the last five minutes, as the command authority note requires. A fresh sign-in, a fresh second factor and a factor that resists phishing are all read from that one list, so a new kind of proof changes no check.
- **Origin.** The origin is taken from the listener a request arrived on: the site network listener, the console, or the site link. It is never taken from a header. A request through a proxy is not local unless that proxy is named in node settings. This is what makes the local-only Emergency rule enforceable.
- **Lifetime.** An idle limit and an absolute limit, both site settings. Disabling a person ends their sessions and suspends the agents they sponsor.

The node issues sessions and tokens for itself only. It never forwards a caller’s token to another service and never acts as an identity provider for anything else.

### Tokens

A token belongs to exactly one agent or application. Its secret is shown once and stored as a hash. It has a required expiry, a last-used time and a visible list in the workspace, and the sponsor, or anyone with End access, can revoke it at once.

An agent’s effective rights are the overlap of its own grants and its sponsor’s present rights. When the sponsor loses a right, the agent loses it in the same moment (story S31). Shadow own draft is the one right that a sponsor never holds: there the overlap is with the sponsor’s Fault work (a rule) or Publish (a routine) at that place. How an MCP client obtains its token is for the API and agent interface note (AIO-18); this note fixes what the token is.

### Outside parties and handover

An integrator and an owner both use the same node, and the integrator usually arrives first. Three rules keep that from becoming lock-in.

- A person is marked as belonging to the site’s owner or to an outside party. A grant to an outside party needs an end date, proposed at 90 days and renewable. This is owner question 8. The mark sits on the person, not on a grant. An agent takes its sponsor's mark. An application, a service or a standalone agent is marked when it is made. First setup asks which of the two the first administrator is. A person also has a company, which decides whose work item times they read in the site summary. Nobody sets their own, and only an owner administrator gives an outside party the company Site staff ([alarm-handling.md](alarm-handling.md), “Companies”).
- An **owner administrator**, wherever a note says so, is a person who holds the Administrator role and is marked as the site's own. It is not the Owner role, which holds no Administer access. “Owner staff” means anyone marked as the site's own, whatever their role.
- Anything an outside party makes (a person, an application, a service, a standalone agent) is marked as an outside party, with the one exception below. Nobody changes their own mark.
- A site is **owner-held** from the first sign-in of an owner administrator, and stays so for good. A timed lockout, an owner administrator who is disabled or leaves, a restart, a restore and an import do not undo it. The rules below read this fact, never whether an owner administrator can sign in at the moment.
- An owner administrator is **vouched for** when `kelva-node recover` at the box made their account as the site's own or vouched for it, or when an owner administrator who is vouched for made it, marked it or confirmed it. No other account is. One made at first setup is not, because the integrator usually does that before the owner has the box. One an outside party made is not, confirmed or not, and neither is one that only such an account made or confirmed: whoever made the first could have used its invite code themselves. The holder changes that at the box. `kelva-node recover` prints its code, and they type it while signed in to that account (“Losing the way in”). From v0.17 an account made through an identity provider is vouched for only when an owner administrator who is vouched for added or confirmed that provider. One right needs it, Remove signed evidence ([file-store.md](file-store.md), “Removing a file”; `access_not_vouched_for`), and that is the one exception to “an entry not yet confirmed keeps its rights” below. Changing the mark to an outside party's ends it, and so does a reset by somebody who is not vouched for, since they had the new code. A restore never gives it: afterwards only an account that had it on this box before has it, so on a clean box nobody does until a code is typed. The box is what this rests on: an integrator who still has operating system rights on it can do the same, so the handover checklist names each owner administrator who is vouched for, how and when, and says so where there is none (design lead, 2026-12-21, AIO-979, AIO-1011).
- **Before the site is owner-held** the integrator, who arrives first, has to make the owner's first account. So an outside Administrator may make a **new** account marked as the site's own. They may not change the mark of an account that exists. A person who was marked wrongly at setup makes a second account this way, and that one corrects the first. Until then a mark is only what the integrator set, and the node cannot prove more, so the handover checklist, the acceptance record and the audit trail each name who made the account that accepts the handover.
- **Once the site is owner-held** these acts are kept for an owner administrator and refused to anyone else (`access_needs_owner_administrator`):
  - making an account marked as the site's own, or changing any mark;
  - giving Administer access, End access, End outside access or Accept handover to a person marked as the site's own, and resetting the password or second factor of such a person who holds one of them, since whoever resets a sign-in can then use it;
  - giving an outside party back what the owner's side ended ([settings-and-rights.md](settings-and-rights.md), “Ending access”);
  - changing the remote address ranges in any way (owner, 2026-12-22, AIO-561): whoever takes the range of a VPN away makes everybody on it local, with no access window and no remote flag;
  - from v0.17, adding an identity provider marked as the site's own, marking one so, and changing or removing one that is, its client secret, its mark and its group rows included. Whoever controls that provider decides who signs in as the owner, and removing it can lock the owner out. An outside Administrator still manages the providers marked as an outside party's;
  - from v0.17, adding or widening a group row of an outside party's provider after the owner's side ended one of its rows, and unlinking a person whose password only an owner administrator resets (“Roles from a provider group”, “Linking an account to a provider”);
  - from v0.9, choosing the full text for the security contact ([notifications-escalation.md](notifications-escalation.md), “Security notices”);
  - confirming an account, a provider, a group row, a company or a security contact on the list below.
- **What an outside party made in the owner's name is listed until confirmed.** Every account marked as the site's own that an outside party made, and every identity provider marked so that one set up, stands on the handover checklist and the Security page, with who made it and when, until an owner administrator confirms or ends it. That includes the first owner administrator's own account; they may confirm it themselves, since somebody has to be first, and the record says that they did. An entry not yet confirmed keeps its rights: the list is there so that the owner sees it, and it cannot grow once the site is owner-held. Each company set before the site was owner-held stands on the same list, on the same terms, and so does each group row an outside party set on a provider marked as the site's own. So does a security contact that an outside party set, at any time, since it is meant to be the owner's own mailbox.
- **The last owner administrator stays.** On an owner-held site two tests hold, and an act that fails either is refused (`access_last_owner_administrator`). The acts are a disable, a reset of the sign-in, an ended or changed grant, a changed mark, a link to a provider, a publish or import of the `access` section, and a restore that would leave none, with what was ended since the bundle applied, or of a bundle that was made before the site was owner-held. A rollback of an update goes on after a warning, and an automatic return goes on ([node-updater.md](node-updater.md), “Ended access stays ended”). An owner administrator is looked at while they are enabled and hold a live Administrator grant over the whole site; a timed lockout does not change that. An act that takes nobody who counts in a test is not refused by that test. The check runs as for the last Administrator (“Acts that only take authority away”).
  - **An act by an outside party** must leave at least one owner administrator who can sign in by any road: a local password, linked or not, or a provider that is still configured.
  - **An act by anyone,** the site's own people included, may not take away the last owner administrator who can sign in with a password alone (owner, 2026-12-21): a working local password with no link to a provider, with a second factor where the role needs one. A passkey does not count there, since it works at one name only.
  - An outside party's account never counts in either test, so ending one is never refused by them, even where it is the only other administrator.
  - A site that no longer trusts its last one makes another first, through that person or at the box, and then ends the old one.
  - A grant that runs out on its own date is not an act and is not refused. The node warns from 14 days before (proposed) when that would leave none, and the handover checklist flags every owner administrator whose grant has an end date.
  - Where nobody passes the second test, because a grant ran out or the owner's administrators all use the provider, the Security page says so first. The first test still protects the ones who are left, and removing the provider they sign in through is refused with the same code, whoever asks.
- **The way back is the box.** On an owner-held site where no owner administrator can sign in by any road, only `kelva-node recover` at the console makes a new one. It is also the way in for one who has lost their password or second factor, and for one whose linked password is past the provider sign-in limit. The account it makes is never linked. The page asks for the mark, as first setup does (“Losing the way in”). Whoever has operating system rights on the box can do this, so an owner keeps those rights for their own people.
- Support access is an ordinary, visible grant with an end time. There is no hidden administrator.
- Handover is a checklist the node can show as done: the site is owner-held, at least one owner administrator has a local account with no link to a provider, with a second factor, so no provider or certificate is their only way in, an owner administrator has confirmed what an outside party made in the owner's name (group rows included) and each company set before the site was owner-held, any end date on an owner administrator's grant is shown, the owner has confirmed the recovery sheet, and outside administrators hold dated grants.

## Roles, grants and the permission check

A role is a named set of rights, a grant gives a role or a right to a principal over a scope, and one function answers every permission question. Cedar sits behind that function (owner decision, 2026-12-20, after the trial in AIO-59); the last part of this section says how the node uses it.

### Rights

The command authority note defines Read, Write with a level ceiling, and Invoke. Configuration and identity add these, each granted separately.

| Right | Allows |
| --- | --- |
| Edit drafts | Open a draft and change it |
| Accept | Accept a proposed class or relation (people only, decided) |
| Publish | Publish a draft of the label, additive, read behaviour and binding basis classes. Held by an agent, it covers the label and additive classes only |
| Promote | Move a sequence deployment to active (people only, decided). Making a fault rule live is Fault work |
| End access, End outside access | Cut access without being able to give it, for anyone or for outside parties only ([settings-and-rights.md](settings-and-rights.md), “Ending access”) |
| Accept handover | Accept the handover package for the owner; never an outside party |
| Administer access | Change people, agents, roles, grants, policies, limits, the allow list and the level table; reset a stop switch |
| Back up | Take and download a bundle |
| Restore and update | Restore a bundle, install an update, run recovery steps |
| Read audit | Read the audit trail and sign-in history |
| Read logs | Read the node log ([logging.md](logging.md)); held by Technician and up, and by Security administrator |
| Manage secrets | Write a secret. No right reads one back |
| Manage certificates | As the rights register defines it ([settings-and-rights.md](settings-and-rights.md)); never granted by name, never held by an agent |
| Change settings, one per settings group | Change that group's settings toward the safer side, or a setting that is neutral. A looser change, which every change of a setting with the direction “none” is, any change in a safety group, and any change of a site range or a lock also needs Administer access, a fresh sign-in and a reason ([settings-and-rights.md](settings-and-rights.md)) |
| Administer node | The Supervision and resources group's Change settings right, for its box settings, each change also with Administer access, a fresh sign-in and a reason, because the group is a safety group; park, unpark and restart a part; restart the node (`node.restart`) with a fresh sign-in |

Every right, including those other notes name, is declared once in the rights register of [settings-and-rights.md](settings-and-rights.md).

### Built-in roles

Nine built-in roles ship (called starter or fixed roles before 22 December 2026): six read from the first eleven personas and the roles the accepted notes already name, and Security administrator, Owner and Analyst, added after the persona reviews (owner, 2026-12-21). They are fixed and readable. Site-defined roles, composed from the rights register, join them in the first release (owner, 2026-12-20, changing the timing of question 9; [settings-and-rights.md](settings-and-rights.md)).

**Built-in roles are part of the software** (design lead, 2026-12-22, on the build lead's question in AIO-723). They come with the build, generated from the rights register, and are never rows of the `access` section, so nobody can edit or empty one and the first setup can grant `administrator` on an empty store. What follows:

- **How a grant names a role.** By the code of a built-in role, such as `administrator`, or by the id of a site-defined one (`rl_`). The two forms cannot be mistaken for each other, so a site's role never takes the place of a built-in one, also not of one that a later build adds. A rename of a site-defined role changes no grant. Validate refuses a code that this build does not have and an id that the revision does not hold. A group row names a role the same way.
- **An update can change what a built-in role holds,** without a site revision. So the preflight of an update lists what each built-in role gains and loses, and the journal entry of the update carries the same list. The comparison is of what can be done, not of names. For each operation and each setting that the running build has, it compares which built-in roles may call or change it, up to which command level, whether an agent may, and which right covers it, since site-defined roles and direct grants hold rights too. Any difference makes the result “not all same”, so a person reads and accepts it and no automatic update brings it in. Only an operation or a setting that the running build does not have is listed without counting.
- **What the comparison reads.** A build knows only its own roles. So each build has this table in a fixed form with a digest, and a start whose table is not that of the newest entry on it stores the table once, in `base_role_table` of the node store, with a journal entry (`node.role_table.changed`) that names the digest. The table is not in the entry itself, because it can pass the cap of a body. The newest entry is therefore always that of the build that ran last, also after a rollback. The check compares with it in its copy of the store. Where there is none, or its table does not match the digest, the result is not “same”. Rows are never deleted; they are in the bundle and not in the site export.
- **What somebody could do on a past day** follows from the site revision of that day and the role table that was the newest then.
- **A code is never used again.** A built-in role that a later build takes away stays known as retired and holds nothing. Old grants of it stay valid and give nothing, so an old bundle can still be restored; validate refuses a new one, and the preflight counts it as a loss.
- **Until site-defined roles ship** (AIO-559), publish refuses every row of `role`, so none is stored before the checks on it exist.

The rights register's “Held by role” column is the authority; this table summarises it, and where they differ the register wins (AIO-841).

| Role | For | Holds |
| --- | --- | --- |
| Viewer | Data specialist, anyone who only looks | Read; schedule View |
| Analyst | Commissioning and analytics provider, energy manager | Viewer, plus Read tenant records, Run replay, Case triage, Work items, Fault work, Energy work and Change settings for the Energy group. No right that commands equipment, and no commissioning right: a provider who runs tests on site gets Technician or Engineer for the visit |
| Owner | The building's owner or their asset manager | Viewer, plus Read audit, Read tenant records, End outside access, Export site configuration and Accept handover. No engineering or command right |
| Operator | Facility operator | Read; Write to the Operator level with an end date; Invoke operator actions; trip either stop switch; acknowledge and ownership, shelve and maintenance, out of service, tune alarm limits; Case triage; Work items; Shed demand and opting out of it; Share a view; schedule View and one-off changes |
| Technician | Service technician | Operator, plus Diagnose, Capture, test writes and commissioning actions, Commissioning findings, and Read logs. Usually granted for a visit |
| Engineer | Integrator, controls engineer | Technician, plus Edit drafts, Accept, Publish, Promote, binding and deployment work, Fault work, Energy work, Commissioning records, Run replay, Edit floor plans, Engineer alarms, Set configured value, Overwrite another writer, the other schedule rights, Mark history invalid, Engineering write, Open routing session, and Change settings for the groups the settings note gives the Engineer |
| Administrator | The owner’s responsible person, the lead integrator during a project | Engineer, plus Administer access, End access, Accept handover, Administer node, Change settings for every group, Back up, Restore and update, Manage secrets, Manage certificates, Read audit, Read tenant records, Tenant work. Not Shelve Critical, Emergency or Until released, which are granted to a person by name |
| Auditor | Compliance reviewer | Read, Read audit and Read tenant records. Nothing else |
| Security administrator | IT or OT security administrator | Auditor, plus Read logs, End access and Trip Stop agents. No right that commands equipment, and none that gives access |

The right to use the Emergency level and the right to make an override “until released” are not in any role. They are granted by name to a person, as the command authority decisions require.

### Grants

A grant is a row of site configuration: a principal, a role or a right, a scope, and for Write a level ceiling. A scope is the site, a building or space with everything under it, an equipment class, one piece of equipment, or a point role within a class. Scopes come from the site model, so a grant follows equipment as it changes. A grant names a role or a right, never both and never neither. The site, a building or space and one piece of equipment are written as the id of the record. How a class, and a point role within a class, are written comes with the grants table (AIO-720); until then validate refuses both as “not known yet” and never lets one pass in silence (AIO-723).

Every grant records who gave it and when it ends. Nobody can grant what they do not hold, but for the right Shadow own draft, which only agents hold: an Administrator grants it, and must hold Fault work and Publish at every place of that grant ([agent-tools.md](agent-tools.md), “Shadow runs of its own drafts”). Nobody can change a grant that applies to themselves. To end one’s own is allowed, behind the check on the last Administrator.

### One decision function

Every operation in the API’s catalog calls one function with the principal, the action, the resource and a context, and gets back allow or refuse with a stable reason code. The workspace hides what a principal may not do, but the check is always made by the node, whatever a client shows.

The context carries what the write path and this note need: the level asked for, the session origin, sign-in freshness, whether a second factor was used, and the lease.

Any principal can ask what it may do. “What can I do here” and “why was this refused” are ordinary read operations, for people and for agents.

### The permission engine: Cedar

The trial (AIO-59) ran the twenty command authority cases, the twenty below and cases of its own, 57 in all, once in Cedar and once as role tables written in Rust. Both gave every expected answer with the same reason. The owner chose Cedar on 2026-12-20: the rules are short text a reviewer can read, every grant is checked against a schema when it is published, and a solver can prove the safety rules for any set of grants. The cost is a larger binary and more memory, measured below.

- **Schema.** Principals: Person, Agent, Application, Service. Resources: a tree from the site through buildings and spaces; equipment in a space and in a class; points under equipment with a point role; plus Draft, Revision, Grant, Token, Bundle, AuditTrail and the level table. Actions: the operation catalog (AIO-18), grouped by the rights above. The built-in roles are action groups, each holding the one below it: Viewer sits in Operator, in Analyst and in Auditor, Operator in Technician, Technician in Engineer, Engineer in Administrator; Auditor sits in Security administrator and in Owner. A right two branches share, such as Read audit, End access, Fault work or Trip Stop agents, sits in each, as the table of roles says. A right a role must not inherit stays out of the group below it: Connect own agent is held by Viewer but not by Auditor, Security administrator or Owner, which hold Viewer's group, so it is an action group of its own, joined to each role that holds it. The authorization matrix checks that every role holds exactly the rights the register gives it, so a nesting that passes one on by accident fails the gate.
- **Shipped rules.** The refusals this note and the command authority note define ship with the node as forbid policies, one per rule, each annotated with its stable reason code. A site does not edit them. The site settings they read, such as which origins count as local for the Emergency level, are attributes of entities, so they stay configurable while the node runs.
- **Grants.** Grant rows are the `access` section of site configuration: revisioned, diffed and reviewed like the rest. Each row becomes one permit policy, built in Cedar’s JSON form from the row’s typed fields and never by pasting text into policy source, so a grant cannot carry policy of its own. Cedar templates are not used, because a template cannot carry a grant’s end date.
- **Group rows** (v0.17). Each row becomes one permit over a group entity of its own, with the row's end date as a condition. The rows a person matched at their last provider sign-in, less the group roles ended for them and none past the provider sign-in limit, are that person's parents, read fresh and given with every request, so nothing waits for a publish or a new sign-in. The sponsor query gives the sponsor's parents the same way, so an agent loses what its sponsor's group role gave in the same moment. A request for a right a group never gives is asked with no group parents, and a shipped forbid rule refuses one that has any (`access_not_by_group`). The solver proves from that rule that no set of rows and roles lets a group give such a right.
- **Validation.** A revision’s policies are validated strictly against the schema when it is published, so a misspelled role, right or attribute refuses the revision before it applies. They are validated again at every start, because an update brings a new schema to an accepted revision. The preflight of an update checks the accepted revision against the new schema and refuses the update if it does not fit. If validation still fails at a start, the node refuses every request except recovery at the console, and its running control and the release of its writes go on.
- **What is kept, and what is given with each request.** The node keeps one policy set per principal and the site’s structure (the tree, classes, roles, grants) in memory, and rebuilds them at each publish. A fact that must take effect at once never comes from that copy: the stop switches, the session and its token, sign-in freshness and the time are context given with every request. So is the list of what has been taken away from the revision that the check runs (“Acts that only take authority away”): every permit has as a condition that its grant and its principal are not on it, for a remote request that the grant’s remote flag is not on it either, and the question about an agent’s sponsor asks the same. A check after the decision would not do, because another permit may still hold. The principal and an agent’s sponsor, with whether each is disabled, are entities read fresh for every request. A grant ends by its permit’s own condition on the request time, so no publish is needed. Tripping a stop switch or disabling a person takes effect on the next request.
- **An error refuses.** Cedar leaves out a policy that fails while it is evaluated and reports the error beside the decision, so a forbid rule that fails would count as no rule. The solver proves that the shipped rules cannot fail on valid input, but grants and entities come from the site. Any error in the engine’s answer therefore refuses the request with a reason code of its own, and is journaled as an event.
- **Around the engine.** The decision function keeps two checks in Rust: an agent never holds more than its sponsor holds now, asked as a second query over grants alone (case 29), which for Shadow own draft asks for the sponsor’s Fault work or Publish; and a default deny is explained by its cause (out of scope, grant expired, or a missing right). A disabled sponsor (case 28) is a shipped rule inside the engine, reading the sponsor entity given with the request. A bound that depends on a live value is checked by the write path after the engine allows, and the refusal states the allowed range (command authority case 8). A grant to an outside party with no end date is refused when the revision is published.
- **Tests and proofs.** The gate runs every case with its reason code, including an engine error that refuses and a stop switch tripped and a sponsor disabled between two requests with no publish between them; a mutation check that drops each shipped rule in turn, after which some case must fail; and solver proofs (`cedar-policy-symcc` with `cvc5` at a pinned release and checksum) that the safety rules hold for any set of grants and that no shipped rule can raise an error. The proofs run only when a shipped rule, the schema or the pin changes.
- **Measured cost.** On an x86\_64 cloud core: about 8 MB more stripped binary (about 7 MB on aarch64), about 40 MB of entity memory at 10,000 points, 0.3 s to load, and 31 to 44 µs median for one decision. The budget is under 100 µs at the 99th percentile at 10,000 points on the small-site hardware class.

These cases extend the twenty in the command authority note. With the trial’s own cases they are the acceptance set of the permission check (AIO-113).

| # | Principal | Request | Context | Expected |
| --- | --- | --- | --- | --- |
| 21 | Engineer | Publish a draft that renames equipment | Engineer on the site | Allow |
| 22 | Operator | Publish any draft | Operator role | Refuse: right |
| 23 | Engineer | Publish a draft that adds a grant | No Administer access | Refuse: authority change |
| 24 | Administrator | Publish a draft that adds a grant | Signed in 40 minutes ago | Refuse: fresh sign-in required |
| 25 | Administrator | Raise their own level ceiling | Fresh sign-in | Refuse: no self-grant |
| 26 | Agent | Publish a draft it wrote that changes a poll class | Holds Publish; read behaviour class | Refuse: class needs a person |
| 27 | Agent | Open a draft and run its plan | Edit drafts on the site | Allow |
| 28 | Agent | Read a point | Sponsor was disabled an hour ago | Refuse: sponsor suspended |
| 29 | Agent | Write inside its own grant | Sponsor no longer holds Write on that equipment | Refuse: exceeds sponsor |
| 30 | Technician, outside party | Any act | Grant ended yesterday | Refuse: grant expired |
| 31 | Engineer | Accept a proposed class on floor 3 | Scope is the floor 2 subtree | Refuse: scope |
| 32 | Engineer | Publish their own draft | Site requires a second person for the control section | Refuse: second person required |
| 33 | Auditor | Read the audit trail | Auditor role | Allow, and any change is refused |
| 34 | Operator | Download a bundle | No Back up right | Refuse: right |
| 35 | Administrator | Restore a bundle | Session through the site link | Refuse: local only |
| 36 | Application | Write a secret, then read it | Manage secrets | Allow the write; refuse the read for every principal |
| 37 | Application | Invoke an occupant action for another tenant’s zone | Scope is its own tenant’s spaces | Refuse: scope |
| 38 | Anyone | Ask what they may do on an air handler | Signed in | Allow; the answer lists rights and ceilings |
| 39 | Agent | Publish a draft it wrote that renames equipment | Autonomy level 4; holds Publish; sponsor holds it on that equipment; label class | Allow |
| 40 | Agent | Publish a draft it wrote that renames equipment | Agent stop switch is tripped | Refuse: agents stopped |

Case 35 proposes that a restore, like the Emergency level, needs a person on the site network or at the console. Cases 28 and 29 depend on live state about another principal. Case 28 is a shipped rule inside the engine, on a sponsor entity read fresh for each request. Case 29 is the decision function’s second query around the engine, beside bounds that depend on live values. The locality rules for restore and the Emergency level sit inside the engine.

## One audit trail

The node keeps a single audit trail for every change of authority, configuration and access, in the form the command authority note set for writes. It is the node’s one journal: one append-only table owned by a small crate at the bottom of the dependency order, so every crate appends its record in the same SQLite transaction as its change (decided 2026-12-19, AIO-79). The command authority’s audit records are its command entries, the alarm service writes alarm entries, and the API event stream resumes from its one sequence number. An owner can ask who changed what, when and under whose authority, and get one answer (story S18).

### What is recorded

| Area | Records |
| --- | --- |
| Commands | As the command authority note defines: every decision on a person’s or an agent’s claim, and the life of each sequence claim |
| Configuration | The opening and the discarding of a draft; each publish, with revision number, digests, author, publisher, the plan’s impact summary and the choices made in it; each confirmation of a reachability change and each revert, with the revision undone, the one that undid it and why (`not_confirmed`, `restarted`, `asked`); each operated field change |
| Access | Sign-in and sign-out, failed attempts and lockouts, every change to people, agents, roles, grants and tokens, every use of the recovery code |
| Lifecycle | Setup, bundle taken and downloaded, restore and its kind, update and its requalification result, each stop switch trip and reset |
| Time | A clock step or a change of time source, since every other record leans on the clock |

### One record

Every record has the same envelope: a sequence number, wall time, the start counter and the boot id with its clock reading, the principal’s id and its display name at that moment, the session or token id, the origin, the operation name from the catalog, the ids it touched, the outcome with its reason code, and the hash of the record before it. The body is typed per operation.

The record is written in the same transaction as the change. A change with no record cannot exist, and a node that cannot write a record refuses changes that raise authority and still performs those that lower it.

A draft is not audited edit by edit. The draft’s own change list holds that, and the publish record points at it, with a digest of the list, so that the chain covers it too. A published draft is held against that digest when it is read and in the daily check (AIO-725, AIO-1270). A reading in pages is held against it once, with its first page, row by row and with no list in memory. The cursor carries the outcome, so each later page has the same warning or none. It is bound to this draft and to the digest in its entry as well, so the cursor of a good draft is no use for another one. One older than 10 minutes, on a clock that cannot be set back, has the check done again (design lead, 2026-12-22, AIO-1096). A change altered while somebody reads is found by the next reading or the daily check.

**A conversion of the layout and published drafts** (design lead, 2026-12-22). The digest is that of the texts as they are stored, so a conversion that rewrites one of them would make every published draft look altered. Such a conversion first holds every published draft against its entry, while the texts are still the old ones. It writes a row for each into a table: the draft and its new digest, or that it did not match. Its one journal entry gives the number of rows and the digest of that list. From then on a draft is held against the newest such list, and against the entry of its publication only where there is none. A draft that is listed as not matching keeps the warning for good, and the next conversion carries that over. A list that does not match its entry gives every draft in it the warning. The check falls into the stopped time of an update, so the preflight does it on its copy and reports how long it takes.

### Tamper evidence

The hash chain makes a removed or altered record detectable. It cannot by itself show that the newest records were cut off. So the chain head is written into every bundle’s manifest, and a site can also send it off the box to a system the node does not control: a log destination's journal copy sends it every 5 minutes, and the heartbeat carries it ([threat-model.md](threat-model.md), F10).

Signing records with a node key is left room for and not built, which is the level the regulated-site decision asks for.

After a restore, the chain continues from the bundle’s head with a record that names the bundle and the kind of restore. The journal gets a new id in the same step, because it gives the numbers after the bundle a second time, and a reader’s old cursor must not pass for a new one (AIO-617). The restore also leaves a mark that the next start reads and clears, so that it says “not known” of how the run before ended (AIO-115). Records the lost box made after that bundle are gone, and the last head sent outside shows how many.

### Reading it

The trail is read through the API with the Read audit right, filtered by principal, entity, operation and time, and exported as JSON lines with the chain intact. A checker in the command line tool verifies an export off the node.

The trail holds names of people. Retention and who may read it are site settings, and the note for platform security should set the defaults.

## Versioning and upgrades

Every format the node defines stays at revision 1 until 1.0 and records the node version that wrote it. The node version, together with the pin set it was built from, is what tells one layout or meaning from another. This is the engine’s rule applied to the node, with one addition for the data a real site holds.

### The pin set

A node build fixes one set of dependencies, and every revision, bundle and update record names it.

| Pin | Source | Fixes |
| --- | --- | --- |
| Engine commit | `ENGINE_PIN`, taken from the library’s own `ENGINE_PIN` and held equal to it (AIO-75) | The engine version, the leverage crates as one set, the binder’s equipment index |
| Library commit | A git dependency with an explicit revision | The fault rules and routines, their verification stamps, the point dictionaries |
| Vocabulary pack | Follows from the engine and library pins (AIO-9) | Brick, the extension, units |
| Protocol stacks | A revision or a published version each | Driver behaviour |

The library package already exports its engine pin and its ontology pins as constants, so the node’s build can refuse a mixed set.

### What changes how

| Thing | Before 1.0 | At an update |
| --- | --- | --- |
| Exchange formats: site directory, canonical documents, device profile, bundle and audit export envelopes | Revision 1, changed in place until the first candidate of v0.12; from then frozen with the store under the layout number, which each names beside the node version (owner, 2026-12-21, AIO-840; [data-and-service-patterns.md](data-and-service-patterns.md), “What the freeze covers”) | An older one is converted through the chain when it is loaded, a signature checked on the bytes as written first; a device profile library shared across sites and a site directory kept in a repository keep working across updates. A newer one is refused with a typed error |
| The history store's SQLite file | Changed in place until the first candidate of v0.12. From then frozen with the store under the same layout number (owner, 2026-12-21, AIO-840) | Converted with the store on a copy inside the switch; its `segment` table keeps every digest |
| Sealed, late and catalog history files | Revision 1, changed in place until the first candidate of v0.12 | Never converted: each keeps its revision, and every build reads every revision the node has written (owner, 2026-12-21, AIO-840) |
| The store | Changed in place until the first candidate of v0.12. Then a layout frozen per minor version, and one forward conversion per new layout ([releases-and-channels.md](releases-and-channels.md)) | Converted once, on a copy first, inside the update. The node store is only ever read in its own layout: no dual-read path; an older exchange file is converted when it is loaded, and a sealed history file is read in its own revision |
| Engine snapshots | Accepted only by the engine version that wrote them | Dropped. Instances start fresh, as the runtime host note sets out |
| Verification stamps and qualification | Hold for one engine version | Requalified (AIO-64). The update stops and lists failures; a person may continue (decided) |
| Content ids | Stored with the engine version that computed them | Recomputed. The program’s source digest is the stable key |
| HTTP API, event stream, agent tools | Served under `/api/v0`. May change in any release, with each break named in the changelog | Clients read the node version and the OpenAPI document. At 1.0 the path becomes `/api/v1` and changes become additive within it |
| Node settings file | Revision 1, changed in place | `kelva-node --check <file>` on the new binary reports every key it no longer accepts before the switch |

### When store conversions begin

The repository’s standing rule says formats change in place with no importer. That is right while every store is a developer’s or the bench’s and can be rebuilt. It cannot hold once a building’s history and audit trail live in a store.

The recommendation was: conversions begin with the first build installed at a real site, planned as the pilot at `v0.12`. *Amended 2026-12-23 (design lead, after the owner took the pilot out of the plan, AIO-1137):* they begin with the first candidate of `v0.12`, the first release, because from then anybody may install a build. From then each new layout ships one forward conversion from the layout before, tested against the fixture site of the layout it converts from. *Amended 2026-12-20 (owner, [releases-and-channels.md](releases-and-channels.md)):* the layout (the set the layout number names, [data-and-service-patterns.md](data-and-service-patterns.md)) is frozen from a minor version's first candidate through its patches, so only a new minor version changes the layout and ships one forward conversion from the layout before, tested against the previous layout's fixture site; a security fix that needs a layout change ships as a minor version and never applies automatically. Until then nothing is converted and nothing is promised. The rule in the repository is reworded to say so. This is owner question 7.

**A site of v0.5.2 Install is taken over by v0.12, once.** A node that only reads may stand in a building before v0.12 (owner, 2026-12-24), and it keeps everything when it moves to v0.12: its setup, accounts, history, fault cases, comfort calls and audit trail (owner, 2026-12-24, AIO-1167). How that is done is the design lead's:

- **The layout of v0.5.2 is layout number 1, and that of v0.12 is number 2.** Number 1 is frozen from the tag of v0.5.2 through its patches, 0.5.3 and on (AIO-1168). The conversion from 1 to 2 is the first of the chain. The builds between the two change the layout in place, have no number and refuse a store of either as soon as a table differs; nothing converts from or to them. So such a site stays on v0.5.2 and its patches until v0.12.
- **The way is a bundle.** v0.5.2 has no updater. A person stops the node, takes a last full bundle, installs v0.12 and restores the bundle with `kelva-node restore`, the node stopped, as on v0.5.2. The bundle is converted when it is loaded. v0.12 does not open a store of layout 1 and names the restore as the way on. The restore checks first that there is room for both, and builds the converted store beside the old one. Its last step is that of “The last step of a restore on a stopped node”. It moves `store/`, `history/` and `keys/` of v0.5.2, with a copy of its `node.json`, to `/var/lib/kelva/layout-1/`, which no node and no updater removes: a person does, and the restore says how. The copy is the `node.json` of the bundle: it is written to `built/` before the record, and moves to `layout-1/` like the rest. When that directory is there and no record of unfinished moves is, the restore refuses before it writes anything, so nothing is ever written over it.
- **A bundle that is too old is named.** Before it writes anything, the restore compares the newest journal entry and the newest sample of the bundle with those of the old store on the box. It reads the old store together with its log and changes neither. It says what the bundle lacks, and an entry about the bundle itself is not missing. It recommends a new bundle and says how to get one, since v0.12 cannot make it: install v0.5.2 again, which finds its store as it was, take the bundle, and come back. It goes on with the older one only when the person says so. When it cannot read the old store, or does not find the last entry of the bundle there, it says that it could not compare.
- **After such a bundle, access that was ended since is back.** When the journal of the old store has nothing after the bundle but entries about the bundle itself, there is none, because every end has an entry. Otherwise, and when nothing could be compared, what the smaller restore does about access holds here too: every session ends, every open invite code is void, every live person, grant and token is printed with the time of the bundle, and the High node alarm stands until an Administrator, on an owner-held site an owner administrator, has gone through that list at the box. The ends are not carried over from the old store as an update does it, because that needs the build that wrote the store (design lead, 2026-12-24).
- **Going back,** and that new bundle, are the only times that an older build is installed. A person switches the node off, so that no start of the box starts it halfway, and removes v0.12. They move `store/`, `history/` and `keys/` of v0.12 out of the way and those of `layout-1/` back, each directory as a whole, put the `node.json` of `layout-1/` in `/etc/kelva/`, and install the package of v0.5.2. What v0.12 recorded stays behind, and access that somebody ended on v0.12 is open again, so the guide has the person go through who has access first.
- **Old copies keep old words.** A bundle, and the files kept in `layout-1/`, hold a caller's text past its retention until somebody deletes them ([occupant-services.md](occupant-services.md)). The guide says so.
- **From the tag of v0.5.2 on, a pull request that changes a table which v0.5.2 has says what becomes of its old rows,** in one line of `docs/layout-1-to-2.md`, a file that AIO-1162 adds with the fixture site of v0.5.2.
- The release notes and the guide of v0.5.2 say all this before anybody installs it.

A conversion is not a second reader. At the switch the new build converts a fresh copy of the stopped store, the node updater ([`node-updater.md`](node-updater.md)) swaps it in, and then the new binary starts; no running node accepts two layouts. Conversions are keyed by the layout number, and a layout is frozen from a minor version's first candidate through its release and patches, so a release that keeps its layout converts nothing and the store of a site on a candidate converts like any other. From v0.12 until 1.0 every build carries every conversion since layout number 1, that of v0.5.2, and runs them in order, so one switch converts a store from any earlier release (owner, 2026-12-20, [releases-and-channels.md](releases-and-channels.md)); at 1.0 a floor is set and the index names stepping-stone releases. A build in check mode, at preflight and again at the switch, refuses a jump it has no conversion chain for and names the releases in between, and the updater does not switch on that result. The switch is refused when the published head revision has moved since the preflight, so nothing published after a requalification escapes it; the node runs the preflight again. There is no downgrade: going back is the updater's `rollback`, which activates the `previous` build with the pre-update store while both are kept (until the next update is staged); after that, it is a restore of a bundle with the running build. No older build is ever installed.

### One preflight for update and restore

Both run the same checks before anything changes on the box: the pin set of the new build, the conversion on copies of the node store and the history SQLite file, the node settings check, and the requalification of every deployed revision on the new engine. The result is a list a person reads before choosing to continue. A configuration bundle is taken first, automatically.

The engine’s plan has five releases, 0.13 to 0.17, that each change artefact layouts or behaviour. Each engine pin advance is therefore a full requalification pass for the node, and the node should advance the pin deliberately, with the library, not release by release.

How the update itself is delivered, signed and rolled back on a failed health check belongs to the notes for platform security and node lifecycle, which do not exist yet.

### What the node shows about itself

One read operation returns the node version, the engine version, the library commit, the vocabulary pack digest, the layout number ([data-and-service-patterns.md](data-and-service-patterns.md), “The layout number”), the head site revision with its digests, and the revision each subsystem is running. Every support question starts there, and an agent reads it before it reasons about the site.

## With AI off and with AI on

Nothing in this note needs an agent, and an agent gains no path that a person does not have. Turning AI off removes principals of one kind and changes nothing else.

| Task | AI off | AI on |
| --- | --- | --- |
| Change configuration | Workspace, command line or text apply, through draft and publish | An agent may also open a draft, fill it and run the plan. It may publish a draft of its own label and additive changes, and a shadow run of its own draft, where it holds the right; a person publishes the rest |
| Review a change | The plan and the diff | An agent may explain the plan in words. The plan itself is built by the node |
| Find drift | Drift findings and `kelva site diff` | An agent may sort and summarise findings and propose a draft that resolves them |
| Access | People, roles and grants | Each agent is a principal with a sponsor, an expiry and a token, never above its sponsor |
| Backup and restore | Scheduled bundles; restore by a person at the site | Unchanged. An agent cannot restore, update, read a secret or change access |
| Audit | One trail | The same trail. An agent’s records name the agent and its sponsor |

An agent reads the same site directory schemas a person does, which gives it a checked, typed way to propose configuration. Names and descriptions that came from field devices stay marked as untrusted text in every export an agent reads.

The stop-agents switch suspends every agent token’s ability to change anything, including drafts, until an administrator resets it.

## What this asks of the engine, library, ontology and drivers

This note needs nothing new from the other repositories. What it relies on already exists or is already filed.

| Where | Relied on | State |
| --- | --- | --- |
| Engine | `oce_api::ENGINE_VERSION`, to record beside every stored engine artefact | Present. The facade contract says to record it beside stored bytes |
| Engine | The compatibility descriptor and `ContentId::parse`, to record public engine facts in a revision and compare a stored id | Present in `oce-api` |
| Engine | The rule that revisions stay at 1 and the engine version separates meanings | Stated in the engine’s agent guide and its facade contract. The node’s rule is modelled on it |
| Engine | Which leverage crates a host may link | Already filed as OCE-1221. They are outside the 1.0 freeze, so the node pins one commit for the set |
| Library | `ENGINE_PIN`, `LIBRARY_COMMIT` and `ONTOLOGY_PINS` exported from the data package | Present. Used by the pin check in AIO-75 |
| Ontology | A migration record per release, for moving a site to a new vocabulary pack | Filed as ontology issue 34, scheduled for 0.2.0 as a separate file with its own checksum |
| Drivers | Accept certificate and key material as bytes from the node’s secret store, not only as file paths | Not checked. To be looked at when the platform security note is written |

The engine team’s positions of 2026-12-19 are folded in: the engine pin comes from the library’s pin and not the engine tip; each of engine 0.13 to 0.17 needs a requalification pass; leverage crates carry no stability promise, so no node format embeds a leverage crate’s types.

## Owner decisions needed

Nine questions, brought one at a time as decision cards, in this order. Each answer is recorded on AIO-17 and in this table.

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | Is the node’s store the authority for site configuration, with text as a two-way view, or are files in a repository the authority? | The store. Text export, plan and apply give review and rollback without making a site depend on a repository | Decided 2026-12-19: the store, as recommended |
| 2 | One revision stream for all site configuration, or one per area? | One stream, with a digest per section, so a change across areas is one act and a binding can still cite the model alone | Decided 2026-12-19: one stream, as recommended |
| 3 | May an agent publish a configuration change? | No. Agents draft and plan; a person publishes. A second-person rule is a site setting, off by default | Decided 2026-12-19: yes for the label and additive classes; a person publishes the rest. Not as recommended |
| 4 | Which sign-in paths are in the first release? | OpenID Connect and local accounts. SAML later | Decided 2026-12-19: OpenID Connect and local accounts, as recommended |
| 5 | Who holds the site recovery key by default? | The building owner, on a recovery sheet made at setup. Others are added as visible recipients | Decided 2026-12-19: the building owner, as recommended |
| 6 | How does a restored node start? | With all automation stopped and driver writes off until an administrator reviews the boot sweep and resets the stop. A copy also gets a new site id and disabled networks | Decided 2026-12-19: stopped until reviewed, as recommended |
| 7 | When do store conversions begin? | With the first build installed at a real site, planned as the `v0.12` pilot. Before that, formats change in place and stores are rebuilt | Decided 2026-12-19: from the first real site, as recommended. Amended 2026-12-20 (owner, after the build lead's review of [releases-and-channels.md](releases-and-channels.md)): the store layout is frozen per minor version and changes only at a minor version's first candidate; patches and later candidates convert nothing; one forward conversion per layout change, tested against that release's fixture site; a security fix that needs a layout change ships as a minor version and needs a person to apply it. Amended 2026-12-23: the owner took the pilot out of the release; the design lead therefore begins the freeze with the first candidate of `v0.12`, because from then anybody may install a build (AIO-1137). Added 2026-12-24 (owner, AIO-1167): a site of v0.5.2 Install keeps everything when it moves to v0.12, by one conversion. The layout of v0.5.2 is therefore number 1 and stays the same through its patches (design lead) |
| 8 | Must an outside party’s access carry an end date? | Yes. Default 90 days, renewable, with no hidden support account | Decided 2026-12-19: yes, 90 days by default, as recommended |
| 9 | Which roles ship? | Six fixed roles: Viewer, Operator, Technician, Engineer, Administrator, Auditor. Site-defined roles after the first release | Decided 2026-12-19: six fixed roles, as recommended. Amended 2026-12-20 (owner, AIO-548): site-defined roles also ship in the first release. Amended 2026-12-21 (owner, AIO-551, AIO-720): Security administrator, Owner and Analyst join the fixed roles |

## Options rejected

| Option | Why not |
| --- | --- |
| Names or paths as identity | A rename splits history and breaks links. This is the problem the issue starts from |
| Ids derived from a hash of the address or name | A re-addressed controller or a renamed point would change id |
| A repository as the authority, with the node following it | See “Why the store and not the files is the authority” |
| YAML for the site directory | Scalars that read two ways, and several ways to write the same document, which defeats a deterministic export |
| One file for the whole site | Every change collides in review, and a diff of 20,000 points is unreadable |
| Secrets inside the text export, encrypted in place | One leaked key exposes every clone of the repository. References keep the export harmless |
| Automatic rollback when a subsystem fails to apply | The node would be changing configuration on its own. Earlier decisions keep rollback a person’s act, except where access itself is at risk |
| A bundle the node can decrypt by itself | Convenient for restore tests, and it puts the key beside the data it protects |
| A vendor recovery account or master code | It is a back door, and it fails the security administrator’s first question |
| Keeping every older store layout readable | A dual-read path in a node that commands equipment doubles what must be tested. One forward conversion at update is narrower |
| A signing hub and signed configuration chains | Belongs to the reserved portfolio services, as the review of earlier work already concluded |

## Follow-up work

Implementation issues are cut only after the owner’s answers. Expected, by milestone:

- `v0.1`: the id type and prefix register, used first by the point table (AIO-67); the small node settings file and its check (AIO-73).
- `v0.2`: site revisions for all sections; the site directory with export, plan, apply and the round-trip test; the audit envelope; drift findings.
- `v0.4` (Serve, where the listener opens, as the milestones re-cut on 2026-12-20 place it; it was `v0.2` and then `v0.3` before): first boot, local accounts and sessions (AIO-112), invite codes (AIO-1245) and the sign-in pages (AIO-1246; both added by the owner on 2026-12-24); grants, roles, the rights register and the one decision function on Cedar, with fresh sign-in (AIO-113, added by owner decision of 2026-12-19: roles ship with sign-in). The settings that change how people reach the node are shown, and cannot be changed yet (AIO-552). A part that hangs with an earlier change holds up no later publish (AIO-1116).
- `v0.5.2`: a full bundle with the recovery key, made from the command line with the node running or stopped, and restored from there (AIO-1159), with layout number 1 in its head and the digest check of the number at open (“When store conversions begin”).
- `v0.6`: the marks of the box in the store, and the start in another box that waits for a person (AIO-1275).
- `v0.7`: the confirm window, with the reverse change (AIO-1112), the undo at a start (AIO-1113), and who may confirm, the new session through the changed path and the setting (AIO-470). From then on those settings can be changed.
- `v0.11`: agent principals, sponsors and tokens.
- `v0.12`: the rest of the bundle and of restore, the shared preflight, and the conversion machinery: the chain, the fixture sites and layout number 2, with the first conversion, that of a v0.5.2 site (AIO-1167).
- `v0.17`: OpenID Connect sign-in and linking (AIO-469), the provider sign-in limit (AIO-269) and roles from a provider group (AIO-953).

Handoffs to other notes: which fields are operated (AIO-56 schedules, AIO-10 alarms, AIO-55 histories, AIO-16 fault rule settings); the configuration epoch mark on a point’s history (AIO-55); how an agent client obtains its token and the `/api/v0` path (AIO-18); drift findings as an alarm source (AIO-10); delivery and signing of updates and the handling of key material (the platform security and node lifecycle notes, which are not yet opened).

## Amendments after the cross-feature reviews

Made on 2026-12-19, in place in the text above, by owner decision (fold the review corrections into the accepted notes). Sources: the command and safety review (C, T), the data flow review (DF) and the loose ends doc. No owner decision of this note was changed.

1. “A new role” is removed from the Additive class; any grant, role or allow list entry is Authority, which only a person publishes (C5; AIO-110).
2. A standalone agent publishes only inside its own grants, and only label and additive changes (C6; AIO-114). Since 2026-12-24 also a shadow run of its own draft, under a grant (AIO-157).
3. Agent publishing can reach the field, since enabling a point is additive; the read budget bounds it and a site may switch agent publishing off (T2).
4. The configured or operated assignment is recorded across the notes, and the services section row says which is which (DF14, T3; AIO-110).
5. The prefix register gains the missing kinds before v0.2; pt\_ is minted at import and enable is a flag; a series is the point id plus its epoch (DF4; AIO-109).
6. The one audit trail is the one journal in a bottom crate, written in the same transaction as every change (DF17, decided; AIO-79).
7. The store is the node store, one SQLite file for configuration, ledger and journal; history is kept apart (loose ends; AIO-180).
8. The bottom crate is `kelva-base` (owner decision, 2026-12-19). It sits below every other node crate and depends on none of them. It holds the entity id type and the prefix register first (AIO-109), then the clock port (AIO-244) and the journal (AIO-79).
9. The prefix register gains `pf_` for a fact of the site model, from its proposal on, and `pr_` takes the API note as its source: it names the proposal there, not a proposed fact (design lead, 2026-12-19; AIO-109, AIO-18).
10. The permission engine is Cedar (owner decision, 2026-12-20, after the trial in AIO-59). “The permission engine: Cedar” under roles and grants says how the node uses it (AIO-113).
11. Settings and rights (owner decisions, 2026-12-20, AIO-548): one settings register and one rights register; box settings live in the store; the `node` section becomes `settings`; rights gain Change settings per group and Administer node; site-defined roles ship in the first release. [settings-and-rights.md](settings-and-rights.md) holds the detail and the acceptance cases that follow this note’s.
12. Certificates and keys (owner decisions, 2026-12-20; AIO-576; [certificates-and-keys.md](certificates-and-keys.md)): bundles go only to age's hybrid post-quantum recipient and the recovery key is a post-quantum identity; the prefix register gains `ky_` and `ce_`; the rights gain Manage certificates, held by the Administrator starter role.
13. Three starter roles join, Security administrator, Owner and Analyst. The register gains End access, End outside access, Accept handover, Export site configuration, Case triage, Fault work, Energy work and the rights other notes used without declaring them, and the stop switch right is split per switch (owner decisions, 2026-12-21; AIO-551, AIO-720, AIO-908; [settings-and-rights.md](settings-and-rights.md)).
14. Company sign-in (owner decisions, 2026-12-21; AIO-469, AIO-269, AIO-953): a provider's group or application role may give a role that holds none of the rights the register gives to the Administrator alone; a linked local password works only within 30 days of the last sign-in through the provider; and on an owner-held site the last administrator who can sign in with a password alone is always an owner administrator, so an integrator's access can always be ended. An act by an outside party must also leave an owner administrator who can sign in by any road, as before. The bounds, linking by the person alone, the way the days are counted, the one-way rule on marks and the rule that a copied role does not give back what the owner's side ended are design-lead calls.
15. One sign-in design (owner decisions, 2026-12-24; AIO-1238): proofs as typed rows on one account and a session that lists them, invite codes in place of a password that somebody else sets, and the sign-in pages, all at v0.4; a passkey for each node and none shared under a parent domain; one first passkey from outside, allowed on site by the person or by a marked invite code; sign-in through a provider stays at v0.17. Passkeys, which this note left for later, have their release.

## Sources, and what was not checked

Read for this note:

- The accepted notes: [command authority](command-authority.md), [site model](site-model.md), [sequence deployment](sequence-deployment.md), [runtime host](runtime-host.md), [driver binding](driver-binding.md), and the first release plan.
- The ideas carried over from earlier work: plan, apply and confirm with self-revert; the setup window; the node stamping identity; no token forwarding; no hidden administrator; dated project grants.
- The personas and stories (S04, S18, S30, S31, S32) and the feature map (FS-19, FS-23, FS-24, FS-28).
- The engine at commit `a6f44d6f`: its agent guide, the facade contract’s identity glossary and compatibility descriptor. The library at `15707e3`: the data package’s exported pins. The node repository at its scaffold commit.
- For the marks of a box, on 2026-12-26: a user's report that a virtual machine [exported and imported in Hyper-V](https://learn.microsoft.com/en-us/answers/questions/2191650/export-and-import-virtual-machines-have-identical) kept its UUID and serial number and got a new adapter address; when [Hyper-V makes a new dynamic address](https://learn.microsoft.com/en-us/archive/blogs/virtual_pc_guy/hyper-v-and-dynamic-mac-address-regeneration); a user's report that [a clone in Proxmox VE](https://forum.proxmox.com/threads/clone-vm-without-changing-the-uuid.184158/) gets a new UUID; and what the kernel says of [an adapter's address](https://kernel.org/doc/Documentation/ABI/testing/sysfs-class-net).
- crates.io on 2026-12-19, for versions only: `cedar-policy` 4.16.0, `age` 0.13.0, `openidconnect` 4.1.0, `argon2` 0.6.0, `ulid` 3.0.0, `samael` 0.0.22.

Not checked:

- The rules for two nodes of one site were run through models of the design and of its review: every order of start, stop, copy, cut cable and confirmation, with one network and with two, and the two questions of a start in real seconds, with delays of up to 3 seconds and lost packets. They found no way to two commanding nodes beside those that the note names. Single claims, the limit of 16, the 7 days, forged senders and the window of an update were not in them.
- The marks of a box were read in one virtual machine only, and there just the adapters: the one real adapter says that its address is permanent, the virtual ones have no device. No clone, moved disk or second box was tried. That a start after a reboot releases claims it cannot time was read in the code.
- No crate named here was built or tried. The `age` and `openidconnect` choices are candidates. On 2026-12-23 `cargo deny` refused `openidconnect` 4.1.0, because it brings `rsa` 0.9.10 (RUSTSEC-2023-0071). `rsa` 0.10.0 has the fix. It also brings `chrono`, which is unmaintained and has no fixed version (RUSTSEC-2026-0543); `oauth2` 5.0.0 brings it too. The gate reports that only for a crate that ours name directly. AIO-469 checks both again at v0.17, and if no release has dropped `chrono` by then it says so before it takes the crate.
- The statement that `samael` needs a C XML signature library is from memory of its documentation, not from a build.
- How large a site directory and a bundle are for a real site, and how long an export, a plan and a store copy take on the target hardware.
- Whether SQLite’s online backup holds up under the node’s write load.
- How the protocol stacks take certificates and keys.
- How existing BMS products handle backups and passphrases is described from the owner’s issue text and general knowledge, not from a source read for this note.
- The Cedar trial ran on an x86\_64 cloud core and an aarch64 cross build. Decision times on the edge hardware class were not measured.
