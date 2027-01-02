---
title: What Kelva may write to equipment
description: The rules that every command passes, how it ends, and what can stay on the equipment.
---

Kelva writes a value to equipment only when somebody commands it, for a limited time, and only to a point that you
put on a list. Every command passes the same checks, and the node releases the value when its time is over.

**Today the node writes only to a device whose address is on its own machine** (`127.0.0.1`, or another one that
begins with `127.`), such as the simulated one. It reads a device at any other address and refuses every command to
it. No setting changes that. Commands to real equipment are planned for v0.6.

The node checks the address and nothing else. Do not put a gateway or a forwarded port to real equipment behind such
an address.

## What has to be true before a write

The node refuses a command unless all of this holds:

- **A person has confirmed the command levels of the site.** Until then the node writes no value. It still
  releases those that it wrote before.
- **The point is on the allow list.** The list is empty until you fill it.
- **The value fits the point.** It has the point's kind and unit, and lies in its range. Only a point that is on or off
  has no range. The node never moves a value into the range: it refuses it and says what the range is.
- **There is a name, a reason and an end.** Without an end the command lasts 4 hours. The longest is 7 days. There is
  no sign-in yet, so nobody checks the name.
- **The device can take it.** It answers, and the object takes commands. For a number the device also has to give the one
  code that the node has for the point's unit. So a command in percent is refused when the device gives relative humidity.
  A unit that a person [stated](/configure/write-the-configuration-file/#state-a-unit-that-the-device-does-not-say) is not
  enough.
- **No other system holds the priority.** See [Values of other systems](#values-of-other-systems).
- **The earlier command on the point is settled.** While nobody knows whether it can still land, the node takes no new one.
- **There are not too many commands.** The node takes 30 in a minute from all programs together. You can set 1 to 600.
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

**There is no sign-in yet.** Any program on the machine can command at `operator`, an AI agent too, and the node
cannot tell it from a person.

The order of the levels is fixed. So no table can put an agent or a program above `emergency` or `operator`, the
levels of the people who run the building.

Kelva never writes at the priorities 1, 2, 5, 6 and 16. The first two are for life safety, and 5 is for the
protection of equipment. A device uses 6 itself, and a write that names no priority lands at 16.

**A lower number wins against your building management system (BMS) too.** Compare the table with the priorities that
other systems on the site use, before you [confirm it](/configure/write-the-configuration-file/#confirm-the-command-levels).

## Values of other systems

- **The node reads the priority before it writes there.** When it holds a value that the node did not write, the node
  refuses the command and leaves the value alone.
- **A stronger priority stays in control.** The value of the node is then on the device without effect. The answer says
  `shadowed`, and which priority decides.
- **The node goes on looking,** about once a minute. When another system has replaced its value, the command is over.
  The node does not write it again.
- **A release reads the priority first,** and leaves a value there that the node does not take for its own.

BACnet has no way to read and write in one step, so another system can write at the same priority in between. If it
writes the same value, or another number right after the node's write, the node takes that for its own. It then releases
it at the end.

## How a command ends

A command ends when its time is over or when somebody releases it. It also ends when a later command on the point
takes its place, and when you stop the node. The equipment then follows the next priority in use, or the default of
the device.

**A command also ends when the device loses the value,** for example because it restarts. The node does not write it
again. So a fan that you commanded off can start again before the time of the command is over.

A release does not count for the limit of commands in a minute. It goes ahead when the disk fails, too. When the
device does not answer, the node tries again for as long as it runs. A stop of the node gives up on a device that is lost.

## What can stay on the equipment

**A BACnet device keeps a written value until something releases it.** The device does not know that the time of a
command is over. So a value can stay after its time in these cases, among others.

The node cannot release it for now:

- The node has crashed, has ended itself, or its machine has no power.
- The node does not start, for example because its disk is full or its configuration file has a mistake.
- The device does not answer the node.

When the node runs again and the device answers, the node finds the command in its store and looks at the device. It
keeps the value for the time that is left, or releases it. It never sends an old command again.
[After a loss of power](/configure/run-and-stop-the-node/#after-a-loss-of-power) has the details.

The node may never release it:

- Its store was replaced or is damaged.
- The configuration file now gives the device another address or another instance.
- The device refuses the release.
- The device changed the number that it was sent, and the node could not read it back in time. The node then takes the
  value for one of another system.

**In these cases, release the value on the device yourself.**

Before you choose the points of the allow list, ask of each one: what happens if this value stays for a day? A room
setpoint may do little harm. A mode that stays off in frost, or a valve that stays open, can do a lot.

## What is not built yet

These rules are decided, and nothing in this version does them. The versions are plans, and a plan can change.

| Rule | Planned for |
| --- | --- |
| Each person signs in, and has only the rights that somebody gave them. | v0.4 |
| One switch stops all automation. People can still command and release. | v0.6 |
| A person who has the right for it can overwrite a value of another system, and that is recorded. Automation and agents never can. | v0.6 |
| A person tests a point on site before a schedule, a sequence or an agent may command it. | v0.6 |
| An AI agent commands only points that an administrator opened to agents, within limits, for 60 minutes at most unless it asks again. | v0.11 |
| A second switch stops only the agents. | v0.11 |
