---
title: What Kelva is
description: Kelva is being built to supervise the controllers already in a building, from one site node.
next:
  link: /develop/run-the-node-against-the-simulated-device/
  label: Run the node against the simulated device
---

Kelva BMS, Kelva for short, is an open building automation platform. A Kelva **site node** is being built to supervise
the field controllers a building already has: to read their points, run fault rules and control
sequences, and keep alarms, histories and schedules for the site.

:::caution[Not ready for a building]
Kelva is being built, and there is no release to install yet. This version of the node is for a simulated device
only, and nothing here is fit to run equipment. Each page in this guide arrives with the feature it
describes, and may change until version 1.0.
:::

## What the site node is being built to do

These are design commitments, not features you can use yet. Each becomes a page here when it ships.

- **Work beside your controllers, not instead of them.** Existing BACnet controllers keep running
  their own logic. Kelva reads from them and writes only where you allow it.
- **Write to equipment through one command path.** Every write, from a person, a schedule, a
  sequence or an agent, goes through the same permission checks and leaves a record.
- **Work with AI off.** Every task can be done by a person in the workspace. AI, when you turn it
  on, makes work faster; it is never required.
- **Run on site.** The node keeps working, and its built-in help stays readable, without an
  internet connection.

## What it is built on

Kelva builds on four open projects:

- the [Open Control Engine](https://github.com/jscott3201/open-control-engine) for control logic;
- the [Open Control Library](https://github.com/jscott3201/open-control-library) for fault rules
  and reference sequences;
- the [Open Control Ontology](https://github.com/jscott3201/open-control-ontology) to describe
  equipment;
- [rusty-bacnet](https://github.com/jscott3201/rusty-bacnet), its first field protocol.

## Where to go next

[How Kelva works](/product/how-kelva-works/) says what the node does today with a reading, a fault rule and a command.
[What Kelva may write to equipment](/product/what-kelva-may-write/) has the rules for commands.

To build Kelva from its source, see [Build from source](/develop/build-from-source/). To run the node
against a simulated device on your own machine, see
[Run the node against the simulated device](/develop/run-the-node-against-the-simulated-device/).
