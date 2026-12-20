# Design notes

The accepted design notes for the site node live here and are the source: an amendment is a pull
request that edits the note, and the Linear issue links the file. A new note is one page per topic,
opened as a pull request by the design lead and merged before the work that needs it is built.

The first twenty notes were exported on 2026-12-19 from the documents in which they were written
and accepted. The originals stay with the design lead and still hold the diagrams the export left
out. So do the other documents the notes name, such as the reviews and the platform outline. Where
two notes disagree, the later accepted one wins. A decision is in force when it stands here or in the
text of its issue, not in a comment.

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
| [Common driver model and data paths](driver-model.md) | none | `kelva-drivers` (`kelva-field`) |
| [Integrator troubleshooting toolbox](troubleshooting-toolbox.md) | none | driver diagnose half, `web/`, the `kelva` tool |
| [Metering, energy and emissions](metering-energy-emissions.md) | AIO-334 | energy services (`kelva-services`) |
| [Simulation bench](simulation-bench.md) | AIO-212 | the bench (`kelva-field`, `kelva-control`) |
| [Units, locale and time](units-locale-time.md) | AIO-408 | `kelva-points` (unit register), `kelva-base` (clock port), `kelva-api` (units on values), `kelva-schedules` and `kelva-history` (zone rules), `web/` (locale) |
