# Design notes

The design notes say how the site node works and why. This is the list of them; the notes themselves
are pages in Linear, where the design lead keeps them (owner, 2026-12-27). Each has a short name, which
stands behind its title below and in the first line of its page. A mention of
`docs/design/<name>.md`, or of `<name>.md` in a path rule, in a crate, an issue or an older pull request,
means the note with that short name.

What the notes said at v0.2.0 is public, with the notes as files:
[`docs/design/` at v0.2.0](https://github.com/jscott3201/kelva-bms/tree/v0.2.0/docs/design). What the
node does today is in the [user guide](https://jscott3201.github.io/kelva-bms/).

Two things that are not notes are still files here: [`fault-gates.json`](fault-gates.json) and
[`workspace-theme/`](workspace-theme/).

Know what each note under [Start here](#start-here) settles before a first change anywhere, since
they hold for every crate, and read the sections your issue touches. Then read the notes of the
layer you touch. The layers follow the dependency stack in [`AGENTS.md`](../../AGENTS.md), from the
bottom crate up, and each names its path rule in [`.claude/rules/`](../../.claude/rules/), which
restates its notes and loads when you touch those paths. Where a rule and its note disagree, the
note wins and the rule is corrected; until the change is built, `AGENTS.md`, "The lead and its
specialists", says which one holds. Where two notes disagree, the later accepted one wins ([How the
notes are kept](#how-the-notes-are-kept)).

## Start here

Notes that hold for every crate. The path rules [`data.md`](../../.claude/rules/data.md) and
[`security.md`](../../.claude/rules/security.md) load for every crate and restate four of them:
data and service patterns, configuration and identity, the threat model and remote administration. The rules of the
layers restate the parts of the others that bind them.

| Note | Issue | What it settles |
| --- | --- | --- |
| AI-optional control (`ai-optional-control`) | AIO-6 | AI is an optional client of the node, never part of the control loop: every building runs, alarms and is fully operable with AI off |
| Data schema and service patterns (`data-and-service-patterns`) | AIO-446 | Where data lives and how it is kept: record kinds, ids, the node store's conventions, the journal envelope, the service patterns and the term ledger |
| Configuration and identity (`configuration-identity`) | AIO-17 | One revisioned site configuration in the node's store, ids that never change, and the files, the backup bundle and the running node checked against each other by digest |
| Settings and rights (`settings-and-rights`) | AIO-548 | One settings register and one rights register declared in code: every tunable's default, bounds, safer direction and scopes; who changes each settings group; which rights an agent may never hold; how settings meet Cedar |
| Threat model and security test plan (`threat-model`) | AIO-409 | Who attacks the node and how, the findings (F), the test suites (S), and the security gate each milestone must pass |
| Performance budget per hardware class (`performance-budget`) | AIO-393 | What the node must carry on three classes of hardware (memory, flash writes, timing) and what the bench proves before each milestone tag |
| Units, locale and time (`units-locale-time`) | AIO-408 | Values kept in the point's own unit and times as UTC instants, converted only where a person or a caller reads them; the clocks and lost time |
| Remote administration (`remote-administration`) | AIO-560 | How the node tells remote from local: origin remote for every road from outside (a remote interface, declared remote ranges, the site link), decided per request; the remote flag, access windows and the remote ceiling with its fixed floors; identity providers marked by party; passkeys; the toolbox write mode and BACnet routing sessions |

## Platform: `kelva-base`, `kelva-node`, `kelva-cli`

Path rules: [`base.md`](../../.claude/rules/base.md) for all three crates,
[`node.md`](../../.claude/rules/node.md) and [`cli.md`](../../.claude/rules/cli.md) for their own, and
[`tooling.md`](../../.claude/rules/tooling.md) for the gate, CI and the workspace manifests.
Configuration and identity, under Start here, is this layer's note too.

| Note | Issue | What it settles |
| --- | --- | --- |
| Node lifecycle and platform security (`node-lifecycle-security`) | AIO-177 | The node as one Linux service with one HTTPS listener and the BACnet port; only builds the project signed install, each proven on the box beside the running build before it takes over and stepped back on its own only inside a short health window; backup, restore and hardening |
| The node updater (`node-updater`) | AIO-546 | The one root helper outside the node process: it alone installs builds, switches, returns from a failed health window and swaps a store, acting only on its own copies and records, crash-safe at every step |
| Certificates, keys and post-quantum readiness (`certificates-and-keys`) | AIO-576 | Hybrid post-quantum key exchange on every TLS surface, backup bundles to a post-quantum recipient, the offline site authority with separate listener and BACnet/SC issuing CAs, the dual signing pair, certificate lives and revocation lists, the key register and the Manage certificates right |
| Releases, channels and choosing a version (`releases-and-channels`) | AIO-273 | The release workflow, the one signed manifest and its exact identity check, the signed release index with an expiry, the `stable` and `candidate` channels, choosing a version at first install with the laptop tool, Sigstore's root kept current through update files, and the update screens on the web, the `kelva` tool and the console |
| Terminal screens in the kelva tool (`terminal-screens`) | AIO-388 | Where terminal screens fit in the `kelva` tool (setup, the console, `diag watch`), behind its `tui` feature |
| Certificate setup and renewal tooling (`certificate-tooling`) | AIO-785 | A certificate source per purpose, the node as an ACME client for its listener, named crypto profiles that align post-quantum settings across sites, the `kelva authority` console with renewal rounds, and the certificates step, pane, doctor and trust kit |
| Supervision, restart and recovery (`supervision-recovery`) | AIO-537 | Every running part is a supervised child of class core, service or job: a service restarts in place and, but for the API and the log writer, is parked past its limit while the core runs on, a frozen service runtime is replaced and never stops automation, a core fault restarts the process with its claims kept, and a crash loop ends in a restricted start that stops automation and releases first |
| Logging across the node (`logging`) | AIO-796 | One node log with its own bounded store on the box and warnings in the system journal; every log event declared in a register with classed fields; levels as scoped settings, timed raises and a flight recorder written only on triggers; OpenTelemetry and syslog destinations through the egress guard reading the store by cursor, and a security copy of chosen journal kinds |
| The site link (`site-link`) | AIO-51 | An outbound connection to a paired relay, or to two that its operator signed for, that carries end-to-end TLS sessions to the node's own listener, with no VPN and no inbound port; data leaves by cursor reads, except the log and archive copies, which push; control enters through command authority; v0.13 Link, straight after v0.12, a read-only step for services first |
| The BACnet/SC integration hub (`sc-integration-hub`) | AIO-786 | After the first release, an SC network may host a small hub on the field interface that admits only enrolled peers, such as a BMS, enrolled by UUID, VMACs and leaf digests; the site's SC hub for field controllers waits for the standby pair |

Also read: Engineering and commissioning (`engineering-commissioning`) for the `kelva` tool's site
commands, and the troubleshooting toolbox (`troubleshooting-toolbox`) for its diagnose commands.

## Field: `kelva-drivers`

Path rule: [`drivers.md`](../../.claude/rules/drivers.md).

| Note | Issue | What it settles |
| --- | --- | --- |
| Driver binding (`driver-binding`) | AIO-8 | Finding devices, importing their points, keeping a value and a quality for each point, and carrying out the writes command authority approves |
| Driver plugins (`driver-plugins`) | AIO-8 | Most additions are data or API clients; a driver by an outside author is one signed WebAssembly file with one step function, in a locked process beside the node, behind a frame gate in the node, read only at first; the loader has no date and ships on exit tests |
| Common driver model and data paths (`driver-model`) | none | One intake for every value, one command path for every change to equipment and one outbox for every delivery the node pushes, beside served reads and the two cursor exporters, so a new protocol follows the same driver contract |
| Running beside an existing building management system (`bms-coexistence`) | AIO-19 | How the node arrives second beside a BACnet or Haystack compatible BMS: another client on the same controllers, never a module inside it, in stages from survey to handover unit by unit |
| Integrator troubleshooting toolbox (`troubleshooting-toolbox`) | none | Diagnostics built into the node on the drivers it already runs, instead of a second BACnet tool on the same box |
| A read-only SNMP driver (`snmp-driver`) | AIO-812 | UPS, PDU and cooling units read over SNMP after the Modbus driver: polling only, no SET anywhere, OID maps as device profiles, and a notification listener that is off by default and only hints to poll |

## Points and command: `kelva-points`

Path rule: [`points.md`](../../.claude/rules/points.md).

| Note | Issue | What it settles |
| --- | --- | --- |
| Command authority (`command-authority`) | AIO-15 | Every write to equipment goes through one service that checks the right and the bounds and records the intent before a driver touches a device: levels, leases, release and the stop switches |
| After-hours requests (`after-hours-requests`) | AIO-159 | What a tenant app's request for air outside working hours commands (occupied, on the space and its air handler), the order and limit of a start, booking ahead, limits, who may end one, restarts, restores and lost links, the closed lists of statuses and causes, and what a request keeps after 13 months |

Also read: Driver binding (`driver-binding`) for how a driver carries out an approved write, and
running beside a BMS (`bms-coexistence`) for who owns each write while both systems run.

## Site model: `kelva-model`

Path rule: [`model.md`](../../.claude/rules/model.md).

| Note | Issue | What it settles |
| --- | --- | --- |
| Site model (`site-model`) | AIO-9, AIO-61 | The node's record of what the building is (spaces, equipment, points and how they relate): typed tables, a site’s own types and declared tags, tenants with dates, drafts, published revisions, the generated graph and binder requests |
| Photos, documents and other attached files (`file-store`) | AIO-979, AIO-980 | One file store on the node: bytes named by digest, an attachment that names its record, images made again in the limited child process, PDFs never opened, its own size limit, and a removal that leaves a trace |

## Runtime and control: `kelva-runtime`, `kelva-faults`

Path rule: [`runtime.md`](../../.claude/rules/runtime.md), which also covers `ENGINE_PIN`.

| Note | Issue | What it settles |
| --- | --- | --- |
| Runtime host (`runtime-host`) | AIO-7 | Everything the engine leaves to its host: when each program runs, what it is fed, where its results go, frame continuity, lost time and snapshots |
| Sequence deployment (`sequence-deployment`) | AIO-31 | Every sequence and fault rule as a program: an immutable revision with an immutable binding, deployed in shadow or active, promoted and rolled back on evidence from the bench |
| Fault detection (`fault-detection`) | AIO-16 | The library's fault rules turned into findings and cases a person can act on, with gates and no rule logic of its own; the suggested gates are [`fault-gates.json`](fault-gates.json) |

Also read: running beside a BMS (`bms-coexistence`) for shadow runs against equipment the BMS
still commands, and handover unit by unit.

## Site services: alarms, history, schedules, demand and energy

Path rule: [`services.md`](../../.claude/rules/services.md). Its paths cover the alarm, history and
schedule crates; the demand and energy crates join it when they exist.

| Note | Issue | What it settles |
| --- | --- | --- |
| Alarms and events (`alarms-events`) | AIO-10 | One alarm record per source and condition, its lifecycle, and the node's one append-only journal; an alarm is something a person must act on within a day |
| Alarm handling and its workflows (`alarm-handling`) | AIO-438 | The daily work on alarms: acknowledging, owning and passing on, shelving and suppression, shift handover, alarm metrics, field alarm sources and agent triage within bounds |
| Notifications and escalation (`notifications-escalation`) | AIO-426 | Who is told, on which channel and when: routes, escalation, quiet hours and digests, delivery and receipts, and the role of last resort, all on one node with no cloud |
| Histories and trends (`histories`) | AIO-55, AIO-62 | Series, samples and gaps; collection, the hot store and sealed files, reads, export, backfill, retention, and history as replay frames |
| Schedules and calendars (`schedules-calendars`) | AIO-56 | The schedule model and its time rules, BACnet's date and schedule types at full fidelity, following schedules (site, building, zone), the three time shapes across the node (state schedule, window, job), what a schedule produces, after-hours use records, assignment by site model query, and BACnet Schedule and Calendar objects |
| Occupant events, reports, the staff page and the space read (`occupant-services`) | AIO-960, AIO-961, AIO-962, AIO-963 | What a tenant app hears about its own requests, the report type and the comfort call record, where staff work through both, and the one answer an app may read about a space |
| Demand response and the demand state (`demand-response`) | AIO-58 | One demand state per demand group from every demand signal, turned into setpoint shifts by verified library sequences; the `kelva-demand` crate, OpenADR 3 and the event report |
| Metering, energy and emissions (`metering-energy-emissions`) | AIO-334 | Energy as a ledger: trusted meter intervals, energy by meter, building and use, and emissions from published factor sets stamped with their edition |
| Energy baselines and savings (`energy-baselines`) | AIO-930 | What a change to the building saved: one published regression on outdoor temperature, a range on every result, a locked baseline, adjustments a person records, and the import of utility files and bills; built at v0.14 Savings, after v0.13 Link |

## API and agents: `kelva-api`

Path rule: [`api.md`](../../.claude/rules/api.md).

| Note | Issue | What it settles |
| --- | --- | --- |
| API and agent interface (`api-agent-interface`) | AIO-18 | One API (HTTP and JSON, an OpenAPI document and one event stream) with every operation defined once in a typed catalog, so a call has one schema, one permission check and one audit record whoever makes it |
| Agent experience and the MCP surface (`agent-experience`) | AIO-569 | The four doors (HTTP, MCP, the `kelva` tool, the assistant), how agent hosts sign in and reach `/mcp`, tool rules 11 to 18, the specialist roles and the checks that keep AI-off parity |
| The agent tool set (`agent-tools`) | AIO-932 | The agent tools and what is not for agents, one road for every change, shadow runs of an agent's own drafts, what an agent can watch, renewing a lease, limits on proposals, and one job record for long work |
| How the assistant runs beside the node (`assistant-process`) | AIO-779 | The assistant on the node box only, reaching the node on the agent socket with road-bound tokens, its unit and secrets, how it parks when AI is off, and how the updater installs its build at the node's version; no QUIC between the two |
| The assistant comes to the operator (`assistant-and-operator`) | AIO-1253 | What the assistant finds and proposes as rows on Now, what it will look at again, the two set times of a day, the four reasons and the limits for interrupting a person, and the line between Alarm watch and Front desk |

## Workspace and tools: `web/`, `guide/`, the `kelva` tool

Path rule: [`web.md`](../../.claude/rules/web.md); the `kelva` tool's commands fall under
[`cli.md`](../../.claude/rules/cli.md).

| Note | Issue | What it settles |
| --- | --- | --- |
| Operator workspace (`operator-workspace`) | AIO-175 | One web application served by the node that shows the building by place and puts what needs a person first, built from six shared parts |
| Live equipment views (`equipment-views`) | AIO-242, AIO-776 | The picture that leads an equipment page: parts defined once by Brick class and drawn flat or in 3D, what a reading may move or colour, the part kit, and the tablet test that decides on 3D |
| Workspace theme (`workspace-theme`) | AIO-175 | The workspace's look (colours, type, spacing and the parts every page is built from) and how `web/` builds it; the theme's files are in [`workspace-theme/`](workspace-theme/) |
| Engineering and commissioning workspace (`engineering-commissioning`) | AIO-176 | Commissioning as one job per site that ends in a handover the owner accepts: point checkout, functional tests, a readiness board and the handover package |
| A field device from discovery to running (`device-onboarding`) | AIO-871 | One path for a field device in thirteen stages, each ending in a record the node already keeps; the computed onboarding strip, the guided "Add a device" flow, classification from v0.5.1, and point tagging with AI off and AI on with the agent's five tools |
| Graph views across the workspace (`graph-views`) | AIO-258 | One graph component with edit, live, diff and replay modes; only a program is edited on it, every other graph is generated and read-only, and no canvas writes to equipment; the fault case "Why" tab and the point lineage tab |
| Engineering workflows (`engineering-workflows`) | AIO-1067 | The work around the drawing, from written sequence to daily use: values for each unit, commissioning findings closed by a retest, checks on a drawing, the written sequence, two revisions compared, replay kept as a test, patterns, one confirmation rolled out unit by unit, the logic sheet, the trend review |

Also read: Alarm handling (`alarm-handling`) for the alarm pages,
notifications and escalation (`notifications-escalation`) for web push, and the
troubleshooting toolbox (`troubleshooting-toolbox`) for its pages.

## Simulation bench: `bench/`

Path rule: [`bench.md`](../../.claude/rules/bench.md).

| Note | Issue | What it settles |
| --- | --- | --- |
| Simulation bench (`simulation-bench`) | AIO-212 | How every release is proven without a building: the two plants, the adapter and the devices, the gate plant's physics, fault injection and simulated time |
| The building simulator (`building-simulator`) | AIO-1137 to AIO-1143 | One public program that serves a whole building of BACnet devices from recorded Parquet files, a plant model or a load generator; what a write does to a recorded point; open data sets and their licences; a simulated year |
| Haxall as a Haystack test server for the bench (`haxall-bench`) | AIO-422 to AIO-425 | A pinned Haystack server as the nightly interop target and conformance oracle for the Haystack driver, never a dependency |

## How the notes are kept

- **Precedence.** Where two notes disagree, the later accepted one wins. Of two that were accepted on the
  same day, the one that was merged or put on its page later wins. A note's status line says
  when it was accepted, and its "Since acceptance" paragraph or amendments section says what
  changed since and on whose decision. A decision is in force when it stands in a note or in the
  text of its issue, not in a comment.
- **Decisions and questions.** An owner decision names who decided and when. An open question is
  marked open, and work that depends on it waits for the answer.
- **A change of a note** is made on its page by the design lead, in every passage it touches and in the
  other notes that it touches, after a review by somebody who did not write it. A rule about time,
  recovery, rights or stored data also gets an independent reader
  ([`docs/agents/README.md`](../agents/README.md), "The lead"). A last section or a line on the page with
  its date and time in UTC says what changed and on whose decision.
- **A path rule follows with the code.** Its new words stand in the issue that builds the thing, and
  the pull request of that issue changes the rule. A correction that builds nothing, of a path
  rule, of this list, of `fault-gates.json` or of `workspace-theme/`, goes in a pull request of the design
  lead, and is reviewed like any other.
- **A new note** is named for its subject, never an issue number. It gets a row in its layer's
  table here, or under Start here when it holds for every crate, in the first pull request that builds
  from it, and that layer's path rule names it as a source. The hygiene gate refuses a mention of a
  note that is not in this list ([`scripts/check-design-index.py`](../../scripts/check-design-index.py)).
- **No stated totals.** A note points at a list and does not say how long it is: two changes
  at once would each count from the same base. A number that names one entry, such as a case, is
  fine.
- **Path rules stay short.** A rule in `.claude/rules/` holds what binds code that exists, or code
  that the next releases add, in at most 12 KiB, which the same script checks. The detail of a later
  release waits in its note, and a rule that leaves such detail out ends with a table that names the
  release and the note. It moves into the rule with the code of that release.
- **Wording.** Rules 13 and 14 of `AGENTS.md` apply: a general term rather than another company's
  product name, and never text from a licensed standard.
- **Where they came from.** The first twenty notes were exported on 2026-12-19 from the documents
  in which they were written and accepted. The originals stay with the design lead, and so do the
  other documents the notes name, such as the reviews and the platform outline. The originals still
  hold the diagrams the export left out; in a note, a line in italics marks where each one stands.

**Milestone names.** The releases were re-cut twice on 2026-12-20. First the owner replaced the six
milestones with ten: v0.1 Thin slice, v0.2 Collect, v0.3 Watch, v0.4 Command, v0.5 Commission, v0.6
Operate, v0.7 Notify, v0.8 Sequences, v0.9 Agents and v0.10 First release. The notes were converted
the same day: the old v0.2 Watch became v0.2 Collect (storage, the model, drivers, runtime) or v0.3
Watch (services, the API and pages, first boot and sign-in), the old v0.3 Command became v0.4 Command
(v0.5 Commission in the commissioning note, v0.7 Notify for routes and shelving), and the old v0.4
Sequences, v0.5 Agents and v0.6 First release, the pilot, became v0.8, v0.9 and v0.10. Then the owner
replaced the ten with twelve: v0.1 Thin slice, v0.2 Core, v0.3 Collect, v0.4 Serve, v0.5 Watch, v0.6
Command, v0.7 Commission, v0.8 Operate, v0.9 Notify, v0.10 Sequences, v0.11 Agents and v0.12 First
release, the pilot. The ten-milestone v0.2 Collect became v0.2 Core (the store, the node journal, the
change pipeline and site revisions, clock trust, the runtime host, supervision, fault-rule shedding under overload,
the settings register, the resource meter, the scale bench and the budget runner) or v0.3 Collect
(drivers, BACnet collection, discovery, points and latest values, the site model, the simulated
controllers and node health points). The ten-milestone v0.3 Watch became v0.4 Serve (the operation
catalog and API conventions, principals, accounts, sign-in, rights and roles, the HTTPS listener, the
settings and parts operations, site export, the crypto policy, the key register and the security
gate) or v0.5 Watch (alarms, history reads and export, fault rules and cases, the workspace pages). v0.4 Command to
v0.10 First release each moved up two numbers, to v0.6 Command to v0.12 First release. The notes were
converted the same day; a line that records what was decided under an older name keeps that name.

On 2026-12-22 the owner split the large releases into smaller ones and moved 40 issues past the
pilot. The releases are now v0.1 Thin slice, v0.1.1 Corrections, v0.2 Core, v0.3 Collect, v0.4 Serve,
v0.5 Watch, v0.5.1 Faults, v0.6 Command, v0.7 Diagnose, v0.7.1 Commission, v0.8 Schedules, v0.8.1
Operate, v0.9 Notify, v0.10 Sequences, v0.11 Agents, v0.11.1 Energy, v0.11.2 Harden and v0.12 First
release, the pilot. After it came v0.13 Savings, v0.14 Tenants and v0.15 Integrate, renumbered
on 2026-12-24 (below). The later ones take
minor numbers because the store layout may change only at a minor version once it is frozen.
The notes were converted the same day: every line that says when something ships carries today's name.
A line that records what was decided, amended or first planned keeps the name it had then. Later that
day the owner added v0.10.1 Engineer between v0.10 and v0.11, and the notes were amended with it. On
2026-12-23 the owner took the pilot building out of the plan: v0.12 First release is tagged after the
simulated runs that the performance budget (`performance-budget`) names, and the notes were converted
the same day. So a line with an earlier date may now say "the first candidate of v0.12" where it said
"the pilot" or "the first real site" for the start of the freeze (moved by the design lead), and "after
the first release" where it said "after the pilot". On 2026-12-24 the owner added v0.5.2 Install between
v0.5.1 and v0.6: the node as a package that a person installs beside a building's own system, and that only
reads. It takes a first part of the package, the host firewall, the backup and the guide from v0.12, and the
rest of each stays there. It also gives
the operator of that node one list of alarms and fault cases, and a small comfort call log, both moved up from
v0.8.1 (owner, the same day). The owner decided the same day that such a site keeps everything when it moves
to v0.12: the layout of v0.5.2 is layout number 1, and v0.12 converts it once.
Read a dated line this way:

| A dated line says | The work is now in |
| --- | --- |
| v0.5 Watch | v0.4.2 Workspace (the first pages), v0.4.4 Trends (histories, trends), v0.5 Watch (alarms), v0.5.1 Set up (the device and model review pages), v0.5.2 Faults (fault rules and cases, the demo), or v0.6.2 Developers (the developer preview) |
| v0.7 Commission | v0.7 Diagnose (the part of the toolbox that reads, the `kelva` tool's site commands, the read-only graph canvas), v0.7.1 Commission (the commissioning job, readiness, checkout, the file store), v0.7.2 Toolbox (the part that writes), or v0.7.3 Exchange (what the BMS exports) |
| v0.8 Operate | v0.8 Schedules (schedules, calendars, maintenance and out-of-use marks, manual points), v0.8.1 Operate (the rest of an operator's day), v0.8.2 Records (floor plans, documents, import of histories, reports), v0.5.3 Install (the attention list with fault cases joined, the comfort call log), v0.16 Tenants (occupant requests, after-hours use, tenant records), or v0.17 Integrate (the Haystack and Brick view, settings profiles) |
| v0.10 Sequences, for the drawn editor, replay on the canvas, “Open as blocks” and “How it is meant to run” | v0.10.1 Engineer |
| v0.10 to v0.12, for meters, energy and emissions | v0.11.1 Energy |
| v0.12 First release, for certificates, secrets, passkeys, site-defined roles, audit export, the exposure statement | v0.11.2 Harden, and site-defined roles v0.8.1 Operate |
| v0.12 First release, for the package, the host firewall, the bundle and the install guide | v0.5.3 Install as far as a node that only reads needs them on one version, the rest v0.11.4 Update, and the guide v0.12 |
| v0.12 First release, for BACnet/SC, the offline authority, ACME, sign-in through a provider, routing sessions | v0.17 Integrate |

Where a note's milestone for a piece of work differs from its issue's milestone in Linear, the
issue's milestone wins.

On 2026-12-24 the owner put v0.13 Link, the site link, straight after v0.12, and later that day v0.15 Peak, the
first part of demand response for one building, straight after Savings. The releases after v0.12 are now v0.13 Link,
v0.14 Savings, v0.15 Peak, v0.16 Tenants and v0.17 Integrate. The notes were converted the same day, their dated
lines included: a line about 2026-12-22 that says work moved to v0.14, v0.16 or v0.17 gives the number that the
release has now. Changelog fragments, issues and comments from before keep the number they were written with.

On 2026-12-27, after the review of v0.2 Core, the owner cut v0.3 in two. v0.3 Collect reads the listed devices
of a BACnet network and says how far each value can be trusted. v0.3.1 Model follows it, before v0.4 Serve:
the site model with its drafts, binding by hand (its check, the revision and its basis; its operation comes at
v0.5.1), the exchange log and the point trace, the log store, node health points, the daily check of the
store, and the conformance kit for drivers. (That the exchange log and the conformance kit are in v0.3.1 is
the design lead's placing.) The notes were converted the same day. A line that records what was decided
earlier, and a changelog fragment, may still say v0.3 for work of v0.3.1.

On 2027-01-01 eight pieces moved from v0.3 Collect to v0.3.1 Model: subscriptions for change of value, the need
that a consumer registers, joining a network beside a BMS, following a device that moved to another address, and
what a changed or restarted device does to its points and claims. In v0.3 every point is polled.

The same day the owner made finding devices a release of its own, v0.3.2 Find, after v0.3.1 Model and before
v0.4 Serve: the scan, the inventory of a device, the records of what was found, its review, and device profiles.
Until then a person types the devices and points into the node file. A note, a rule or an issue that puts one of
these at v0.3 or v0.3.1 means v0.3.2.

On 2026-12-27 the owner cut v0.5.1 in two. v0.5.1 Set up has the device and model review pages, drafts, unit
templates and the bulk tools, which were planned for v0.7.1. v0.5.2 Faults has the fault rules and cases,
binding by hand on screen and the demo. The read-only install is now v0.5.3 Install, and its layout is still
number 1. A paragraph above and an issue, a comment or a fragment from before keep the old numbers.

Later that day the owner cut v0.4 to v0.12 into 31 smaller releases. No number got a new meaning. A note, a rule
or an issue that names a release in passing may still name the old one; the table below says where the work is
now.

**The releases of today**

- v0.4 Serve, v0.4.1 Read, v0.4.2 Workspace, v0.4.3 Run, v0.4.4 Trends
- v0.5 Watch, v0.5.1 Set up, v0.5.2 Faults, v0.5.3 Install
- v0.6 Command, v0.6.1 Groups and remote, v0.6.2 Developers
- v0.7 Diagnose, v0.7.1 Commission, v0.7.2 Toolbox, v0.7.3 Exchange
- v0.8 Schedules, v0.8.1 Operate, v0.8.2 Records
- v0.9 Notify, v0.9.1 Work
- v0.10 Sequences, v0.10.1 Engineer, v0.10.2 Extend
- v0.11 Agents, v0.11.1 Energy, v0.11.2 Harden, v0.11.3 Assistant, v0.11.4 Update, v0.11.5 Import
- v0.12 First release

Before them v0.3 Collect, v0.3.1 Model and v0.3.2 Find, after them v0.13 to v0.17.

**Where the work is now**

| Where a page says | It is now |
| --- | --- |
| v0.4 Serve | v0.4 Serve: operations, sign-in, rights, settings, the listener. **v0.4.1 Read:** event stream, paging, search, describe, the why query. **v0.4.3 Run:** parts, logs API, box settings, the site as text files, the egress guard, the security gate (AIO-417) |
| v0.5 Watch | **v0.4.2 Workspace:** the frame, sign-in pages, the generated pages, the browser suite. **v0.4.4 Trends:** histories and trend pages. v0.5 Watch: alarms, Now, the shift note, reports |
| v0.5.2 Faults | v0.5.2 Faults. **v0.5.3 Install:** alarms that controllers raise themselves. **v0.6.2 Developers:** the developer preview, client packages, profile folder (the repository itself is public since 2026-12-23) |
| v0.6 Command | v0.6 Command: one person, one point, on site. **v0.6.1 Groups and remote:** groups, setpoints that stay, values the node owns, the node's BACnet device, remote roads, the budget run |
| v0.7 Diagnose, v0.7.1 Commission | v0.7 reads only. **v0.7.2 Toolbox:** property writes, device actions, backup of a controller. **v0.7.3 Exchange:** export of a BMS as a source, plan import, sheets, site types and tags, RDF export |
| v0.8.1 Operate | v0.8.1 Operate: people, settings, sessions, node page, audit. **v0.8.2 Records:** floor plans, comfort calls as groups, documents, rollups and import of histories, findings and summary reports |
| v0.9 Notify | v0.9 Notify. **v0.9.1 Work:** handover, work items, visits, companies, log destinations |
| v0.10 Sequences | v0.10 Sequences: the way of a sequence into service. **v0.10.2 Extend:** the site's own rules and page templates, tuning, demand groups, drawn and 3D equipment views, outside data |
| v0.11 Agents | v0.11 Agents: agents from outside. **v0.11.3 Assistant:** the assistant, its panel and roles |
| v0.12 First release | **v0.11.4 Update:** the full package, updater, signed releases, bundles, decommissioning. **v0.11.5 Import:** Haystack, back-fill, compaction, the archive. v0.12: handover, guides, time profile, conversion, the first release run |
