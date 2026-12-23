<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/kelva-banner-dark.svg">
  <img alt="" src="docs/images/kelva-banner-light.svg">
</picture>

# Kelva BMS

**Open building automation that works with the controllers you already have.**

Kelva BMS, Kelva for short, is a **site node**: one program, written in Rust, that runs in your building
and supervises the controllers already on its equipment. It is being built to read their points (a point
is one reading or one setting), find faults, run supervisory sequences, and keep the alarms, history and
schedules of the site. The controllers keep running their own loops.

[What it is for](#what-it-is-for) · [How it fits](#how-it-fits-in-a-building) ·
[Writing to equipment](#how-a-write-reaches-equipment) · [Try it](#try-what-runs-today) ·
[Roadmap](#roadmap) · [Contributing](#contributing)

> [!IMPORTANT]
> **Kelva is not ready for a building.** There is no release yet. Today the node reads one BACnet/IP
> device, runs one fault rule and takes commands from programs on its own machine, without sign-in. The
> `kelva` tool only prints new ids. The rest of this page describes what is being built, with the version
> each part is planned for. Its first run in a real building is planned for v0.12, the first release. Nothing is stable before
> 1.0.

## What it is for

| If you | Kelva is being built to | Planned for |
| --- | --- | --- |
| **Run a building** | Show every point with its unit, its age and whether it can be trusted, and the building's alarms and fault cases | v0.5, fault cases v0.5.1 |
| **Integrate building systems** | Scan the building's BACnet network, let you choose the points, and work beside a BACnet or Haystack compatible building management system (BMS) without replacing it | v0.3 over BACnet, v0.12 over Haystack |
| **Look for faults and waste** | Run the open library's HVAC fault rules, each made live after a trial you review, and say *not evaluated* when the data is not good enough to judge | v0.5.1 |
| **Write control sequences** | Run a new sequence in shadow beside the control you have, compare the two, then promote it or roll it back | v0.10 |
| **Write software for buildings** | Offer one HTTP and JSON API with an event stream, which Kelva's own web workspace uses too | v0.1, then every version |
| **Work with AI agents** | Give an agent its own account, limits and audit trail on that same API, off until you turn it on | v0.11 |
| **Account for energy** | Keep 15-minute meter readings, and report the emissions of the fuel burned and the energy bought, from public factors | v0.11.1 |

## How it fits in a building

![The web workspace, your own software and an optional AI agent use one API. The Kelva site node reads the controllers a building already has, and writes to them only through one command path.](docs/images/where-kelva-sits.svg)

The design holds to five rules:

- **Beside your controllers, not instead of them.** Kelva supervises. A valve loop stays in the
  controller that runs it now.
- **Complete without AI.** A person can do every task in the workspace, and no control loop waits for a
  model. What an agent may change has limits, and its writes end by themselves.
- **Complete without the internet.** The node, its web workspace and its help run on site.
- **Honest about bad data.** A value that is stale, bad or missing says so. It is never shown as live,
  and a fault rule that could not run is never shown as healthy.
- **One node, one site.** This repository holds the whole single-site product, under an open licence.

## How a write reaches equipment

A wrong write can damage equipment or hurt someone. So every write, from a person or from software,
takes the same path.

![Four steps: ask, check, record, write. A command that fails a check is refused with the rule that refused it. The command is recorded before anything is sent. The node reads the priority first, writes, and reads back. The result is applied, shadowed, refused or failed.](docs/images/how-a-write-reaches-equipment.svg)

- A point cannot be commanded until you put it on the site's allow list. Before a sequence, a schedule
  or an agent may command it, a person also tests it on site.
- A BACnet point keeps sixteen priorities, and the strongest one in use wins. Automation and agents
  never overwrite a value that another system holds there. Only a person with a specific right can, and
  it is recorded.
- One switch stops all automation, and another stops only the agents.

**One limit to know.** BACnet keeps a written value until something releases it. If the node loses
power or crashes, the values it wrote stay on the controllers until it is back. It then releases every
write whose time has run out. For that reason Kelva is designed to write settings and modes wherever a
controller offers them. Automation and agents may drive a valve or a damper directly only where the
controller can let go on its own, or where you marked the point as safe to hold.

## Try what runs today

You need [rustup](https://rustup.rs), which installs the pinned toolchain. None of this touches a
building.

```bash
git clone https://github.com/jscott3201/kelva-bms.git
cd kelva-bms
cargo run -p kelva-node -- --help        # what the node takes: a file to check, or to run from
cargo run -p kelva-cli -- id new eq      # a new id for a piece of equipment
cargo test -p kelva-bench-device         # a simulated BACnet fan controller, and its tests
```

The node is tested against that simulated controller. It speaks real BACnet, has the sixteen
priorities of a real one, and a test can make it stop answering or lose its replies. To run the node
against it yourself, follow the guide page
[Run the node against the simulated device](guide/src/content/docs/develop/run-the-node-against-the-simulated-device.md).

## Roadmap

Versions have no dates. Each ships when its work is proven.

| Version | What it adds |
| --- | --- |
| v0.1 Thin slice | One simulated controller, read and written from end to end: one fault rule, one recorded fault, one command |
| v0.2 Core | The node store and journal, site revisions, clock trust, the runtime host and its supervision, the settings register: the base every later part stands on |
| v0.3 Collect | BACnet discovery, the site model, points and history recording: the node gathers and keeps the building's data |
| v0.4 Serve | First boot and sign-in, rights and roles, and the API on the management network |
| v0.5 Watch | Alarms, history and trends, and the first web pages over the collected data |
| v0.5.1 Faults | Fault rules and fault cases, a one-command demo, and a preview for developers |
| v0.6 Command | The full write path: overrides, the switch that stops automation, and the audit trail |
| v0.7 Diagnose | Network probes, surveys and captures, engineering writes, and the `kelva` tool's site commands |
| v0.7.1 Commission | The commissioning job, readiness and point checkout |
| v0.8 Schedules | Schedules and calendars, maintenance and out-of-use marks, and manual readings |
| v0.8.1 Operate | What an operator needs to run the building day to day without an integrator |
| v0.9 Notify | Alarm routes, escalation, email and webhooks, so every alarm reaches the right person; on-call rotas, web push and the morning brief |
| v0.10 Sequences | Control sequences in shadow, then active, with rollback |
| v0.10.1 Engineer | The drawn sequence editor with replay, and the tools around it: compare two versions, test, and roll out unit by unit |
| v0.11 Agents | Agent accounts, limits and proposals, and the switch that stops agents |
| v0.11.1 Energy | BACnet and Modbus meter readings, energy use and emissions reports |
| v0.11.2 Harden | Certificates, passkeys, secrets sealed to the box's TPM and the audit export |
| v0.12 First release | Project Haystack reads, backup and updates, and the first run in a real building |
| v0.13 Savings | Energy savings measured against a weather baseline |
| v0.14 Tenants | Occupant requests, after-hours use and tenant records |
| v0.15 Integrate | Company sign-in, BACnet/SC, a read-only Haystack and Brick view, and packs that carry one site's standards to the next |

Versions v0.1 to v0.11.2 are proven on a [simulated building](docs/design/simulation-bench.md) only.

## Built on open projects

| Project | What Kelva uses it for |
| --- | --- |
| [Open Control Engine](https://github.com/jscott3201/open-control-engine) | Runs sequences and fault rules. The same inputs always give the same outputs |
| [Open Control Library](https://github.com/jscott3201/open-control-library) | 137 HVAC fault rules, each tested against its own scenarios, which is not proof in the field. Many still need their points matched by hand |
| [Open Control Ontology](https://github.com/jscott3201/open-control-ontology) | Names for equipment and points, built on Brick |
| [rusty-bacnet](https://github.com/jscott3201/rusty-bacnet) | The BACnet stack, for the first field protocol |

## Find your way around

| Path | What is there |
| --- | --- |
| [`crates/`](crates/) | The node, the `kelva` tool and the parts they are made of, in Rust |
| [`bench/`](bench/) | The simulated controllers, for tests only |
| [`web/`](web/) | The web workspace, in React and TypeScript |
| [`guide/`](guide/) | The user guide. Each page arrives with the feature it describes |
| [`docs/design/`](docs/design/README.md) | The design notes: what was decided, and why |

## Contributing

Bug reports, ideas and patches are welcome: [`CONTRIBUTING.md`](CONTRIBUTING.md) says how. Report a
security vulnerability in private, as [`SECURITY.md`](SECURITY.md) describes.

[`AGENTS.md`](AGENTS.md) has the layout crate by crate and the rules for a change, for people and
coding agents alike. One script runs every check that CI runs:

```bash
bash .agents/gate.sh
```

It also needs Node 22.24.0 (pinned in `.node-version`), Python 3.11 or later,
[cargo-nextest](https://nexte.st) and [cargo-deny](https://github.com/EmbarkStudios/cargo-deny).
[Build from source](guide/src/content/docs/develop/build-from-source.md) has the steps.

## Licence

Copyright 2026 Aionforge Labs Inc.

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT licence](LICENSE-MIT) at your option. Unless you explicitly state otherwise, any contribution
intentionally submitted for inclusion in this work by you, as defined in the Apache-2.0 licence,
shall be dual licensed as above, without any additional terms or conditions.

BACnet is a registered trademark of ASHRAE. The names of other products and companies are trademarks
of their owners. This repository uses them to describe interoperability and to cite sources. Kelva is
not affiliated with those owners or endorsed by them. Nor is it related to the web framework that is
also called Kelva: that one owns the package `kelva` on crates.io, and any package of this project
on a public registry will be named `kelva-bms`.
