<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/kelva-banner-dark.svg">
  <img alt="" src="docs/images/kelva-banner-light.svg">
</picture>

# Kelva BMS

**Open building automation that works with the controllers you already have.**

Kelva BMS, Kelva for short, is one program that runs on a Linux computer in your building and supervises
the controllers already on its equipment. It is being built to read their points (a point is one reading
or one setting), find faults, run control sequences, and keep the alarms, history and schedules of the
site. The controllers keep running their own loops.

**[Read the user guide](https://jscott3201.github.io/kelva-bms/)** ·
[What it is for](#what-it-is-for) · [How it fits](#how-it-fits-in-a-building) ·
[Writing to equipment](#how-a-write-reaches-equipment) · [Try it](#try-what-runs-today) ·
[Roadmap](#roadmap) · [Contributing](#contributing)

> [!IMPORTANT]
> **Kelva is not ready for a building.** There is no release to install yet, and it has been tried against
> simulated equipment only. Today it reads one BACnet/IP device and runs one fault rule. It takes commands
> from programs on its own machine, without sign-in, and writes only to a device on that same machine,
> such as the simulator. The rest of this page describes what is being built, with the version each part
> is planned for. The first release is planned as v0.12. Before it, v0.5.2 is planned as a package that
> only reads, to install beside a building's own system. A building that starts with it stays on it until
> v0.12, which takes over everything it has recorded. None of the versions between them can. Nothing is
> stable before 1.0.

## What it is for

| If you | Kelva is being built to | Planned for |
| --- | --- | --- |
| **Run a building** | Show every point with its unit, its age and whether it can be trusted, and the building's alarms and fault cases | v0.5, fault cases v0.5.1 |
| **Integrate building systems** | Scan the building's BACnet network, let you choose the points, and work beside a BACnet or Haystack compatible building management system (BMS) without replacing it | v0.3 and v0.3.1 over BACnet, v0.12 over Haystack |
| **Look for faults and waste** | Run the open library's HVAC fault rules, each made live after a trial you review, and say *not evaluated* when the data is not good enough to judge | v0.5.1 |
| **Write control sequences** | Run a new sequence in shadow beside the control you have (it works out what it would write, and writes nothing), compare the two, then promote it or roll it back | v0.10 |
| **Write software for buildings** | Offer one HTTP and JSON API with an event stream, which Kelva's own web workspace uses too | v0.1, then every version |
| **Work with AI agents** | Give an agent its own account, limits and audit trail on that same API, off until you turn it on | v0.11 |
| **Account for energy** | Keep 15-minute meter readings, and report the emissions of the fuel burned and the energy bought, from public factors | v0.11.1 |

## How it fits in a building

![The web workspace, your own software and an optional AI agent use one API. The Kelva site node reads the controllers a building already has, and writes to them only through one command path.](docs/images/where-kelva-sits.svg)

One program, the **site node**, looks after one building.

The design holds to five rules:

- **Beside your controllers, not instead of them.** Kelva supervises. A valve loop stays in the
  controller that runs it now.
- **Complete without AI.** A person can do every task in the workspace, and no control loop waits for a
  model. What an agent may change has limits, and its writes end by themselves.
- **Complete without the internet.** Kelva, its web workspace and its help run on site.
- **Honest about bad data.** A value that is stale, bad or missing says so. It is never shown as live,
  and a fault rule that could not run is never shown as healthy.
- **One node, one site.** This repository holds the whole single-site product, under an open licence.

## How a write reaches equipment

A wrong write can damage equipment or hurt someone. So every write, from a person or from software,
takes the same path.

![Four steps: ask, check, record, write. A command that fails a check is refused with the rule that refused it. The command is recorded before anything is sent. The node reads the priority first, writes, and reads back. The result is applied, shadowed, refused or failed.](docs/images/how-a-write-reaches-equipment.svg)

- **You choose what may be commanded.** A point is off limits until you put it on the site's allow list, and
  a person tests it on site before a schedule, a sequence or an AI agent may command it. An agent also needs an
  administrator to open that point to agents.
- **It respects what others wrote.** A BACnet point takes commands at sixteen priorities, and the
  strongest one in use wins. Automation and agents never overwrite a value that another system holds at one
  of them. Only a person with a specific right can, and that is recorded. Kelva can write at a stronger
  priority than your BMS does, so its automation commands only equipment that you have handed to it.
- **You can stop it.** One switch stops all of Kelva's automation, and your controllers go on with their own
  logic. Another stops only the agents.

This is the design. Today there is no sign-in and no such switch: the one for automation is planned for
v0.6, and the one for agents for v0.11. Nobody can overwrite the value of another system yet either. That is
planned for v0.6, for a person with the right.

**One limit to know.** BACnet keeps a written value until something releases it. If Kelva stops without
letting go, because it crashed or its machine lost power, or if it loses its link to a controller, the
values it wrote stay there until it is back. It then releases the writes whose time has run out, where it
can still tell that they are its own. So Kelva is designed to write settings and modes wherever a controller
offers them. Automation and agents may drive a valve or a damper directly only where the controller can let
go on its own, or where you marked the point as safe to hold. A person may command any point on the allow
list, and that value can stay too.

The guide page [What Kelva may write to equipment](guide/src/content/docs/product/what-kelva-may-write.md) has the rules
that hold today, and those that are planned.

## Try what runs today

You can run Kelva on your own computer against a simulated fan controller: see a value, cause a fault,
send a command and release it. Nothing in this touches a building. You need a Linux or macOS computer with
git, curl, a C compiler and [rustup](https://rustup.rs), which installs the right version of Rust.

```bash
git clone https://github.com/jscott3201/kelva-bms.git
cd kelva-bms
cargo run -p kelva-bench-device          # the simulated fan controller; Ctrl+C stops it
```

The guide takes it from there, step by step:
[Run the node against the simulated device](https://jscott3201.github.io/kelva-bms/develop/run-the-node-against-the-simulated-device/).

| In the guide | What it helps you do |
| --- | --- |
| [Write the configuration file](https://jscott3201.github.io/kelva-bms/configure/write-the-configuration-file/) | Tell Kelva about a device, its points, and what may be commanded |
| [Run the node and stop it](https://jscott3201.github.io/kelva-bms/configure/run-and-stop-the-node/) | Start it, see that it works, stop it, and check what it left on the equipment |
| [Read points and follow the stream](https://jscott3201.github.io/kelva-bms/api/read-points-and-follow-the-stream/) | Read values and faults from your own software |
| [Command a point and release it](https://jscott3201.github.io/kelva-bms/api/command-a-point/) | Write one value for a time, see what came of it, and let it go |
| [API reference](https://jscott3201.github.io/kelva-bms/reference/) | Look up every operation, error and type of the API, or download its OpenAPI description for your own tools |

## Roadmap

**v0.1 and v0.2 are done, and v0.3 is being built.** Versions have no dates. Each ships when its work is proven.

| Version | What it adds |
| --- | --- |
| v0.1 Thin slice | One simulated controller, read and written from end to end: one fault rule, one recorded fault, one command |
| v0.2 Core | The base for everything after it: records that survive a power cut, every change to the site's device, points and fault rule kept as a numbered revision, a clock that is checked before it is trusted, fault rules that go on after a short stop, and parts that are started again after a fault, or set aside when they keep failing |
| v0.3 Collect | BACnet discovery and collection from the controllers that you choose, each value with its age and how far it can be trusted |
| v0.3.1 Model | The node knows the building's equipment and not only its points, takes the changes that a controller reports by itself, can join a BACnet/IP network from another IP subnet, finds a controller that moved to another address, keeps its own log, checks its own records every day, and holds the evidence for why a value is old. The pages for it follow in v0.5.1 and v0.7 |
| v0.4 Serve | First boot and sign-in, rights and roles, and the API on the management network |
| v0.5 Watch | Alarms, history and trends, and the first web pages over the collected data |
| v0.5.1 Faults | Fault rules and fault cases, a one-command demo, and a preview for developers |
| v0.5.2 Install | A package to install beside a building's own system, with a backup and a guide. The node only reads. Its operator has one list of alarms and faults, and a log for comfort complaints |
| v0.6 Command | The full write path: overrides, the switch that stops automation, and the audit trail |
| v0.7 Diagnose | Network probes, surveys and captures, engineering writes, and the `kelva` tool's site commands |
| v0.7.1 Commission | The commissioning job, readiness and point checkout |
| v0.8 Schedules | Schedules and calendars, maintenance and out-of-use marks, and manual readings |
| v0.8.1 Operate | What an operator needs to run the building day to day without an integrator |
| v0.9 Notify | Alarm routes, escalation, email and webhooks, so every alarm reaches the right person; on-call rotas, web push and the morning brief |
| v0.10 Sequences | Control sequences in shadow, then active, with rollback |
| v0.10.1 Engineer | The drawn sequence editor with replay, and the tools around it: compare two versions, test, and roll out unit by unit |
| v0.11 Agents | Agent accounts, limits and proposals, the switch that stops agents, and an assistant that puts what it finds in the operator's list and interrupts only for a reason |
| v0.11.1 Energy | BACnet and Modbus meter readings, energy use and emissions reports |
| v0.11.2 Harden | Certificates, passkeys, secrets sealed to the computer's security chip, and the audit export |
| v0.12 First release | Project Haystack reads, signed updates, backups that a later version can open, and the way over for a building on v0.5.2 |
| v0.13 Link | The site link: reach a building from elsewhere with no inbound port open, through a relay that passes on encrypted traffic. Services that only read come first, then people and agents |
| v0.14 Savings | Energy savings measured against a weather baseline |
| v0.15 Peak | Peak control for one building: the coming peak worked out from the billing meter, a load cut that staff start and end, a limit in kW that Kelva cuts load to stay under, within comfort bounds, and a report of what each cut did |
| v0.16 Tenants | Occupant requests, after-hours use and tenant records |
| v0.17 Integrate | Company sign-in, BACnet Secure Connect, a read-only Haystack and Brick view, and packs that carry one site's standards to the next |

Each version is to be proven against
[simulated equipment](https://jscott3201.github.io/kelva-bms/develop/run-the-node-against-the-simulated-device/),
not in a real building. Before v0.12 goes out, it has to pass two runs with a simulated building: a whole
simulated year, run faster than real time, and 30 days in real time on both Arm and x86-64 computers. Its
release notes will say that no real building has run it.

## Built on open projects

| Project | What Kelva uses it for |
| --- | --- |
| [Open Control Engine](https://github.com/jscott3201/open-control-engine) | Runs sequences and fault rules. The same inputs always give the same outputs |
| [Open Control Library](https://github.com/jscott3201/open-control-library) | 137 HVAC fault rules. Each is tested against its own scenarios, which is not proof in the field, and many still need their points matched by hand |
| [Open Control Ontology](https://github.com/jscott3201/open-control-ontology) | Names for equipment and points, built on Brick |
| [rusty-bacnet](https://github.com/jscott3201/rusty-bacnet) | The BACnet stack, for the first field protocol |

## Contributing

Bug reports, ideas and patches are welcome. [`CONTRIBUTING.md`](CONTRIBUTING.md) says how, and where
things are in this repository. Report a security vulnerability in private, as
[`SECURITY.md`](SECURITY.md) describes.

[How Kelva works](guide/src/content/docs/product/how-kelva-works.md) is a short page on what the node does with a
reading, a fault rule and a command.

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
