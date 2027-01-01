---
title: How Kelva works
description: What the site node does with a value from the equipment, a fault rule and a command, and what it keeps.
---

Kelva is one program, the site node, that runs on one computer in the building. It reads the controllers, runs fault
rules on what they say, and sends a value to a controller only when somebody asks for it.

This page says what the node does today. [What is not built yet](#what-is-not-built-yet) has the rest.

## From a controller to a program

1. **A file describes the site.** It names the network, the device, its points and the fault rule. A point is one
   reading or one setting. The node takes one BACnet/IP device and one fault rule so far.
2. **The node reads each point every 5 seconds.** It checks each value: whether it is of the right kind, and
   inside the range of the point. A point that is on or off has no range.
3. **It keeps the newest value of each point,** with its age and its quality. The quality says whether the value can
   be used. A value that is too old, bad or missing is never given as a good one. What the controller itself says of
   the value, such as a fault of its sensor, stands beside the quality.
4. **The fault rule runs on these values,** not on the device. It asks nothing of the equipment.
5. **The API gives all of it to other programs:** the points, what the rule found, and a stream of the changes. It
   answers only programs on the same machine, because there is no sign-in yet.

## What a fault rule says

The rules come from the [Open Control Library](https://github.com/jscott3201/open-control-library), and the
[Open Control Engine](https://github.com/jscott3201/open-control-engine) runs them. The same inputs always give the
same answer.

A rule has three answers: `fault`, `clear` and `not_evaluated`. The last one comes with its reason, such as a reading
that is too old. So a rule that could not judge is never taken for equipment that is well.

A fault rule only reports. It cannot write to equipment.

## How a value gets to a controller

There is one way, and no part of the node can go around it. The node checks the command, stores it, and only then
sends it. It reads the value back, and takes it away when its time is over.

[What Kelva may write to equipment](/product/what-kelva-may-write/) has the rules.

## What the node keeps

The node keeps its data in one file on its own disk, the node store. It needs no database server.

| What | How it is kept |
| --- | --- |
| The site | Each change of the network, the device, a point, the fault rule or the time zone becomes a new numbered revision at the next start. |
| The commands | Each command that a check let through has a record from its request to its end. Most refusals have one too, but not those over the limit in a minute or while the disk fails. |
| The journal | Starts, stops, faults, and changes of the site and of who may command what, in the order in which they happened. The node changes and deletes no entry. |

The readings themselves are not stored yet. The node has only the newest one of each point.

## When something fails

**Your controllers go on.** They run their own loops, with the node or without it. What a failure of the node can
leave behind is a value that it wrote.

| What fails | What happens |
| --- | --- |
| A controller does not answer | After three missed reads its points say `down`. The node asks again until it answers. |
| A part of the node that serves programs, such as the API | The node starts it again. The readings, the fault rule and the commands in force go on. Some parts stay down after their fourth failure in 10 minutes, but never the API. |
| A part that the node cannot go on without, such as the one that sends the commands | The node ends itself, and has to be started again. |
| The disk | The node takes no new command. It still releases the values that it holds. A node whose disk is full does not start. |
| The node or its machine | The values that the node wrote stay on the equipment until it runs again. |

The last row is the one to plan for.
[When the node ends itself](/configure/when-a-part-of-the-node-fails/#when-the-node-ends-itself) says what to do.

## What Kelva does not need

- **AI.** Nothing in the node asks a model, and no part waits for one.
- **The internet.** The node talks to the device and to programs on its own machine.

## What is not built yet

The versions are plans, and a plan can change. The
[roadmap](https://github.com/jscott3201/kelva-bms#roadmap) has all of them.

| What | Planned for |
| --- | --- |
| Read many devices of a network | v0.3 |
| Search the network for devices | v0.3.2 |
| Sign-in, and an API that other computers can reach | v0.4 |
| The first web pages, and a history of the readings | v0.4 |
| Alarms | v0.5 |
| Many fault rules, and a fault case that people work on | v0.5.2 |
| Commands to real equipment | v0.6 |
| Schedules | v0.8 |
| Control sequences | v0.10 |
| Accounts for AI agents, off until you turn them on | v0.11 |
