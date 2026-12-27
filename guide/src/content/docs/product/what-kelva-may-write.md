---
title: What Kelva may write to equipment
description: The rules that every command passes, how it ends, and what can stay on the equipment.
---

Kelva writes a value to equipment only when somebody commands it, for a limited time, and only to a point that you
put on a list. Every command passes the same checks, and the node releases the value when its time is over.

**Today the node writes only to a device on its own machine,** such as the simulated one. It reads a device on a real
network and refuses every command to it. No setting changes that. Commands to real equipment are planned for v0.6.

## What has to be true before a write

The node refuses a command unless all of this holds:

- **A person has confirmed the command levels of the site.** Until then the node writes nothing at all.
- **The point is on the allow list.** The list is empty until you fill it.
- **The value fits the point.** It has the point's kind and unit, and lies in its range if you gave one. The node never
  moves a value into the range: it refuses it and says what the range is.
- **There is a name, a reason and an end.** Without an end the command lasts 4 hours. The longest is 7 days. There is
  no sign-in yet, so nobody checks the name.
- **No other system holds the priority.** See [Values of other systems](#values-of-other-systems).
- **The node can store the command.** It sends nothing that it has not stored first.

A refusal names the rule that refused.
[Command a point and release it](/api/command-a-point/#if-a-command-is-refused) lists the codes.

## The levels

A BACnet point can take commands at 16 priorities at once. The lowest number that is in use decides.
Kelva has seven named levels, and a table of your site gives each its priority. The strongest comes first:

| Level | Who it is for | Suggested priority | Today |
| --- | --- | --- | --- |
| `emergency` | A person at the site, in an emergency | 7 | Not used yet |
| `operator` | A person | 8 | The only level that can be written |
| `demand` | A program that lowers the load of the building | 10 | Not used yet |
| `agent` | An AI agent | 12 | Not used yet |
| `request` | A request of an occupant | 13 | Not used yet |
| `sequence` | A control sequence | 14 | Not used yet |
| `schedule` | A schedule | 15 | Not used yet |

The order of the levels is fixed, so no table can put an agent or a program above a person. Kelva never writes at
priorities 1, 2, 5, 6 and 16. 1 and 2 are for life safety, and 5 is for the protection of equipment. A device uses 6
itself, and a write that names no priority lands at 16.

**A lower number wins against your building management system (BMS) too.** Compare the table with the priorities that
other systems on the site use, before you [confirm it](/configure/write-the-configuration-file/#confirm-the-command-levels).

## Values of other systems

- **The node reads the priority before it writes there.** When it holds a value that the node did not write, the node
  refuses the command and leaves the value alone.
- **A stronger priority stays in control.** The value of the node is then on the device without effect. The answer says
  `shadowed`, and which priority decides.
- **The node goes on looking,** about once a minute. When another system has replaced its value, the command is over.
  The node does not write it again.
- **A release takes away only what the node wrote.** It reads the priority first, and leaves a value of somebody else there.

BACnet has no way to read and write in one step. So another system can still write in the short time between the two.
If it writes the same value at the same priority, the node takes that value for its own.

## How a command ends

A command ends when its time is over or when somebody releases it. It also ends when a later command on the point
takes its place, and when you stop the node. The equipment then follows the next priority in use, or the default of the device.

A release does not count for the limit of commands in a minute. It goes ahead when the disk fails, too. When the device does not
answer, the node tries again until it does.

## What can stay on the equipment

**A BACnet device keeps a written value until something releases it.** The device does not know that the time of a
command is over. So a value stays, also after its time, in these cases:

- The node has crashed, has ended itself, or its machine has no power.
- The device does not answer the node.

When the node runs again, it finds the command in its store and looks at the device. It keeps the value for the time
that is left, or releases it. It never sends an old command again.
[After a loss of power](/configure/run-and-stop-the-node/#after-a-loss-of-power) has the details.

Before you choose the points of the allow list, ask of each one: what happens if this value stays for a day? A setpoint
or a mode is mostly harmless. A valve or a damper that stays open may not be.

## What is not built yet

These rules are decided, and nothing in this version does them. The versions are plans, and a plan can change.

| Rule | Planned for |
| --- | --- |
| Each person signs in, and has only the rights that somebody gave them. | v0.4 |
| One switch stops all automation. People can still command and release. | v0.6 |
| A person with a right of its own can overwrite a value of another system, and that is recorded. Automation and agents never can. | v0.6 |
| A person tests a point on site before a schedule, a sequence or an agent may command it. | v0.6 |
| An AI agent commands only points that an administrator opened to agents, within limits, for 60 minutes at most unless it asks again. | v0.11 |
| A second switch stops only the agents. | v0.11 |
