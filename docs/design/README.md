# Design notes

The accepted design notes for the site node live here and are the source: an amendment is a pull
request that edits the note, and the Linear issue links the file. A new note is one page per topic,
opened as a pull request by the design lead and merged before the work that needs it is built.

The first twenty notes were exported on 2026-12-19 from the documents in which they were written
and accepted. The originals stay with the design lead and still hold the diagrams the export left
out. So do the other documents the notes name, such as the reviews and the platform outline. Where
two notes disagree, the later accepted one wins. A decision is in force when it stands here or in the
text of its issue, not in a comment.

**Milestone names.** On 2026-12-20 the owner replaced the six milestones with ten: v0.1 Thin slice,
v0.2 Collect, v0.3 Watch, v0.4 Command, v0.5 Commission, v0.6 Operate, v0.7 Notify, v0.8 Sequences,
v0.9 Agents and v0.10 First release. The notes were converted the same day: the old v0.2 Watch
became v0.2 Collect (storage, the model, drivers, runtime, first boot and sign-in) or v0.3 Watch
(services, the API and pages), the old v0.3 Command became v0.4 Command (v0.5 Commission in the
commissioning note, v0.7 Notify for routes and shelving), and the old v0.4 Sequences, v0.5 Agents
and v0.6 First release, the pilot, became v0.8, v0.9 and v0.10. Where a note's milestone for a
piece of work differs from its issue's milestone in Linear, the issue's milestone wins.

| Note | Issue | Crates and lanes |
| --- | --- | --- |
| [AI-optional control](ai-optional-control.md) | AIO-6 | every lane: AI is a client, never in the loop |
| [Runtime host](runtime-host.md) | AIO-7 | `kelva-runtime` (`kelva-control`) |
| [Driver binding](driver-binding.md) | AIO-8 | `kelva-drivers`, `kelva-points` (`kelva-field`) |
| [Site model](site-model.md) | AIO-9, AIO-61 | `kelva-model` (`kelva-model`) |
| [Alarms and events](alarms-events.md) | AIO-10 | `kelva-alarms` (`kelva-services`) |
| [Command authority](command-authority.md) | AIO-15 | `kelva-points` (`kelva-command`) |
| [Fault detection](fault-detection.md) | AIO-16 | `kelva-faults` (`kelva-control`) |
| [Configuration and identity](configuration-identity.md) | AIO-17 | `kelva-base` (ids), `kelva-node` (`kelva-platform`) |
| [API and agent interface](api-agent-interface.md) | AIO-18 | `kelva-api` (`kelva-api`) |
| [Running beside an existing building management system](bms-coexistence.md) | AIO-19 | drivers, command authority, runtime |
| [Sequence deployment](sequence-deployment.md) | AIO-31 | `kelva-runtime` (`kelva-control`) |
| [Histories and trends](histories.md) | AIO-55, AIO-62 | `kelva-history` (`kelva-services`) |
| [Schedules and calendars](schedules-calendars.md) | AIO-56 | `kelva-schedules` (`kelva-services`) |
| [Demand response and the demand state](demand-response.md) | AIO-58 | demand services (`kelva-services`) |
| [Operator workspace](operator-workspace.md) | AIO-175 | `web/` (`kelva-web`) |
| [Workspace theme](workspace-theme.md) | AIO-175 | `web/`, `guide/` (`kelva-web`) |
| [Engineering and commissioning workspace](engineering-commissioning.md) | AIO-176 | `web/`, commissioning services, the `kelva` tool |
| [Node lifecycle and platform security](node-lifecycle-security.md) | AIO-177 | `kelva-node`, packaging, CI (`kelva-platform`) |
| [Certificates, keys and post-quantum readiness](certificates-and-keys.md) | AIO-576 | `kelva-base` (key register ids), `kelva-node` (crypto policy, key register, `kelva authority`), `kelva-drivers` (BACnet/SC certificates), `web/` (`kelva-platform`) |
| [Common driver model and data paths](driver-model.md) | none | `kelva-drivers` (`kelva-field`) |
| [Integrator troubleshooting toolbox](troubleshooting-toolbox.md) | none | driver diagnose half, `web/`, the `kelva` tool |
| [Metering, energy and emissions](metering-energy-emissions.md) | AIO-334 | energy services (`kelva-services`) |
| [Simulation bench](simulation-bench.md) | AIO-212 | the bench (`kelva-field`, `kelva-control`) |
| [Data schema and service patterns](data-and-service-patterns.md) | AIO-446 | every crate: record kinds, ids, the node store, the journal envelope, the term ledger |
| [Threat model and security test plan](threat-model.md) | AIO-409 | every crate, the workspace, the bench, the guide and the gate: findings F1 to F10, suites S1 to S12, release gates |
| [Performance budget per hardware class](performance-budget.md) | AIO-393 | every crate's memory, flash writes and timing; the bench's budget runs (`kelva-field`, `kelva-control`) |
| [Units, locale and time](units-locale-time.md) | AIO-408 | `kelva-points` (unit register), `kelva-base` (clock port), `kelva-api` (units on values), `kelva-schedules` and `kelva-history` (zone rules), `web/` (locale) |
| [Haxall as a Haystack test server for the bench](haxall-bench.md) | AIO-422 to AIO-425 | the bench's Haystack lane (`kelva-field`) |
| [Terminal screens in the kelva tool](terminal-screens.md) | AIO-388 | `kelva-cli` behind the `tui` feature (`kelva-platform`) |
| [Alarm handling and its workflows](alarm-handling.md) | AIO-438 | `kelva-alarms` (`kelva-services`), the alarm pages in `web/` |
| [Notifications and escalation](notifications-escalation.md) | AIO-426 | the notification module in `kelva-alarms`, web push in `web/`, the outbox |
