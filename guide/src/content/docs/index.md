---
title: What Kelva is
description: Kelva supervises the controllers already in a building, from one site node.
---

Kelva is an open building automation platform. One Kelva **site node** supervises the field
controllers a building already has: it reads their points, runs fault rules and control
sequences, and keeps alarms, histories and schedules for the site.

:::caution[Not ready for a building]
Kelva is being built. The node today only reports its version, and nothing here is fit to run
equipment. Each page in this guide arrives with the feature it describes.
:::

## What a site node does

- **Works beside your controllers, not instead of them.** Existing BACnet controllers keep
  running their own logic. Kelva reads from them and writes only where you allow it.
- **Writes to equipment through one command path.** Every write, from a person, a schedule, a
  sequence or an agent, goes through the same permission checks and leaves a record.
- **Works with AI off.** Every task can be done by a person in the workspace. AI, when you turn it
  on, makes work faster; it is never required.
- **Runs on site.** The node keeps working, and this guide stays readable, without an internet
  connection.

## What it is built on

Kelva runs control logic on the
[Open Control Engine](https://github.com/jscott3201/open-control-engine), takes its fault rules and
reference sequences from the
[Open Control Library](https://github.com/jscott3201/open-control-library), describes equipment
with the [Open Control Ontology](https://github.com/jscott3201/open-control-ontology), and talks
to field devices through [rusty-bacnet](https://github.com/jscott3201/rusty-bacnet) first.

## Where to go next

To build Kelva from its source, see [Build from source](/develop/build-from-source/).
